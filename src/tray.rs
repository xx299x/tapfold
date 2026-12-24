use super::Studio;
use cpui::{App, AppControl, Window};
use cpui_desktop::{SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
    time::Duration,
};

const KEYBOARD: u8 = 1;
const MOUSE: u8 = 2;
const PAD: u8 = 4;
pub(crate) const RESTART: u8 = 8;
pub(crate) const ID: &str = "io.github.xx299x.tapfold";

#[derive(Default)]
pub(crate) struct SystemTray {
    pub(crate) instance: Option<SingleInstance>,
    pub(crate) restart: Arc<AtomicU8>,
    initialized: bool,
    retry_at: Option<std::time::Instant>,
    tray: Option<Tray>,
    last: Option<Status>,
    timer: Option<mpsc::Sender<()>>,
    paused: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Status {
    active: u8,
    paused: u8,
    held: u8,
    setup: bool,
    dirty: bool,
    update: bool,
}

impl Status {
    fn menu(self) -> TrayMenu {
        let keyboard = self.active & KEYBOARD != 0;

        let can_start = !self.setup && !self.dirty;
        let mut menu = TrayMenu::new()
            .item(TrayItem::new("open", "打开 Tapfold"))
            .separator();
        if self.update {
            menu = menu
                .item(TrayItem::new("update", "新版已就绪…"))
                .separator();
        }
        if self.held != 0 {
            menu = menu
                .item(
                    TrayItem::new("game-resume", "全屏游戏中 · 立即恢复映射").disabled(!can_start),
                )
                .item(TrayItem::new("game-keep", "离开游戏后保持暂停"))
                .separator();
        }
        if self.active != 0 || self.paused != 0 {
            menu = menu.item(
                TrayItem::new(
                    "toggle",
                    if self.active != 0 {
                        "全部暂停"
                    } else {
                        "恢复已暂停的服务"
                    },
                )
                .disabled(self.active == 0 && !can_start),
            );
        }
        menu.item(
            TrayItem::new(
                "keyboard",
                if keyboard {
                    "暂停键盘"
                } else {
                    "启用键盘"
                },
            )
            .disabled(!keyboard && !can_start),
        )
        .item(
            TrayItem::new(
                "mouse",
                if self.active & MOUSE != 0 {
                    "暂停鼠标"
                } else {
                    "启用鼠标"
                },
            )
            .disabled(self.active & MOUSE == 0 && !can_start),
        )
        .item(
            TrayItem::new(
                "pad",
                if self.active & PAD != 0 {
                    "暂停手柄"
                } else {
                    "启用手柄"
                },
            )
            .disabled(self.active & PAD == 0 && !can_start),
        )
        .item(TrayItem::new("reload", "重启运行中的服务").disabled(self.active == 0))
        .separator()
        .item(TrayItem::new("restart", "重启 Tapfold"))
        .item(TrayItem::new("quit", "退出 Tapfold"))
    }
    fn tooltip(self) -> &'static str {
        match self.active {
            _ if self.setup => "Tapfold · 请完成首次设置",
            _ if self.held != 0 => "Tapfold · 全屏游戏中，映射已自动暂停",
            KEYBOARD => "Tapfold · 键盘运行中",
            MOUSE => "Tapfold · 鼠标运行中",
            PAD => "Tapfold · 手柄运行中",
            3 => "Tapfold · 键盘和鼠标运行中",
            5 => "Tapfold · 键盘和手柄运行中",
            6 => "Tapfold · 鼠标和手柄运行中",
            7 => "Tapfold · 全部设备运行中",
            _ => "Tapfold · 未启用",
        }
    }
}

pub(super) fn show(app: &mut AppControl<'_>, token: Option<&str>) {
    if app.windows().contains(&Window::MAIN) {
        app.show_window(Window::MAIN);
        app.focus_window_with_token(Window::MAIN, token);
    } else {
        app.open_window(Window::MAIN, crate::desktop::options());
    }
}

