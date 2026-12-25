//! Pause only mappings that were running when the foreground game took focus.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    pub devices: [bool; 3],
    pub games: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let mut games = vec![
            "League of Legends.exe",
            "LeagueClient.exe",
            "LeagueClientUx.exe",
            "LeagueClientUxRender.exe",
            "VALORANT-Win64-Shipping.exe",
            "r5apex.exe",
            "FortniteClient-Win64-Shipping.exe",
            "Overwatch.exe",
            "Overwatch 2.exe",
            "cs2.exe",
            "dota2.exe",
            "GenshinImpact.exe",
            "StarRail.exe",
            "Wuthering Waves.exe",
        ];
        if cfg!(target_os = "macos") {
            games = vec!["Minecraft", "Dota 2", "League of Legends"];
        }
        if cfg!(target_os = "linux") {
            games.extend(["cs2", "dota2", "steam_app_730", "steam_app_570"]);
        }
        Self {
            enabled: true,
            devices: [true; 3],
            games: games.into_iter().map(String::from).collect(),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.enabled || self.devices.contains(&true),
            "请至少选择一种需要暂停的设备"
        );
        ensure!(self.games.len() <= 256, "最多支持 256 个游戏");
        for name in &self.games {
            ensure!(
                !name.is_empty()
                    && name.trim() == name
                    && name.len() <= 255
                    && !name.contains(['/', '\\', '*', '?'])
                    && !name.chars().any(char::is_control),
                "请填写游戏程序名或窗口类名，不要包含路径或通配符"
            );
        }
        Ok(())
    }
    pub fn add(&mut self, name: &str) -> Result<()> {
        let name = name.trim();
        ensure!(
            !self.games.iter().any(|g| g.eq_ignore_ascii_case(name)),
            "该游戏已在列表中"
        );
        self.games.push(name.into());
        if let Err(e) = self.validate() {
            self.games.pop();
            return Err(e);
        }
        Ok(())
    }
    fn mask(&self) -> u8 {
        let [k, m, p] = self.devices;
        u8::from(k) | (u8::from(m) << 1) | (u8::from(p) << 2)
    }
    fn matches(&self, names: &[String]) -> bool {
        names
            .iter()
            .any(|n| self.games.iter().any(|game| game.eq_ignore_ascii_case(n)))
    }
}

#[derive(Default)]
struct Filter {
    stable: bool,
    since: Option<Instant>,
}

impl Filter {
    fn sample(&mut self, active: Option<bool>, now: Instant) -> Option<bool> {
        let Some(value) = active.filter(|v| *v != self.stable) else {
            self.since = None;
            return None;
        };
        let delay = if value { 450 } else { 850 };
        if now.duration_since(*self.since.get_or_insert(now)) < Duration::from_millis(delay) {
            return None;
        }
        self.stable = value;
        self.since = None;
        Some(value)
    }
}

// One worker per active session, never query the compositor on CPUI's event thread.
struct Watch {
    settings: Settings,
    _stop: mpsc::Sender<()>,
    events: mpsc::Receiver<bool>,
}

