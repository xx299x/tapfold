#[path = "editor.rs"]
mod editor;
#[path = "getting_started.rs"]
mod getting_started;
#[path = "tray.rs"]
pub(crate) mod tray;
#[path = "updates.rs"]
mod updates;
#[path = "window_panel.rs"]
mod window_panel;
use crate::{
    backend::{self, Engine},
    cloud::{self, Job, Reply},
    config::Config,
    desktop::key_name,
    profile::{DELAYS, Profile, State, label},
};
use anyhow::{Context, Result, ensure};
use cpui::{App, IconName, Ui};
use std::{
    path::PathBuf,
    thread::{self, JoinHandle},
    time::Duration,
};

const SYSTEM: &str = if cfg!(windows) {
    "Windows"
} else if cfg!(target_os = "macos") {
    "macOS"
} else {
    "Linux"
};
const TABS: &[(usize, &str)] = &[(0, "键盘"), (3, "鼠标"), (4, "手柄"), (5, "窗口管理")];

#[derive(Default)]
struct SyncPanel {
    source: usize,
    keys_only: bool,
    advanced: bool,
    id: String,
    token: String,
    remember: bool,
    task: Option<JoinHandle<Result<(Reply, bool)>>>,
    pending: Option<Preview>,
}

#[derive(Clone)]
struct Preview {
    id: String,
    source: Box<cloud::Source>,
    state: State,
}

pub struct Studio {
    pub(crate) system: tray::SystemTray,
    panel: [crate::controls::Panel; 2],
    login: bool,
    next_scan: std::time::Instant,
    root: PathBuf,
    saved: State,
    draft: State,
    layout: Config,
    onboarding: Option<usize>,
    preset: usize,
    learn: getting_started::Learn,
    page: usize,
    edit: editor::Editor,
    windows: window_panel::Panel,
    capture: Option<crate::capture::Capture>,
    output_panel: Option<editor::Output>,
    layer: usize,
    selected: usize,
    #[cfg(target_os = "linux")]
    devices: Vec<(String, String)>,
    game: crate::fullscreen::Pause,
    game_name: String,
    selected_game: String,
    engine: Option<Engine>,
    ready: bool,
    #[cfg(target_os = "linux")]
    gnome_status: Option<crate::applications::gnome::Status>,
    sync: SyncPanel,
    updates: updates::Updates,
    message: String,
    failed: bool,
    next_refresh: std::time::Instant,
    clear_at: Option<std::time::Instant>,
    #[cfg(target_os = "linux")]
    pending_access: Option<Vec<String>>,
    #[cfg(target_os = "linux")]
    granting: Option<JoinHandle<Result<()>>>,
}