impl Studio {
    pub(super) fn active(&self) -> u8 {
        (u8::from(self.engine.is_some()) * KEYBOARD)
            | (u8::from(self.panel[0].running()) * MOUSE)
            | (u8::from(self.panel[1].running()) * PAD)
    }
    pub(super) fn stop_services(&mut self, mask: u8) {
        if mask & KEYBOARD != 0 {
            self.engine.take();
            self.ready = false;
        }
        for (i, bit) in [MOUSE, PAD].into_iter().enumerate() {
            if mask & bit != 0 {
                self.panel[i].stop();
            }
        }
    }
    pub(super) fn manual_resume(&mut self, mask: u8) {
        self.game.manual(mask);
        self.resume(mask);
    }
    pub(crate) fn resume(&mut self, mask: u8) {
        if self.onboarding.is_some() {
            return;
        }
        let mut errors = Vec::new();
        if mask & KEYBOARD != 0
            && self.engine.is_none()
            && let Err(e) = self.start()
        {
            errors.push(format!("键盘启动失败，{e:#}"));
            self.page = 1;
        }
        for (i, bit) in [MOUSE, PAD].into_iter().enumerate() {
            if mask & bit != 0
                && !self.panel[i].running()
                && let Err(e) =
                    self.panel[i].start(&self.saved.peripherals, &self.saved.profile.controls)
            {
                errors.push(format!("{}启动失败，{e:#}", ["鼠标", "手柄"][i]));
                self.page = 3 + i;
            }
        }
        self.failed = !errors.is_empty();
        self.message = errors.join("。");
    }
    pub(crate) fn sync_tray(&mut self) {
        let active = self.active();
        if active != 0 {
            self.system.paused = 0;
        }
        let status = Status {
            active,
            paused: self.system.paused,
            held: self.game.held,
            setup: self.onboarding.is_some(),
            dirty: self.dirty(),
            update: self.updates.available(),
        };
        if let Some(tray) = &self.system.tray
            && self.system.last != Some(status)
        {
            tray.set_menu(&status.menu());
            tray.set_tooltip(status.tooltip());
            tray.set_icon(crate::desktop::icon(active == 0 && !status.setup));
            self.system.last = Some(status);
        }
    }
    pub(crate) fn update_tray(&mut self, app: &mut AppControl<'_>) {
        if std::time::Instant::now() >= self.next_refresh {
            self.next_refresh = std::time::Instant::now() + Duration::from_millis(900);
            self.refresh_external();
        }
        // GNOME may not have started the panel yet, or may be showing its lock screen.
        // CPUI follows panel restarts once the initial registration has succeeded.
        let first = !self.system.initialized;
        if first
            || self
                .system
                .retry_at
                .is_some_and(|at| std::time::Instant::now() >= at)
        {
            self.system.initialized = true;
            if first && let Some(instance) = &self.system.instance {
                instance.wake_with(app.waker());
            }
            match Tray::new(ID, crate::desktop::icon(false)) {
                Ok(tray) => {
                    tray.wake_with(app.waker());
                    self.system.tray = Some(tray);
                    self.system.retry_at = None;
                    #[cfg(target_os = "linux")]
                    {
                        self.gnome_status = None;
                    }
                }
                Err(e) => {
                    if first {
                        eprintln!("等待系统托盘，当前关闭窗口将退出应用。{e}");
                        show(app, None);
                    }
                    #[cfg(target_os = "linux")]
                    {
                        self.system.retry_at =
                            Some(std::time::Instant::now() + Duration::from_secs(3));
                    }
                }
            }
        }
        let requests = self
            .system
            .instance
            .iter()
            .flat_map(|instance| instance.activations())
            .collect::<Vec<_>>();
        for activation in requests {
            if let [op, id] = activation.args()
                && op == "collect"
                && let Some(id) = id.to_str()
            {
                self.prompt_window(app, id, activation.activation_token());
            } else {
                show(app, activation.activation_token());
            }
        }
        if self.system.tray.is_none() && app.windows().is_empty() {
            app.quit();
            return;
        }
        if !app.is_window_visible(Window::MAIN) {
            let before = self.active();
            for i in 0..2 {
                if let Some(result) = self.panel[i].finished() {
                    self.page = 3 + i;
                    self.report(result, "映射已停止");
                }
            }
            self.check_engine();
            if before != self.active() && self.failed {
                show(app, None);
            }
        }
        if self.capture.is_none() && !self.windows.recording() {
            let active = self.active();
            let (stop, resume) = self.game.poll(&self.saved.fullscreen, active, app.waker());
            if stop != 0 {
                self.stop_services(stop);
            }
            if resume != 0 {
                self.resume(resume);
                if self.failed {
                    show(app, None);
                }
            }
        }
        let events: Vec<_> = self.system.tray.iter().flat_map(Tray::events).collect();
        for event in events {
            let cmd = match &event {
                TrayEvent::Clicked => "open",
                TrayEvent::Menu(id) => id.as_str(),
                _ => continue,
            };
            self.cancel_capture();
            let active = self.active();
            match cmd {
                "quit" | "restart" => {
                    if !self.close_requested(Window::MAIN) {
                        show(app, None);
                        continue;
                    }
                    if cmd == "restart" {
                        self.system
                            .restart
                            .store(RESTART | active | self.game.held, Ordering::Release);
                    }
                    self.stop_services(active);
                    app.quit();
                    return;
                }
                "update" => {
                    self.page = 1;
                    show(app, None);
                    continue;
                }
                "open" => {
                    show(app, None);
                    continue;
                }
                "game-keep" if self.game.held != 0 => {
                    self.system.paused = self.game.held;
                    self.game.manual(7);
                    self.notice("离开游戏后保持暂停");
                }
                "toggle" if active != 0 => {
                    self.system.paused = active | self.game.held;
                    self.game.manual(7);
                    self.stop_services(active);
                    self.notice("全部服务已暂停");
                }
                "reload" if active != 0 => {
                    self.stop_services(active);
                    self.resume(active);
                }
                "keyboard" if active & KEYBOARD != 0 => {
                    self.stop_services(KEYBOARD);
                    self.notice("键盘已暂停");
                }
                "mouse" if active & MOUSE != 0 => self.stop_services(MOUSE),
                "pad" if active & PAD != 0 => self.stop_services(PAD),
                _ if self.onboarding.is_some() || self.dirty() => {
                    show(app, None);
                    continue;
                }
                "game-resume" if self.game.held != 0 => self.manual_resume(self.game.held),
                "toggle" => self.manual_resume(self.system.paused),
                "keyboard" => self.manual_resume(KEYBOARD),
                "mouse" => self.manual_resume(MOUSE),
                "pad" => self.manual_resume(PAD),
                _ => continue,
            }
            if self.failed {
                show(app, None);
            }
        }
        self.sync_tray();
        // CPUI draws no frames once the configuration window closes. Poll only running
        // services then so a disconnected device or emergency exit updates the tray.
        if (self.active() != 0 || self.saved.auto_update) && !app.is_window_visible(Window::MAIN) {
            if self.system.timer.is_none() {
                let wake = app.waker();
                let (tx, rx) = mpsc::channel();
                self.system.timer = Some(tx);
                std::thread::spawn(move || {
                    while matches!(
                        rx.recv_timeout(Duration::from_millis(650)),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ) {
                        wake.wake();
                    }
                });
            }
        } else {
            self.system.timer = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menus_track_which_services_are_running() {
        let status = Status {
            active: 0,
            paused: 0,
            held: 0,
            setup: false,
            dirty: false,
            update: false,
        };
        let keyboard = Status {
            active: KEYBOARD,
            ..status
        };
        let mouse = Status {
            active: MOUSE,
            ..status
        };
        let paused = Status {
            paused: KEYBOARD | MOUSE,
            ..status
        };
        let game = Status {
            held: KEYBOARD | PAD,
            ..status
        };
        assert_ne!(game.menu(), status.menu());
        assert_ne!(game.tooltip(), paused.tooltip());
        assert_ne!(keyboard.menu(), mouse.menu());
        assert_ne!(paused.menu(), status.menu());
        assert_ne!(
            keyboard.menu(),
            Status {
                setup: true,
                ..keyboard
            }
            .menu()
        );
        assert_ne!(
            status.menu(),
            Status {
                dirty: true,
                ..status
            }
            .menu()
        );
        assert!(crate::desktop::icon(true) != crate::desktop::icon(false));
    }
}