impl Watch {
    fn new(settings: Settings, wake: cpui::Waker, paused: bool) -> Self {
        let (stop, cancel) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let watch = Self {
            settings: settings.clone(),
            _stop: stop,
            events,
        };
        std::thread::spawn(move || {
            let mut filter = Filter {
                stable: paused,
                since: None,
            };
            #[cfg(target_os = "linux")]
            let mut detector = crate::applications::gnome::Fullscreen::default();
            loop {
                #[cfg(any(windows, target_os = "macos"))]
                let names = crate::windows::fullscreen();
                #[cfg(target_os = "linux")]
                let names = detector.names();
                let sample = names.map(|list| settings.matches(&list));
                if let Some(full) = filter.sample(sample, Instant::now()) {
                    if tx.send(full).is_err() {
                        break;
                    }
                    wake.wake();
                }
                if !matches!(
                    cancel.recv_timeout(Duration::from_millis(160)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            }
        });
        watch
    }
}

#[derive(Default)]
pub struct Pause {
    watch: Option<Watch>,
    pub held: u8,
}

impl Pause {
    pub fn poll(&mut self, settings: &Settings, active: u8, wake: cpui::Waker) -> (u8, u8) {
        let mask = if settings.enabled { settings.mask() } else { 0 };
        let release = self.held & !mask;
        self.held &= mask;
        if (active | self.held) & mask == 0 {
            self.watch = None;
            return (0, release);
        }
        if self.watch.as_ref().is_none_or(|w| w.settings != *settings) {
            self.watch = Some(Watch::new(settings.clone(), wake, self.held != 0));
        }
        // Coalesce transitions if the UI was busy, e.g. during an authorization prompt.
        let event = self.watch.as_ref().and_then(|w| w.events.try_iter().last());
        let (stop, resume) = self.transition(event, active & mask);
        (stop, resume | release)
    }
    fn transition(&mut self, event: Option<bool>, running: u8) -> (u8, u8) {
        match event {
            Some(true) => {
                self.held |= running;
                (running, 0)
            }
            Some(false) => (0, std::mem::take(&mut self.held)),
            None => (0, 0),
        }
    }
    pub fn manual(&mut self, mask: u8) {
        self.held &= !mask;
    }
}

#[cfg(any(windows, test))]
pub(crate) fn covers(window: [i32; 4], monitor: [i32; 4]) -> bool {
    window
        .into_iter()
        .zip(monitor)
        .all(|(w, m)| w.abs_diff(m) <= 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a dedicated Xvfb server"]
    fn isolated_fullscreen_game_cycle() -> Result<()> {
        use x11rb::{connection::Connection, protocol::xproto::*, wrapper::ConnectionExt as _};
        ensure!(
            std::env::var("TAPFOLD_ISOLATED_X11").as_deref() == Ok("1"),
            "use a dedicated Xvfb session"
        );
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atom =
            |name: &[u8]| -> Result<u32> { Ok(conn.intern_atom(false, name)?.reply()?.atom) };
        let active = atom(b"_NET_ACTIVE_WINDOW")?;
        let state = atom(b"_NET_WM_STATE")?;
        let full = atom(b"_NET_WM_STATE_FULLSCREEN")?;
        let game = conn.generate_id()?;
        let browser = conn.generate_id()?;
        for (win, class) in [(game, "CustomGame"), (browser, "Browser")] {
            conn.create_window(
                0,
                win,
                root,
                0,
                0,
                800,
                600,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &CreateWindowAux::default(),
            )?
            .check()?;
            conn.change_property8(
                PropMode::REPLACE,
                win,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                class.as_bytes(),
            )?
            .check()?;
            conn.map_window(win)?.check()?;
        }
        let focus = |win: u32| -> Result<()> {
            conn.change_property32(PropMode::REPLACE, root, active, AtomEnum::WINDOW, &[win])?
                .check()?;
            Ok(())
        };
        let fullscreen = |win: u32, enabled: bool| -> Result<()> {
            let values = [full];
            conn.change_property32(
                PropMode::REPLACE,
                win,
                state,
                AtomEnum::ATOM,
                if enabled { &values } else { &[] },
            )?
            .check()?;
            Ok(())
        };
        let (tx, rx) = mpsc::channel();
        let wake = cpui::Waker::new(move || {
            let _ = tx.send(());
        });
        let mut p = Pause::default();
        let mut settings = Settings::default();
        settings.add("customgame")?;
        fullscreen(browser, true)?;
        focus(browser)?;
        assert_eq!(p.poll(&settings, 7, wake.clone()), (0, 0));
        let quiet = |ms| assert!(rx.recv_timeout(Duration::from_millis(ms)).is_err());
        quiet(800);
        focus(game)?;
        quiet(800);
        fullscreen(game, true)?;
        rx.recv_timeout(Duration::from_secs(4))?;
        assert_eq!(p.poll(&settings, 7, wake.clone()), (7, 0));
        focus(browser)?;
        quiet(350);
        focus(game)?;
        quiet(900);
        fullscreen(game, false)?;
        rx.recv_timeout(Duration::from_secs(4))?;
        assert_eq!(p.poll(&settings, 0, wake.clone()), (0, 7));
        fullscreen(game, true)?;
        rx.recv_timeout(Duration::from_secs(4))?;
        assert_eq!(p.poll(&settings, 3, wake.clone()), (3, 0));
        p.manual(2);
        focus(browser)?;
        rx.recv_timeout(Duration::from_secs(4))?;
        assert_eq!(p.poll(&settings, 0, wake), (0, 1));
        Ok(())
    }
    #[test]
    fn foreground_game_and_full_monitor_are_both_required() {
        let s = Settings::default();
        let game = if cfg!(target_os = "macos") {
            "MINECRAFT"
        } else {
            "CS2.EXE"
        };
        assert!(s.matches(&[game.into()]));
        assert!(!s.matches(&[format!("not{game}")]));
        assert!(!s.matches(&["browser.exe".into()]));
        assert!(!s.matches(&[]));
        let m = [-1920, 0, 0, 1080];
        assert!(covers([-1922, -1, 0, 1080], m));
        assert!(!covers([-1920, 0, 0, 1040], m));
        assert!(!covers([0, 0, 1920, 1080], m));
    }
    #[test]
    fn brief_switches_and_missing_samples_do_not_flip_state() {
        let mut f = Filter::default();
        let start = Instant::now();
        let mut step = |ms, active| f.sample(active, start + Duration::from_millis(ms));
        assert_eq!(step(0, Some(true)), None);
        assert_eq!(step(449, Some(true)), None);
        assert_eq!(step(450, Some(true)), Some(true));
        assert_eq!(step(600, Some(false)), None);
        assert_eq!(step(1350, Some(true)), None);
        assert_eq!(step(1400, Some(false)), None);
        assert_eq!(step(2400, None), None);
        assert_eq!(step(3000, Some(false)), None);
        assert_eq!(step(3850, Some(false)), Some(false));
    }
    #[test]
    fn restore_only_previously_active_devices_respecting_manual_changes() {
        let mut p = Pause::default();
        assert_eq!(p.transition(Some(true), 5), (5, 0));
        p.manual(1);
        assert_eq!(p.transition(None, 1), (0, 0));
        assert_eq!(p.transition(Some(false), 1), (0, 4));
        assert_eq!(p.transition(Some(false), 1), (0, 0));
        assert_eq!(p.transition(Some(true), 3), (3, 0));
        p.manual(7);
        assert_eq!(p.transition(Some(false), 0), (0, 0));
    }
}