impl Studio {
    pub fn load(root: PathBuf) -> Result<Self> {
        let loaded = State::load(&root)
            .with_context(|| format!("配置无法读取，原文件已保留在 {}", root.display()))?;
        let onboarding = loaded.is_none().then_some(0);
        let saved = loaded.unwrap_or_default();

        let layout = Config::example();
        let selected = layout
            .kanata
            .keys
            .iter()
            .position(|k| k == "e")
            .unwrap_or_default();
        #[cfg(target_os = "linux")]
        let devices = backend::devices();
        let draft = saved.clone();
        let sync = SyncPanel {
            id: saved.gist.clone(),
            ..SyncPanel::default()
        };
        Ok(Self {
            system: Default::default(),
            panel: [
                crate::controls::Panel::new(true),
                crate::controls::Panel::new(false),
            ],
            login: crate::startup::enabled(&root),
            next_scan: std::time::Instant::now(),
            root,
            saved,
            draft,
            layout,
            onboarding,
            preset: 0,
            learn: Default::default(),
            page: 0,
            edit: Default::default(),
            windows: Default::default(),
            capture: None,
            output_panel: None,
            layer: 0,
            selected,
            #[cfg(target_os = "linux")]
            devices,
            game: Default::default(),
            game_name: String::new(),
            selected_game: String::new(),
            engine: None,
            ready: false,
            #[cfg(target_os = "linux")]
            gnome_status: None,
            sync,
            updates: Default::default(),
            message: String::new(),
            failed: false,
            next_refresh: std::time::Instant::now(),
            clear_at: None,
            #[cfg(target_os = "linux")]
            pending_access: None,
            #[cfg(target_os = "linux")]
            granting: None,
        })
    }
    pub(crate) fn begin(&mut self, restart: Option<u8>, login: bool) -> bool {
        let [keyboard, mouse, pad] = self.saved.auto_enable;
        let mask =
            restart.unwrap_or(u8::from(keyboard) | (u8::from(mouse) << 1) | (u8::from(pad) << 2));
        self.resume(mask);
        !login || self.onboarding.is_some() || self.failed
    }
    fn refresh_external(&mut self) {
        if self.capture.is_some() || self.windows.editing() || self.sync.task.is_some() {
            return;
        }
        #[cfg(target_os = "linux")]
        if self.granting.is_some() || self.pending_access.is_some() {
            return;
        }
        let Ok(Some(next)) = State::load(&self.root) else {
            return;
        };
        if self.onboarding.is_none() && next == self.saved {
            return;
        }
        if self.onboarding.is_none() && self.dirty() {
            self.failed = true;
            self.message = "磁盘配置已更新。已保留当前草稿，撤销修改可载入磁盘配置。".into();
            return;
        }
        let changed = self.saved.profile != next.profile
            || self.saved.commands != next.commands
            || self.onboarding.is_some();
        if changed {
            self.game = Default::default();
            self.engine.take();
            self.stop_services(6);
            self.layer = 0;
            self.edit = Default::default();
            self.notice("已载入外部配置。请检查映射后再启用。");
        }
        self.sync.id = next.gist.clone();
        self.sync.pending = None;
        self.onboarding = None;
        self.saved = next.clone();
        self.draft = next;
    }
    fn dirty(&self) -> bool {
        self.draft.fullscreen != self.saved.fullscreen
            || self.draft.auto_update != self.saved.auto_update
            || self.draft.auto_enable != self.saved.auto_enable
            || self.draft.favorites != self.saved.favorites
            || self.draft.pending_apps != self.saved.pending_apps
            || self.draft.commands != self.saved.commands
            || self.draft.profile != self.saved.profile
            || self.draft.device != self.saved.device
            || self.draft.peripherals != self.saved.peripherals
    }
    fn notice(&mut self, text: impl Into<String>) {
        self.message = text.into();
        self.clear_at = Some(std::time::Instant::now() + Duration::from_secs(6));
        self.failed = false;
    }
    fn report(&mut self, result: Result<()>, text: &str) {
        match result {
            Ok(()) => self.notice(text),
            Err(e) => {
                self.failed = true;
                self.message = format!("{e:#}");
            }
        }
    }
    fn commit(&mut self, next: State) -> Result<()> {
        next.save(&self.root, self.onboarding.is_none().then_some(&self.saved))?;
        self.draft = next.clone();
        self.sync.pending = None;
        self.saved = next;
        Ok(())
    }
    fn save(&mut self) -> Result<()> {
        backend::check(&self.root, &self.draft)?;
        let mouse_changed = self.draft.peripherals.mouse != self.saved.peripherals.mouse
            || !self
                .draft
                .profile
                .controls
                .same_device(&self.saved.profile.controls, true);
        let pad_changed = self.draft.peripherals.pad != self.saved.peripherals.pad
            || !self
                .draft
                .profile
                .controls
                .same_device(&self.saved.profile.controls, false);
        let keyboard_changed = self.draft.device != self.saved.device
            || self.draft.profile.hold_ms != self.saved.profile.hold_ms
            || self.draft.profile.caps_ms != self.saved.profile.caps_ms
            || self.draft.profile.space != self.saved.profile.space
            || self.draft.profile.caps != self.saved.profile.caps
            || self.draft.commands != self.saved.commands
            || self.draft.profile.layers != self.saved.profile.layers
            || self.draft.profile.base != self.saved.profile.base;
        let mask = self.active()
            & (u8::from(keyboard_changed)
                | (u8::from(mouse_changed) << 1)
                | (u8::from(pad_changed) << 2));
        self.commit(self.draft.clone())?;
        self.onboarding = None;
        if mask != 0 {
            self.stop_services(mask);
            self.resume(mask);
            ensure!(!self.failed, "已保存，{}", self.message);
        }
        Ok(())
    }
    fn start(&mut self) -> Result<()> {
        #[cfg(target_os = "linux")]
        if let Some(paths) = backend::needs_access(&self.saved.device)? {
            self.pending_access = Some(paths);
            anyhow::bail!("启用键盘需要系统授权");
        }
        self.ready = false;
        self.engine = Some(Engine::start(&self.root, &self.saved, &self.saved.device)?);
        Ok(())
    }
    fn toggle(&mut self, ui: &mut Ui<'_>) {
        if self.engine.is_some() {
            if ui.button("暂停").outline().clicked() {
                self.engine.take();
                self.notice("键盘已恢复系统输入");
            }
        } else if ui
            .button("启用键盘")
            .primary()
            .disabled(self.dirty())
            .clicked()
        {
            self.game.manual(1);
            let result = self.start();
            self.report(
                result,
                "按住空格试试 E、S、D、F。紧急退出请同时按左 Ctrl + 空格 + Esc。",
            );
        }
    }
    fn check_engine(&mut self) {
        if let Some(engine) = &mut self.engine {
            match engine.poll(&self.root) {
                Ok(ready) => self.ready = ready,
                Err(e) => {
                    self.engine.take();
                    self.report(Err(e), "");
                }
            }
        }
    }
    fn tick(&mut self, ui: &mut Ui<'_>) {
        for i in 0..2 {
            if let Some((result, message)) = self.panel[i].tick(ui) {
                if result.is_err() {
                    self.page = 3 + i;
                }
                self.report(result, message);
            }
        }
        if std::time::Instant::now() >= self.next_scan {
            self.next_scan = std::time::Instant::now() + Duration::from_secs(2);
            if matches!(self.page, 3 | 4) {
                self.panel[self.page - 3].refresh();
            }
            #[cfg(target_os = "linux")]
            if self.page == 0
                && self
                    .gnome_status
                    .is_some_and(|s| !s.connected && s.installed)
            {
                self.gnome_status = None;
            }
            #[cfg(target_os = "linux")]
            if self.page == 1 {
                self.devices = backend::devices();
                self.gnome_status = None;
                self.login = crate::startup::enabled(&self.root);
            }
        }
        if self.engine.is_some() {
            ui.request_repaint_after(Duration::from_millis(450));
        }
        self.check_engine();
        #[cfg(target_os = "linux")]
        if let Some(task) = &self.granting {
            ui.request_repaint_after(Duration::from_millis(250));
            if task.is_finished() {
                let result = self
                    .granting
                    .take()
                    .unwrap()
                    .join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("授权进程异常退出")));
                let result = result.and_then(|_| self.start());
                self.report(result, "已启用键盘。按住空格试试 E、S、D、F。");
            }
        }
        if let Some(task) = &self.sync.task {
            ui.request_repaint_after(Duration::from_millis(200));
            if task.is_finished() {
                let result = self
                    .sync
                    .task
                    .take()
                    .unwrap()
                    .join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("同步任务异常退出")));
                match result {
                    Err(e) => self.report(Err(e), ""),
                    Ok((reply, warning)) => {
                        self.sync.token.clear();
                        match reply {
                            Reply::Uploaded(id, profile, apps) => {
                                self.sync.id = id.clone();
                                let mut next = self.saved.clone();
                                next.uploaded(id, profile, apps);
                                let result = next
                                    .save(&self.root, Some(&self.saved))
                                    .context("已上传，但本机未保存同步信息，请复制 Gist ID");
                                if result.is_ok() {
                                    self.draft.gist = next.gist.clone();
                                    self.draft.synced = next.synced.clone();
                                    self.draft.synced_apps = next.synced_apps.clone();
                                    self.saved = next;
                                }
                                self.report(result, "已备份到 GitHub，其他电脑可用同一账号下载");
                            }
                            Reply::Downloaded(id, p, source) => {
                                let mut state = self.saved.clone();
                                state.replace_with_apps(p, false, source.apps.as_ref());
                                let copying = source.copying;
                                self.sync.pending = Some(Preview { id, source, state });
                                self.notice(if copying {
                                    "已生成本机副本，请核对差异。确认后仅修改这台电脑。"
                                } else {
                                    "已下载，请核对后再替换本地方案"
                                });
                            }
                            Reply::Forgotten => self.notice("已清除本机保存的令牌"),
                        }
                        if warning {
                            self.message.push_str("。系统钥匙串不可用，未保存令牌");
                        }
                    }
                }
            }
        }
    }

    fn header(&mut self, ui: &mut Ui<'_>) {
        let narrow = ui.window_size().0 < 990.;
        let t = ui.theme();
        ui.row().w_fill().items_center().gap(12).children(|ui| {
            ui.image(crate::desktop::icon(false)).size(32, 32);
            ui.text("Tapfold").text_size(21).font_bold();
            if self.onboarding.is_some() {
                ui.spacer();
                ui.text(format_args!("{SYSTEM}   /   首次设置")).muted();
                return;
            }
            let before = self.page;
            ui.row().pl(18).gap(6).items_center().children(|ui| {
                for &(id, name) in TABS {
                    let button = ui.button(name).w(if id == 5 {
                        92
                    } else if narrow {
                        52
                    } else {
                        72
                    });
                    if (if self.page == id {
                        button.primary()
                    } else {
                        button.ghost()
                    })
                    .clicked()
                    {
                        self.page = id;
                    }
                }
            });
            ui.spacer();
            if self.dirty() {
                self.save_row(ui);
            }
            if self.updates.available()
                && self.page != 1
                && ui.button("新版已就绪").small().outline().clicked()
            {
                self.page = 1;
            }
            for (id, icon, name) in [
                (2, IconName::Cloud, "同步"),
                (1, IconName::Settings, "设置"),
            ] {
                let button = ui.button(name);
                let button = if narrow { button } else { button.icon(icon) };
                if (if self.page == id {
                    button.primary()
                } else {
                    button.ghost()
                })
                .clicked()
                {
                    self.page = id;
                }
            }
            if before != self.page {
                self.next_scan = std::time::Instant::now();
                if self.page == 1 {
                    self.login = crate::startup::enabled(&self.root);
                }
                if !self.failed {
                    self.message.clear();
                }
            }
        });
        ui.row().w_fill().h(1).bg(t.border).children(|_| {});
    }
    fn device_heading(&mut self, ui: &mut Ui<'_>) {
        let (heading, bit, idx) = match self.page {
            3 => ("鼠标", 2, 1),
            4 => ("手柄", 4, 2),
            _ => ("键盘", 1, 0),
        };
        let running = self.active() & bit != 0;
        let t = ui.theme();
        ui.row().w_fill().gap(12).items_center().children(|ui| {
            ui.text(format_args!("{heading}映射"))
                .text_size(22)
                .font_bold();
            let description = if idx == 0 {
                let p = &self.draft.profile;
                let n: usize = (0..p.count()).map(|i| p.map(i).len()).sum();
                format!("{} 个键层  ·  {n} 项绑定", p.count())
            } else {
                format!(
                    "{} 个键层  ·  {} 项绑定",
                    1 + self.draft.profile.controls.layer_keys(idx == 1).len(),
                    self.draft.profile.controls.count(idx == 1)
                )
            };
            ui.text(description).muted().text_sm();
            ui.spacer();
            if idx == 0 {
                if ui.button("使用指南").small().ghost().clicked() {
                    self.page = 6;
                }
                self.search_bindings(ui);
            }
            ui.text(if self.game.held & bit != 0 {
                "全屏游戏中 · 已暂停"
            } else if !running {
                "未启用"
            } else if idx == 0 && !self.ready {
                "正在启动"
            } else {
                "运行中"
            })
            .text_sm()
            .text_color(if running {
                t.accent
            } else {
                t.muted_foreground
            });
            if idx == 0 {
                self.toggle(ui);
            } else if running {
                if ui.button("暂停").outline().clicked() {
                    self.stop_services(bit);
                }
            } else if ui
                .button(format_args!("启用{heading}"))
                .primary()
                .disabled(self.dirty())
                .clicked()
            {
                self.manual_resume(bit);
            }
        });
    }
    fn wizard(&mut self, ui: &mut Ui<'_>, step: usize) {
        let t = ui.theme();
        ui.column()
            .w_fill()
            .max_w(690)
            .self_center()
            .pt(24)
            .gap(22)
            .children(|ui| self.wizard_body(ui, step, t));
    }
    fn wizard_body(&mut self, ui: &mut Ui<'_>, step: usize, t: cpui::Theme) {
        ui.row().w_fill().items_center().gap(12).children(|ui| {
            for (i, title) in ["选方案", "保存设置", "动手试用"].iter().enumerate() {
                ui.text(format_args!("0{}   {title}", i + 1))
                    .font_semibold()
                    .text_color(if step >= i {
                        t.accent
                    } else {
                        t.muted_foreground
                    });
                if i != 2 {
                    ui.row()
                        .w_fill()
                        .h(2)
                        .bg(if step > i { t.accent } else { t.border })
                        .children(|_| {});
                }
            }
        });
        match step {
            0 => {
                ui.text("轻按如常，长按展开。").text_size(32).font_bold();
                ui.text("按住空格，用左手移动光标。松开空格，继续打字。")
                    .muted();
                ui.row()
                    .w_fill()
                    .p(22)
                    .gap(12)
                    .rounded(16)
                    .bg(t.muted)
                    .items_center()
                    .justify_center()
                    .children(|ui| {
                        for (i, (name, key)) in [
                            ("Space", "按住"),
                            ("E", "向上"),
                            ("S", "向左"),
                            ("D", "向下"),
                            ("F", "向右"),
                        ]
                        .iter()
                        .enumerate()
                        {
                            if i == 1 {
                                ui.text("+").text_size(22).muted();
                            }
                            let fg = if i == 0 {
                                t.accent_foreground
                            } else {
                                t.foreground
                            };
                            ui.column()
                                .size(if i == 0 { 156 } else { 78 }, 78)
                                .rounded(10)
                                .bg(if i == 0 { t.accent } else { t.surface })
                                .justify_center()
                                .items_center()
                                .gap(4)
                                .children(|ui| {
                                    ui.text(name).font_bold().text_size(19).text_color(fg);
                                    ui.text(key).text_sm().text_color(fg);
                                });
                        }
                    });
                ui.heading("从一套键位开始");
                for (i, label, detail) in [
                    (
                        0,
                        "默认推荐",
                        "文字编辑、选区、浏览器、开发工具、窗口和指针",
                    ),
                    (1, "精简导航", "先学四个方向键，之后可恢复默认推荐"),
                ] {
                    ui.row().w_fill().items_center().gap(20).children(|ui| {
                        if ui.radio(&mut self.preset, i, label).changed() {
                            self.draft.profile = Profile::preset(i == 0);
                        }
                        ui.text(detail).muted();
                    });
                }
                ui.text("轻按空格正常输入，轻按 Caps Lock 切换大小写。长按动作可以在窗口层设置。")
                    .text_sm()
                    .muted();
            }
            _ => {
                ui.title("先保存，再练习一个动作");
                ui.text(format_args!(
                    "{}   ·   {SYSTEM}   ·   空格层 {} 项   ·   Caps 层 {} 项",
                    if self.preset == 0 {
                        "默认推荐"
                    } else {
                        "精简导航"
                    },
                    self.draft.profile.space.len(),
                    self.draft.profile.caps.len()
                ));
                ui.row().items_center().gap(16).children(|ui| {
                    ui.text("长按时间");
                    ui.select(&mut self.draft.profile.hold_ms, &DELAYS).w(200);
                });
                ui.card().w_fill().gap(10).children(|ui| {
                    ui.heading("接下来只做三件事");
                    ui.text("1. 保存设置。此时键盘还没有启用，正常输入不受影响。")
                        .w_fill();
                    ui.text("2. 点击「启用键盘」，在练习框里试试空格 + S / F 移动光标。")
                        .w_fill();
                    ui.text("3. 松开空格继续输入。熟悉后再收藏一个常用窗口。")
                        .w_fill();
                    ui.text(
                        "紧急退出请同时按左 Ctrl + 空格 + Esc。有托盘时关闭窗口会继续运行，选择托盘里的「退出 Tapfold」会停止映射。",
                    )
                    .w_fill();
                });
                ui.text("容易误触？先用默认 200 ms，之后可在设置中调至 250 ms。请先退出其他键盘映射程序。").w_fill();
                ui.text("所有设置默认保存在本机。需要跨电脑使用时，点击「同步」。")
                    .muted();
            }
        }
        ui.separator();
        ui.row().w_fill().items_center().gap(12).children(|ui| {
            if step > 0 && ui.button("上一步").outline().clicked() {
                self.onboarding = Some(step - 1);
                self.message.clear();
            }
            ui.spacer();
            if step == 0 {
                let label = "下一步";
                if ui
                    .button(label)
                    .primary()
                    .icon_end(IconName::ArrowRight)
                    .clicked()
                {
                    self.onboarding = Some(step + 1);
                    self.message.clear();
                }
            } else if ui.button("保存并进入 Tapfold").primary().clicked() {
                let result = self.save();
                if result.is_ok() {
                    self.page = 6;
                }
                self.report(result, "设置已保存，键盘尚未启用。跟着下面的步骤试一次。");
            }
        });
    }

    fn device_panel(&mut self, ui: &mut Ui<'_>) {
        #[cfg(target_os="macos")]
        ui.text("在「系统设置 → 隐私与安全性 → 辅助功能」允许 Tapfold 控制键盘。功能键可能需要配合 Fn。").w_fill();
        #[cfg(windows)]
        ui.text("自动使用系统键盘。管理员窗口可能不响应映射。")
            .w_fill();
        #[cfg(target_os = "linux")]
        {
            ui.text("默认自动识别当前座席的实体键盘。切换或接入新键盘后，重新启用键盘即可。")
                .w_fill()
                .muted();
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text("键盘范围");
                ui.select(&mut self.draft.device, &self.devices).w(465);
                if ui
                    .button("刷新")
                    .icon(IconName::Refresh)
                    .outline()
                    .clicked()
                {
                    self.devices = backend::devices();
                }
                if self.draft.device != "auto" && ui.button("恢复自动").ghost().clicked() {
                    self.draft.device = "auto".into();
                }
            });
            if self.draft.device != "auto"
                && !self.devices.iter().any(|(id, _)| *id == self.draft.device)
            {
                ui.text("指定的键盘未连接。可以恢复自动识别。").muted();
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn access_prompt(&mut self, ui: &mut Ui<'_>) {
        if self.granting.is_some() {
            ui.heading("正在等待系统授权…");
            return;
        }
        let Some(paths) = &self.pending_access else {
            return;
        };
        let count = paths.len();
        ui.column().w_fill().max_w(620).self_center().pt(40).gap(18).children(|ui|{
            ui.title("允许 Tapfold 使用键盘");
            ui.text(format_args!("检测到 {count} 把键盘。需要访问键盘和虚拟输入设备，才能应用快捷键。")).w_fill();
            ui.text("系统授权后，此 Linux 账号下的程序可读取这些键盘的输入并模拟按键。仅在可信账号下授权。设备重连或重启后可能需要再次授权。").muted().w_fill();
            ui.row().w_fill().items_center().gap(12).children(|ui|{
                if ui.button("暂不启用").outline().clicked(){self.pending_access=None;self.message.clear();}
                ui.spacer();
                if ui.button("授权并启用").primary().clicked(){
                    let Some(paths)=self.pending_access.take() else{return};
                    let device=self.saved.device.clone();
                    self.granting=Some(thread::spawn(move||backend::grant(&device,&paths)));
                    ui.request_repaint();
                }
            });
        });
    }
    fn save_row(&mut self, ui: &mut Ui<'_>) {
        if self.dirty() && ui.button("撤销修改").ghost().clicked() {
            self.draft = self.saved.clone();
            self.edit = Default::default();
            self.next_refresh = std::time::Instant::now();
            self.message.clear();
        }
        let label = if self.active() != 0 {
            "保存并应用"
        } else {
            "保存配置"
        };
        if ui.button(label).primary().disabled(!self.dirty()).clicked() {
            let result = self.save();
            self.report(result, "已通过 Kanata 校验并保存");
        }
    }

    #[cfg(target_os = "linux")]
    fn desktop_warning(&mut self, ui: &mut Ui<'_>) {
        use crate::applications::gnome;
        if self.page != 0 || self.onboarding.is_some() || self.draft.profile.windows.is_empty() {
            return;
        }
        let gnome::Status {
            connected,
            installed,
            ..
        } = *self.gnome_status.get_or_insert_with(gnome::status);
        if connected {
            return;
        }
        ui.row().w_fill().items_center().gap(10).children(|ui| {
            let message = if installed {
                "窗口组件未连接，已阻止新建窗口。请注销并重新登录 GNOME，再打开 Tapfold。"
            } else {
                "请先安装 GNOME 窗口组件。未连接时只尝试切换现有的 X11 窗口。"
            };
            ui.text(message).text_sm().muted().w_fill();
            if ui.button("组件设置").small().outline().clicked() {
                self.page = 1;
                self.gnome_status = None;
            }
        });
    }

    fn game_settings(&mut self, ui: &mut Ui<'_>) {
        #[cfg(windows)]
        if let Some(cpui::FileDialogOutcome::Chosen([path])) = ui.file_dialog_outcome("game")
            && let Some(name) = path.file_name().and_then(|s| s.to_str())
        {
            self.game_name = name.into();
        }
        let mut add = false;
        let settings = &mut self.draft.fullscreen;
        ui.card().w_fill().gap(12).p(18).children(|ui| {
            ui.row().w_fill().items_center().gap(12).children(|ui| {
                ui.heading("全屏游戏");
                if self.game.held != 0 {ui.badge("已自动暂停");}
                ui.spacer();
                ui.switch(&mut settings.enabled,"自动暂停映射");
            });
            ui.text("仅在列表中的游戏全屏且位于前台时暂停。切出游戏或退出全屏后，只恢复之前运行的映射。")
                .text_sm().muted().w_fill();
            if !settings.enabled {return;}
            ui.row().w_fill().gap(18).items_center().children(|ui| {
                ui.text("暂停设备");
                ui.spacer();
                for (value, label) in settings.devices.iter_mut().zip(["键盘","鼠标","手柄"]) {
                    ui.checkbox(value,label);
                }
            });
            if !settings.devices.contains(&true) {
                let danger = ui.theme().danger; ui.text("请至少选择一种设备。").text_color(danger);
            }
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                let mut items=vec![(String::new(),format!("查看或搜索游戏 · {} 项",settings.games.len()))];
                items.extend(settings.games.iter().map(|n|(n.clone(),n.clone())));
                ui.combobox(&mut self.selected_game,&items).w_fill();
                if ui.button("移除").outline().disabled(self.selected_game.is_empty()).clicked() {
                    settings.games.retain(|g|g!=&self.selected_game);
                    self.selected_game.clear();
                }
            });
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                ui.text_input(&mut self.game_name).placeholder(if cfg!(windows) {
                    "游戏程序名，例如 Game.exe"
                } else {"窗口类名或应用 ID，例如 steam_app_730"}).w_fill();
                #[cfg(windows)]
                if ui.button("选程序").outline().clicked(){
                    ui.show_file_dialog("game",cpui::FileDialog::open_file());
                }
                add = ui.button("添加").outline().disabled(self.game_name.trim().is_empty()).clicked();
            });
            #[cfg(target_os="linux")]
            ui.text("X11 使用窗口管理器的全屏标记。GNOME Wayland 需要第 4 版窗口组件，更新后请注销重登。").text_sm().muted().w_fill();
        });
        if add {
            let result = settings.add(&self.game_name);
            if result.is_ok() {
                self.selected_game = self.game_name.trim().into();
                self.game_name.clear();
            }
            self.report(result, "已添加游戏，保存后生效");
        }
    }

    fn settings(&mut self, ui: &mut Ui<'_>) {
        ui.title("设置");
        self.defaults_settings(ui);
        ui.card().w_fill().gap(14).p(18).children(|ui| {
            ui.row().w_fill().items_center().gap(16).children(|ui| {
                ui.heading("登录与启动");
                ui.spacer();
                let mut on = self.login;
                if ui.switch(&mut on, "登录时启动到托盘").changed() {
                    let result = crate::startup::register(&self.root, on);
                    self.login = crate::startup::enabled(&self.root);
                    self.report(
                        result,
                        if on {
                            "登录后将自动启动 Tapfold"
                        } else {
                            "已关闭登录自启"
                        },
                    );
                }
            });
            ui.separator();
            ui.row().w_fill().gap(24).items_center().children(|ui| {
                ui.text("打开 Tapfold 时自动启用");
                ui.spacer();
                for (value, label) in self
                    .draft
                    .auto_enable
                    .iter_mut()
                    .zip(["键盘", "鼠标", "手柄"])
                {
                    ui.switch(value, label);
                }
            });
            ui.text("仅在这台电脑生效。缺少设备或权限时会打开窗口提示。")
                .muted()
                .text_sm();
        });
        self.game_settings(ui);
        let can_install = !self.dirty() && self.sync.task.is_none();
        self.updates
            .settings(ui, &mut self.draft.auto_update, can_install);
        ui.heading("键盘与长按");
        self.device_panel(ui);
        ui.separator();
        ui.row().items_center().gap(16).children(|ui| {
            ui.heading("长按时间");
            ui.select(&mut self.draft.profile.hold_ms, &DELAYS).w(200);
            ui.text("Caps Lock");
            ui.select(
                &mut self.draft.profile.caps_ms,
                &[
                    (None, "跟随默认"),
                    (Some(120), "120 ms"),
                    (Some(150), "150 ms"),
                    (Some(200), "200 ms"),
                    (Some(250), "250 ms"),
                    (Some(300), "300 ms"),
                ],
            )
            .w(145);
        });
        ui.text("轻按动作可在基础层修改。紧急退出请同时按左 Ctrl + 空格 + Esc。")
            .w_fill();
        ui.separator();
        #[cfg(target_os = "linux")]
        {
            use crate::applications::gnome;
            let gnome::Status {
                connected: available,
                installed,
                rotation,
                ..
            } = *self.gnome_status.get_or_insert_with(gnome::status);
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.heading("GNOME 窗口管理");
                ui.badge(if available && !rotation {
                    "可更新"
                } else if available {
                    "已连接"
                } else if installed {
                    "等待连接"
                } else {
                    "未安装"
                });
                ui.spacer();
                if ui.button("刷新状态").ghost().clicked() {
                    self.gnome_status = None;
                }
                if ui
                    .button(if installed {
                        "更新组件"
                    } else {
                        "安装并启用"
                    })
                    .outline()
                    .clicked()
                {
                    self.report(gnome::install(), "已安装本机组件。请注销并重新登录 GNOME。");
                    self.gnome_status = None;
                }
            });
            ui.text(if available && !rotation {
                "更新组件并重新登录 GNOME 后，多窗口将按最近使用顺序轮换。"
            } else if available {
                "应用按键可切换、最小化或按最近使用顺序轮换窗口。"
            } else {
                "未连接时只尝试切换已有的 X11 窗口，不会启动应用。安装或更新后请注销并重新登录 GNOME。"
            })
            .muted()
            .w_fill();
            ui.separator();
        }
        ui.text(format_args!(
            "Tapfold {}  ·  {}  ·  {}",
            env!("CARGO_PKG_VERSION"),
            if cfg!(target_os = "macos") {
                "Core Graphics"
            } else {
                "Kanata 1.11.0"
            },
            self.root.display()
        ))
        .text_sm()
        .muted()
        .w_fill();
    }

    fn submit(&mut self, ui: &mut Ui<'_>, job: Job) {
        let saved = self.saved.clone();
        let id = self.sync.id.clone();
        let token = if matches!(job, Job::Forget) {
            self.sync.token.clear();
            String::new()
        } else {
            self.sync.token.clone()
        };
        let remember = self.sync.remember;
        self.sync.pending = None;
        self.sync.task = Some(thread::spawn(move || {
            cloud::run(job, saved, id, token, remember)
        }));
        self.notice("正在处理请求…");
        ui.request_repaint();
    }

    fn replace(&mut self, p: Profile, from: Option<(String, Box<cloud::Source>)>) -> Result<()> {
        ensure!(!self.dirty(), "请先保存或撤销本地修改");
        let mut next = self.saved.clone();
        if let Some((id, baseline)) = from {
            baseline.apply(&mut next, id, p);
        } else {
            next.replace(p, true);
        }
        backend::check(&self.root, &next)?;
        self.layer = 0;
        self.edit = Default::default();
        self.commit(next)?;
        self.game = Default::default();
        self.stop_services(6);
        self.engine.take();
        self.sync.pending = None;
        self.sync.id = self.saved.gist.clone();
        Ok(())
    }

    fn cloud_panel(&mut self, ui: &mut Ui<'_>) {
        let busy = self.sync.task.is_some();
        let blocked = busy || self.dirty();
        let sources: Vec<_> = crate::profile::sources().collect();
        let (_, other) = sources[self.sync.source];
        let status = if self.saved.gist.is_empty() {
            "尚未关联 Gist"
        } else if self.saved.matches_sync() {
            "与上次同步一致"
        } else {
            "本机有改动"
        };
        ui.row().w_fill().items_center().gap(12).children(|ui| {
            ui.title("同步");
            ui.badge(SYSTEM);
            ui.text(status).text_sm().muted();
            ui.spacer();
            if self.sync.pending.is_none()
                && ui
                    .button(if self.sync.advanced {
                        "收起设置"
                    } else {
                        "连接设置"
                    })
                    .ghost()
                    .disabled(busy)
                    .clicked()
            {
                self.sync.advanced = !self.sync.advanced;
            }
        });
        if busy {
            ui.text("正在处理同步请求…").muted();
        } else if blocked {
            ui.text("请先保存或撤销本机修改，再同步。").muted();
        }
        if self.sync.pending.is_none() {
            if self.sync.advanced {
                ui.card().w_fill().p(18).gap(12).children(|ui| {
                    ui.heading("GitHub Gist");
                    ui.text_input(&mut self.sync.token)
                        .password()
                        .w_fill()
                        .placeholder("GitHub 令牌，需 Gists 权限。留空使用系统钥匙串")
                        .disabled(busy);
                    ui.row().w_fill().items_center().gap(12).children(|ui| {
                        ui.checkbox(&mut self.sync.remember, "成功后保存到系统钥匙串")
                            .disabled(busy);
                        ui.spacer();
                        if ui.button("清除本机令牌").ghost().disabled(busy).clicked() {
                            self.submit(ui, Job::Forget);
                        }
                    });
                    ui.row().w_fill().items_center().gap(10).children(|ui| {
                        ui.text("Gist ID");
                        ui.text_input(&mut self.sync.id)
                            .placeholder("留空自动查找，有多份时指定 ID")
                            .w_fill()
                            .disabled(busy);
                        if ui
                            .button("复制 ID")
                            .outline()
                            .disabled(self.sync.id.is_empty())
                            .clicked()
                        {
                            ui.copy_text(&self.sync.id);
                            self.notice("已复制 Gist ID");
                        }
                        if ui.button("自动查找").ghost().disabled(busy).clicked() {
                            self.sync.id.clear();
                        }
                    });
                });
            }
            ui.card().w_fill().p(20).gap(14).children(|ui|{
                ui.heading("同步本机方案");
                ui.text(format!("在 {SYSTEM} 电脑间同步键盘、鼠标、手柄和窗口收藏。下载后先预览，再决定是否替换。")).w_fill();
                ui.checkbox(&mut self.sync.keys_only,"仅上传方案，不更新应用清单").disabled(busy);
                ui.text(if self.sync.keys_only {"保留云端已有的应用清单。方案仍包含收藏编号和你选择公开的名称。"}else{"上传包含应用名称和路径，知道 Gist 链接的人也能查看。本机命令和窗口标题不上传。"}).w_fill().text_sm().muted();
                ui.row().gap(12).items_center().children(|ui|{
                    if ui.button("上传本机方案").primary().disabled(blocked).clicked(){self.submit(ui, Job::Upload(!self.sync.keys_only));}
                    if ui.button("下载并预览").outline().disabled(blocked).clicked(){self.submit(ui, Job::Download);}
                });
            });
            ui.row().w_fill().items_center().gap(12).children(|ui| {
                ui.text("从其他系统复制键位");
                let items = [(0usize, sources[0].1), (1, sources[1].1)];
                ui.select(&mut self.sync.source, &items)
                    .w(150)
                    .disabled(busy);
                ui.text(format!("→  {SYSTEM}")).muted();
                ui.spacer();
                if ui.button("预览键位").outline().disabled(blocked).clicked() {
                    self.submit(ui, Job::CopyKeys(sources[self.sync.source].0));
                }
            });
            ui.text("只复制键盘层、键位和长按时间。保留本机鼠标、手柄和应用收藏。")
                .muted()
                .text_sm()
                .w_fill();
        }
        if let Some(Preview {
            id,
            source,
            state: preview,
        }) = self.sync.pending.clone()
        {
            let p = &preview.profile;
            ui.card().w_fill().p(18).gap(10).children(|ui| {
                ui.row().w_fill().items_center().gap(12).children(|ui| {
                    ui.heading(if source.copying {
                        "跨系统键位预览"
                    } else {
                        "下载预览"
                    });
                    ui.badge(if source.copying {
                        format!("{other} → {SYSTEM}")
                    } else {
                        SYSTEM.to_owned()
                    });
                    ui.spacer();
                    ui.text(format!("{} ms", p.hold_ms)).text_sm().muted();
                });
                ui.text(if source.copying {
                    "确认后只替换本机键盘设置。其他设备和窗口收藏不会被覆盖。"
                } else {
                    "确认前请检查键位变化和应用关联。确认后才会写入本机。"
                })
                .w_fill();
                ui.text(format!(
                    "{} 个窗口收藏，{} 个需要重新关联本机应用",
                    p.windows.len(),
                    p.windows
                        .keys()
                        .filter(|id| !preview.favorites.contains_key(*id))
                        .count()
                ))
                .text_sm()
                .muted();
                if let Some(apps) = &source.apps {
                    ui.heading("应用清单");
                    ui.text("以下是云端路径。可用的本机关联优先保留。")
                        .text_sm()
                        .muted()
                        .w_fill();
                    for (key, entry) in &apps.entries {
                        if p.windows.contains_key(key) {
                            let info = if entry.desktop.is_empty() {
                                &entry.class
                            } else {
                                &entry.desktop
                            };
                            ui.text(format!(
                                "{} · {} · {}",
                                preview.favorite_name(key),
                                info,
                                if preview.favorites.contains_key(key) {
                                    "已匹配"
                                } else {
                                    "待关联"
                                }
                            ))
                            .text_sm()
                            .w_fill();
                        }
                    }
                }
                ui.heading("键位变化");
                let old = &self.saved.profile;
                let mut changed = 0;
                for layer in 0..p.count() {
                    let prior = old.find(p.trigger(layer));
                    let changes: Vec<_> = self
                        .layout
                        .kanata
                        .keys
                        .iter()
                        .filter(|k| prior.map_or("", |n| old.get(n, k)) != p.get(layer, k))
                        .map(|k| {
                            let v = p.get(layer, k);
                            format!(
                                "{} → {}",
                                key_name(k),
                                if let Some(id) = crate::windows::reference(v) {
                                    p.windows
                                        .get(id)
                                        .filter(|s| !s.is_empty())
                                        .map(String::as_str)
                                        .unwrap_or_else(|| preview.favorite_name(id))
                                } else if v == "local"
                                    && !self
                                        .saved
                                        .commands
                                        .contains_key(&format!("{}:{k}", p.trigger(layer)))
                                {
                                    "待设置命令"
                                } else {
                                    if v.is_empty() {
                                        "恢复原键"
                                    } else {
                                        v.strip_prefix("shortcut:").unwrap_or_else(|| label(v))
                                    }
                                }
                            )
                        })
                        .collect();
                    if !changes.is_empty() || prior.is_none_or(|n| old.name(n) != p.name(layer)) {
                        changed += 1;
                        ui.text(format!(
                            "{} · {}  {}",
                            p.name(layer),
                            key_name(p.trigger(layer)),
                            changes.join("，")
                        ))
                        .w_fill();
                    }
                }
                for layer in &old.layers {
                    if p.find(&layer.trigger).is_none() {
                        changed += 1;
                        ui.text(format!("移除键层 · {}", layer.name)).w_fill();
                    }
                }
                if p.hold_ms != old.hold_ms || p.caps_ms != old.caps_ms {
                    changed += 1;
                    ui.text(format!(
                        "长按时间 {} → {} ms，Caps Lock {} → {} ms",
                        old.hold_ms,
                        p.hold_ms,
                        old.caps_ms.unwrap_or(old.hold_ms),
                        p.caps_ms.unwrap_or(p.hold_ms)
                    ))
                    .w_fill();
                }
                if old.controls != p.controls {
                    ui.text(format!(
                        "将替换鼠标和手柄方案，绑定数 {} → {}，摇杆死区 {}% → {}%",
                        old.controls.bindings.len(),
                        p.controls.bindings.len(),
                        old.controls.dead_zone,
                        p.controls.dead_zone
                    ))
                    .w_fill();
                }
                if changed == 0 {
                    ui.text("键盘层和键位没有变化。").text_sm().muted();
                }
                ui.separator();
                ui.row().gap(12).children(|ui| {
                    if ui
                        .button(if source.copying {
                            "确认复制键位"
                        } else {
                            "确认替换本机方案"
                        })
                        .primary()
                        .disabled(blocked)
                        .clicked()
                    {
                        let result = self.replace(p.clone(), Some((id, source)));
                        self.report(result, "已保存到本机。请检查键位和应用关联，再启用映射。");
                    }
                    if ui.button("取消预览").ghost().clicked() {
                        self.sync.pending = None;
                        self.message.clear();
                    }
                });
            });
        }
        if self.sync.pending.is_none()
            && let Some(p) = self.saved.backup.clone()
        {
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                ui.text("最近一次替换前的方案已保留在本机。")
                    .text_sm()
                    .muted();
                ui.spacer();
                if ui
                    .button("撤回最近替换")
                    .outline()
                    .disabled(blocked)
                    .clicked()
                {
                    let result = self.replace(p.clone(), None);
                    self.report(result, "已撤回最近一次替换，映射已暂停。");
                }
            });
        }
    }
}

impl App for Studio {
    fn update(&mut self, app: &mut cpui::AppControl<'_>) {
        self.poll_dialog(app);
        if !app.is_window_visible(cpui::Window::MAIN) || app.is_window_minimized(cpui::Window::MAIN)
        {
            self.cancel_capture();
        }
        self.updates.poll(
            !cfg!(target_os = "macos") && self.onboarding.is_none() && self.saved.auto_update,
            app,
        );
        if self.updates.installed {
            let active = self.active();
            #[cfg(target_os = "linux")]
            self.system.restart.store(
                tray::RESTART | active | self.game.held,
                std::sync::atomic::Ordering::Release,
            );
            self.stop_services(active);
            app.quit();
            return;
        }
        self.update_tray(app);
    }
    fn close_requested(&mut self, window: cpui::Window) -> bool {
        if window == window_panel::popup() {
            self.dismiss_dialog();
            return true;
        }
        self.cancel_capture();
        if self.updates.installing() {
            return false;
        }
        #[cfg(target_os = "linux")]
        {
            if self.granting.is_some() {
                return false;
            }
            if self.pending_access.take().is_some() {
                self.message.clear();
            }
        }
        if self.sync.task.is_some() {
            self.notice("正在同步，请等待完成后再退出");
            return false;
        }
        if self.onboarding.is_none() && self.dirty() {
            self.page = 0;
            self.notice("有未保存的修改。请保存配置或撤销修改后再退出。");
            return false;
        }
        true
    }
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.window() == window_panel::popup() {
            self.window_dialog(ui);
            return;
        }
        if self.updates.installing() {
            ui.column()
                .fill()
                .items_center()
                .justify_center()
                .children(|ui| {
                    ui.heading("正在安装更新，请确认系统提示…");
                });
            return;
        }
        if self.capture.is_some() {
            self.capture_ui(ui);
            return;
        }
        self.tick(ui);
        ui.request_repaint_after(Duration::from_secs(1));
        if !self.failed
            && self
                .clear_at
                .is_some_and(|t| std::time::Instant::now() >= t)
        {
            self.message.clear();
            self.clear_at = None;
        }
        self.sync_tray();
        #[cfg(target_os = "linux")]
        if self.pending_access.is_some() || self.granting.is_some() {
            ui.scroll()
                .fill()
                .p(26)
                .gap(18)
                .children(|ui| self.access_prompt(ui));
            return;
        }
        self.script_dialog(ui);
        let workspace = self.onboarding.is_none() && matches!(self.page, 0 | 3 | 4);
        let wrap = if workspace { ui.column() } else { ui.scroll() };
        wrap.fill().px(20).py(16).gap(14).children(|ui| {
            self.header(ui);
            #[cfg(target_os = "linux")]
            self.desktop_warning(ui);
            if !self.message.is_empty() {
                let t = ui.theme();
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    ui.text(&self.message).w_fill().text_color(if self.failed {
                        t.danger
                    } else {
                        t.accent
                    });
                    if ui.button("关闭提示").ghost().small().clicked() {
                        self.message.clear();
                    }
                });
            }
            if let Some(step) = self.onboarding {
                self.wizard(ui, step);
            } else {
                match self.page {
                    0 | 3 | 4 => {
                        self.device_heading(ui);
                        ui.key(self.page, |ui| {
                            ui.row().fill().gap(16).children(|ui| {
                                if self.page == 0 {
                                    self.layer_sidebar(ui);
                                } else {
                                    self.panel[self.page - 3]
                                        .sidebar(ui, &mut self.draft.profile.controls);
                                }
                                let pane_width = crate::sidebar::pane_width(ui);
                                ui.scroll()
                                    .w(pane_width)
                                    .h_fill()
                                    .gap(14)
                                    .p(2)
                                    .children(|ui| {
                                        if self.page == 0 {
                                            self.editor(ui);
                                        } else {
                                            let choices = self.draft.choices();
                                            if self.panel[self.page - 3].show(
                                                ui,
                                                &mut self.draft.peripherals,
                                                &mut self.draft.profile.controls,
                                                &choices,
                                            ) {
                                                self.output_panel =
                                                    Some(editor::Output::Device(self.page - 3));
                                                self.start_capture(ui);
                                            }
                                        }
                                    });
                            });
                        });
                    }
                    5 => self.window_manager(ui),
                    6 => self.getting_started(ui),
                    1 => self.settings(ui),
                    _ => self.cloud_panel(ui),
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Context, Offscreen, Theme};

    #[cfg(target_os = "linux")]
    #[test]
    fn device_capture_accepts_navigation_instead_of_activating_the_form() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut studio = Studio::load(dir.path().into())?;
        studio.save()?;
        studio.page = 4;
        let mut target = Offscreen::new(1180., 760., 1.)?;
        let mut ctx = Context::new(crate::desktop::light());
        ctx.frame(&mut target, &mut studio);
        for (key, output) in [
            (cpui::Key::Enter, "Enter"),
            (cpui::Key::Delete, "Delete"),
            (cpui::Key::Home, "Home"),
        ] {
            studio.output_panel = Some(editor::Output::Device(1));
            studio.capture = Some(crate::capture::Capture::new("auto", false));
            ctx.input.push_shortcut(cpui::Shortcut::new(key));
            ctx.frame(&mut target, &mut studio);
            assert!(studio.capture.is_none());
            assert_eq!(studio.draft.profile.controls.bindings[0].output, output);
            assert!(studio.saved.profile.controls.bindings.is_empty());
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn keyboard_recording_edits_only_the_selected_draft_key() -> Result<()> {
        use cpui::{Key, Shortcut};
        let dir = tempfile::tempdir()?;
        let mut studio = Studio::load(dir.path().into())?;
        studio.save()?;
        studio.layer = 0;
        studio.selected = studio
            .layout
            .kanata
            .keys
            .iter()
            .position(|k| k == "e")
            .unwrap();
        let saved = studio.saved.profile.clone();
        let mut target = Offscreen::new(1180., 760., 1.)?;
        let mut ctx = Context::new(crate::desktop::light());
        ctx.frame(&mut target, &mut studio);
        for (key, action) in [
            (Shortcut::new(Key::Enter), "shortcut:Enter"),
            (Shortcut::new('p').ctrl().shift(), "shortcut:Ctrl+Shift+P"),
            (Shortcut::new(Key::Escape), "shortcut:Ctrl+Shift+P"),
        ] {
            studio.output_panel = Some(editor::Output::Keyboard);
            studio.capture = Some(crate::capture::Capture::new("auto", false));
            ctx.input.push_shortcut(key);
            ctx.frame(&mut target, &mut studio);
            assert!(studio.capture.is_none());
            assert_eq!(studio.draft.profile.get(0, "e"), action);
            assert_eq!(studio.saved.profile, saved);
        }
        Ok(())
    }
    #[test]
    fn render_flow() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut studio = Studio::load(dir.path().into())?;
        let mut target = Offscreen::new(1180., 760., 1.)?;
        let mut ctx = Context::new(Theme {
            motion: 0.,
            ..crate::desktop::light()
        });
        for i in 0..24 {
            if i >= 9 {
                studio.page = 0;
                studio.layer = 3;
                studio.selected = 14;
                studio.draft.bind(3, "1", "", Some("sh ~/bin/launch.sh"));
                ctx = Context::new(Theme {
                    motion: 0.,
                    ..crate::desktop::dark()
                });
                if i == 10 {
                    target = Offscreen::new(840., 640., 1.)?;
                }
                if i == 11 {
                    target = Offscreen::new(1040., 740., 1.)?;
                }
            }
            if i == 12 {
                target = Offscreen::new(1180., 760., 1.)?;
                studio.page = 3;
            }
            if i == 13 {
                if studio.draft.profile.find("spc+shift").is_none() {
                    studio.draft.profile.add("spc+shift", "文本选择")?;
                }
                studio.draft.bind(0, "rctl", "ret", None);
                studio.layer = 0;
                studio.edit.combinations = true;
            }
            if i == 14 {
                studio.layer = 0;
                studio.open_combo(0, "spc+alt");
            }
            if i == 15 {
                studio.open_form(None);
                studio.capture = Some(crate::capture::Capture::new("auto", false));
            }
            #[cfg(target_os = "linux")]
            if i == 16 {
                ctx.input
                    .push_shortcut(cpui::Shortcut::new(cpui::Key::Space).alt());
            }
            if i == 17 {
                studio.edit = Default::default();
                for (key, name) in [
                    ("menu", "通讯"),
                    ("caps+spc", "组合操作"),
                    ("caps+shift", "窗口增强"),
                    ("grv+shift", "指针定位"),
                    ("super", "应用切换"),
                    ("super+shift", "应用扩展"),
                    ("alt", "常用工具"),
                ] {
                    if studio.draft.profile.find(key).is_none() {
                        studio.draft.profile.add(key, name)?;
                    }
                }
                studio.layer = 0;
            }
            if i == 18 || i == 19 {
                target = Offscreen::new(840., 640., 1.)?;
                studio.page = i - 15;
            }
            if i >= 20 {
                target = if i == 21 {
                    Offscreen::new(840., 640., 1.)?
                } else {
                    Offscreen::new(1180., 760., 1.)?
                };
                studio.page = 5;
                studio.sample_windows(i)?;
            }
            if i == 3 {
                studio.save()?;
            }
            studio.onboarding = (i < 3).then_some(i.min(1));
            if i < 9 {
                studio.page = i.saturating_sub(3).min(3);
            }
            if i == 7 {
                studio.draft.profile.controls.starter();
                studio.save()?;
            }
            if i == 7 || i == 8 {
                studio.page = 4;
            }

            if i == 8 {
                studio.panel[1].tab = 1;
            }
            for _ in 0..3 {
                ctx.frame(&mut target, &mut studio);
            }
            if std::env::var_os("TAPFOLD_RENDER_TESTS").is_some() && i != 1 {
                let bytes: Vec<_> = target
                    .snapshot()
                    .pixels
                    .iter()
                    .flat_map(|p| p.to_le_bytes())
                    .collect();
                std::fs::write(format!("target/page{i}.raw"), bytes)?;
            }
        }
        assert_eq!(Studio::load(dir.path().into())?.onboarding, None);
        Ok(())
    }

    #[test]
    fn getting_started_and_default_settings_render() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut studio = Studio::load(dir.path().into())?;
        studio.onboarding = None;
        studio.page = 6;
        let mut target = Offscreen::new(1180., 760., 1.)?;
        let mut ctx = Context::new(crate::desktop::light());
        for _ in 0..3 {
            ctx.frame(&mut target, &mut studio);
        }
        studio.page = 1;
        for _ in 0..3 {
            ctx.frame(&mut target, &mut studio);
        }
        Ok(())
    }

    #[test]
    fn login_only_hides_a_configured_window_and_restart_preserves_pause() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut studio = Studio::load(dir.path().into())?;
        assert!(studio.begin(None, true));
        studio.save()?;
        assert!(!studio.begin(None, true));
        assert!(studio.begin(None, false));
        studio.saved.auto_enable = [true, true, true];
        assert!(!studio.begin(Some(0), true));
        assert_eq!(studio.active(), 0);
        Ok(())
    }

    #[test]
    fn cli_writes_never_overwrite_a_draft() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut app = Studio::load(dir.path().into())?;
        app.save()?;
        app.draft.bind(0, "2", "down", None);
        let mut other = app.saved.clone();
        other.bind(0, "2", "up", None);
        other.save(dir.path(), Some(&app.saved))?;
        app.refresh_external();
        assert!(app.failed);
        assert_eq!(app.draft.profile.get(0, "2"), "down");
        assert!(app.save().is_err());
        app.draft = app.saved.clone();
        app.refresh_external();
        assert_eq!(app.draft.profile.get(0, "2"), "up");
        Ok(())
    }

    #[test]
    fn cloud_replacement_keeps_device_and_can_be_undone() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut studio = Studio::load(dir.path().into())?;
        studio.draft.device = "local-device".into();
        studio.save()?;
        let old = studio.saved.profile.clone();
        let new = Profile::preset(false);
        studio.replace(
            new.clone(),
            Some((
                "deadbeef".into(),
                Box::new(cloud::Source {
                    profile: Some(new.clone()),
                    apps: None,
                    copying: false,
                }),
            )),
        )?;
        let mut studio = Studio::load(dir.path().into())?;
        assert_eq!(studio.saved.device, "local-device");
        assert_eq!(studio.saved.profile, new);
        studio.replace(studio.saved.backup.clone().unwrap(), None)?;
        assert_eq!(studio.saved.profile, old);
        assert_eq!(studio.saved.synced, Some(new));
        Ok(())
    }

    #[test]
    fn onboarding_clicks_save_without_starting_the_hook() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut app = Studio::load(dir.path().into())?;
        assert_eq!(app.draft.device, "auto");
        let mut target = Offscreen::new(1040., 780., 1.)?;
        let mut ctx = Context::new(Theme {
            motion: 0.,
            ..Theme::light()
        });
        let mut click = |app: &mut Studio, label: &str| {
            for _ in 0..3 {
                ctx.frame(&mut target, app);
            }
            let nodes = ctx.accessibility().nodes;
            let node = nodes
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .unwrap_or_else(|| panic!("control missing: {label}"));
            let b = node.1.bounds().unwrap();
            ctx.input.pointer = Some((((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32));
            (ctx.input.pressed, ctx.input.down) = (true, true);
            ctx.frame(&mut target, app);
            (ctx.input.released, ctx.input.down) = (true, false);
            ctx.frame(&mut target, app);
        };
        click(&mut app, "精简导航");
        assert_eq!(app.draft.profile, Profile::preset(false));
        click(&mut app, "下一步");
        assert_eq!(app.onboarding, Some(1));
        assert!(State::load(dir.path())?.is_none());
        click(&mut app, "保存并进入 Tapfold");
        assert_eq!(app.onboarding, None);
        assert!(app.engine.is_none());
        assert_eq!(app.page, 6);
        assert_eq!(
            State::load(dir.path())?.unwrap().profile,
            Profile::preset(false)
        );
        click(&mut app, "进入键盘编辑");
        click(&mut app, "组合层");
        click(&mut app, "添加 Alt");
        assert!(!app.dirty());
        click(&mut app, "创建键层");
        assert_eq!(app.draft.profile.trigger(app.layer), "spc+alt");
        click(&mut app, "基础层");
        assert_eq!(app.layer, crate::profile::BASE);
        // Simulate the explicit Esc selected in the base layer, then use the real clear button.
        app.selected = app
            .layout
            .kanata
            .keys
            .iter()
            .position(|k| k == "caps")
            .unwrap();
        app.draft.bind(app.layer, "caps", "shortcut:Esc", None);
        click(&mut app, "清除");
        assert_eq!(app.draft.profile.get(app.layer, "caps"), "");
        click(&mut app, "空格 + Alt");
        assert_eq!(app.draft.profile.trigger(app.layer), "spc+alt");
        assert!(app.dirty());
        assert!(
            State::load(dir.path())?
                .unwrap()
                .profile
                .find("spc+alt")
                .is_none()
        );
        click(&mut app, "编辑层");
        click(&mut app, "删除此层");
        click(&mut app, "确认删除");
        assert!(!app.dirty());
        click(&mut app, "新增键层");
        assert!(app.capture.is_some());
        click(&mut app, "手动选择");
        assert!(app.capture.is_none());
        click(&mut app, "使用反引号指针模板");
        assert_eq!(app.draft.profile.trigger(app.layer), "grv");
        click(&mut app, "编辑层");
        click(&mut app, "删除此层");
        click(&mut app, "确认删除");
        assert_eq!(app.draft.profile.find("grv"), None);
        click(&mut app, "鼠标");
        click(&mut app, "新增键层");
        click(&mut app, "取消");
        click(&mut app, "手柄");
        click(&mut app, "新增键层");
        click(&mut app, "取消");
        assert!(!app.dirty());
        Ok(())
    }
}
