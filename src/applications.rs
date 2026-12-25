use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Local {
    Script(String),
    App(Target),
}
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Target {
    pub desktop: String,
    pub class: String,
    pub title: String,
    pub mode: Mode,
    pub command: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub window: String,
}
#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Focus,
    #[default]
    Toggle,
    Cycle,
}

impl Target {
    // Exact window IDs are session-local. Selecting an app-wide behavior
    // releases the pin so it cannot silently override the user's choice.
    pub fn behavior(&self) -> Option<Mode> {
        self.window.is_empty().then_some(self.mode)
    }
    pub fn set_behavior(&mut self, mode: Mode) {
        self.window.clear();
        self.mode = mode;
    }
}
impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Focus => "focus",
            Self::Toggle => "toggle",
            Self::Cycle => "cycle",
        }
    }
}

// Front to back, as returned by the desktop. Rotating the least recently
// used match to the front reaches every window even after a manual switch.
#[cfg(any(not(target_os = "macos"), test))]
#[derive(Debug, PartialEq, Eq)]
pub enum Recall<T> {
    Raise(T),
    Minimize(T),
    Keep,
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn choose<T: Copy + Eq>(
    order: &[T],
    current: Option<T>,
    pinned: Option<T>,
    mode: Mode,
) -> Option<Recall<T>> {
    let first = *order.first()?;
    if let Some(id) = pinned.filter(|id| order.contains(id)) {
        return Some(if current == Some(id) {
            Recall::Keep
        } else {
            Recall::Raise(id)
        });
    }
    let Some(active) = current.filter(|id| order.contains(id)) else {
        return Some(Recall::Raise(first));
    };
    Some(match mode {
        Mode::Focus => Recall::Keep,
        Mode::Toggle => Recall::Minimize(active),
        Mode::Cycle => order
            .iter()
            .rev()
            .find(|&&id| id != active)
            .map_or(Recall::Keep, |&id| Recall::Raise(id)),
    })
}

impl Local {
    pub fn validate(&self) -> Result<()> {
        let command = match self {
            Self::Script(s) => {
                ensure!(!s.trim().is_empty(), "请填写命令");
                s
            }
            Self::App(t) => {
                ensure!(
                    !t.class.trim().is_empty() || !t.desktop.is_empty(),
                    "请选应用或填写窗口类名"
                );
                ensure!(
                    t.window.is_empty()
                        || (!t.desktop.is_empty()
                            && t.mode == Mode::Focus
                            && t.command.is_empty()
                            && t.class.is_empty()
                            && t.title.is_empty()
                            && t.window.len() <= 128
                            && t.window
                                .bytes()
                                .all(|c| c.is_ascii_hexdigit() || matches!(c, b'-' | b':'))),
                    "窗口标识无效"
                );
                #[cfg(target_os = "macos")]
                ensure!(
                    t.class.is_empty() && crate::mac_keys::app_path(&t.desktop),
                    "请选择 Applications 目录下的 .app 应用"
                );
                #[cfg(windows)]
                ensure!(
                    t.desktop.is_empty()
                        || (std::path::Path::new(&t.desktop).is_absolute()
                            && t.desktop.to_ascii_lowercase().ends_with(".exe")
                            && !t.desktop.contains('\0')),
                    "无效的程序路径"
                );
                #[cfg(target_os = "linux")]
                ensure!(
                    t.desktop.is_empty()
                        || (t.desktop.ends_with(".desktop")
                            && !t.desktop.contains(['/', '\\', '\0'])
                            && !t.desktop.starts_with('-')),
                    "无效的桌面应用 ID"
                );
                ensure!(
                    t.class.len() <= 256
                        && t.title.len() <= 512
                        && !t.class.contains('\0')
                        && !t.title.contains('\0'),
                    "窗口匹配条件无效"
                );
                &t.command
            }
        };
        ensure!(
            !command.contains('\0') && command.len() <= 8192,
            "命令无效或过长"
        );
        Ok(())
    }
}
#[cfg(target_os = "linux")]
mod icons;
#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub mod gnome {
    use super::*;
    use anyhow::{Context, bail};
    use dbus::blocking::Connection;
    use std::{
        collections::BTreeMap,
        fs,
        path::{Path, PathBuf},
        process::Command,
        time::Duration,
    };

    const ID: &str = "tapfold@local";
    const IFACE: &str = "io.tapfold.Windows";
    fn call(method: &str, args: impl dbus::arg::AppendAll) -> Result<String> {
        let conn = Connection::new_session()?;
        let proxy = conn.with_proxy(
            "org.gnome.Shell",
            "/io/tapfold/Windows",
            Duration::from_millis(1200),
        );
        let (result,): (String,) = proxy.method_call(IFACE, method, args)?;
        Ok(result)
    }
    #[derive(Clone, Copy, Serialize, Default)]
    pub struct Status {
        pub installed: bool,
        pub connected: bool,
        pub picker: bool,
        pub fullscreen: bool,
        pub rotation: bool,
    }
    pub fn status() -> Status {
        let version = match call("Ping", ()).as_deref() {
            Ok("tapfold-2") => 2,
            Ok("tapfold-3") => 3,
            Ok("tapfold-4") => 4,
            Ok("tapfold-5") => 5,
            _ => 0,
        };
        Status {
            installed: installed(),
            connected: version >= 2,
            picker: version >= 3,
            fullscreen: version >= 4,
            rotation: version >= 5,
        }
    }
    pub fn windows(focused: bool) -> Result<Vec<crate::windows::Window>> {
        let answer = call("Windows", (focused,))
            .context("请安装或更新 GNOME 窗口组件，注销并重新登录后刷新")?;
        ensure!(answer != "locked", "桌面已锁定");
        Ok(serde_json::from_str(&answer)?)
    }
    #[derive(Default)]
    pub struct Fullscreen {
        bus: Option<Connection>,
        x11: Option<super::x11::Fullscreen>,
        retry: Option<std::time::Instant>,
    }

    impl Fullscreen {
        pub fn names(&mut self) -> Option<Vec<String>> {
            if std::env::var_os("WAYLAND_DISPLAY").is_none()
                && std::env::var("XDG_SESSION_TYPE").as_deref() != Ok("wayland")
                && std::env::var_os("DISPLAY").is_some()
            {
                if self.x11.is_none() {
                    self.x11 = super::x11::Fullscreen::connect().ok();
                }
                let result = self.x11.as_ref()?.names();
                if result.is_err() {
                    self.x11 = None;
                }
                return result.ok();
            }
            if self.retry.is_some_and(|t| t > std::time::Instant::now()) {
                return None;
            }
            if self.bus.is_none() {
                self.bus = Connection::new_session().ok();
            }
            let result = self.bus.as_ref().and_then(|bus| {
                let proxy = bus.with_proxy(
                    "org.gnome.Shell",
                    "/io/tapfold/Windows",
                    Duration::from_millis(450),
                );
                proxy
                    .method_call::<(String,), _, _, _>(IFACE, "Fullscreen", ())
                    .ok()
            });
            match result {
                Some((s,)) if s == "locked" => None,
                Some((s,)) => serde_json::from_str(&s).ok(),
                None => {
                    self.bus = None;
                    self.retry = Some(std::time::Instant::now() + Duration::from_secs(5));
                    None
                }
            }
        }
    }

    pub fn action(name: &str) -> Result<()> {
        let result = call("Action", (name,)).context("Tapfold GNOME 组件尚未连接")?;
        ensure!(result == "ok", "窗口操作未执行，{result}");
        Ok(())
    }
    #[derive(Debug, PartialEq, Eq)]
    pub enum Decision {
        Handled,
        Launch,
    }

    fn decision(response: &str) -> Result<Decision> {
        match response {
            "launch" => Ok(Decision::Launch),
            "focused" | "minimized" | "pending" => Ok(Decision::Handled),
            "unmatched" => bail!("应用已运行，但窗口未匹配。请检查窗口类名和标题条件。"),
            "locked" => bail!("桌面已锁定"),
            _ => bail!("窗口状态不明确，已阻止重复启动"),
        }
    }

    pub fn request(t: &Target) -> Result<Decision> {
        if !t.window.is_empty() {
            return decision(
                &call("Focus", (&t.desktop, &t.window))
                    .context("窗口组件未连接或版本过旧，已阻止新建窗口")?,
            );
        }
        let mode = t.mode.name();
        // Only a positive grant from the compositor can start an app.
        // UnknownMethod (including an old bridge), timeouts and D-Bus failures
        // say nothing about whether the app is already running.
        match call("Request", (&t.desktop, &t.class, &t.title, mode)) {
            Ok(s) => decision(&s),
            Err(e)
                if e.downcast_ref::<dbus::Error>().is_some_and(|e| {
                    matches!(
                        e.name(),
                        Some(
                            "org.freedesktop.DBus.Error.UnknownMethod"
                                | "org.freedesktop.DBus.Error.UnknownObject"
                                | "org.freedesktop.DBus.Error.ServiceUnknown"
                        )
                    )
                }) =>
            {
                super::x11::activate(t).context(
                    "GNOME 窗口组件未连接，已阻止新建窗口。请注销并重新登录后再打开 Tapfold",
                )?;
                Ok(Decision::Handled)
            }
            Err(e) => Err(e.context("无法确认窗口状态，已阻止新建窗口")),
        }
    }

    #[test]
    fn only_a_launch_grant_can_start_a_process() {
        assert_eq!(decision("launch").unwrap(), Decision::Launch);
        for s in ["pending", "focused", "minimized"] {
            assert_eq!(decision(s).unwrap(), Decision::Handled);
        }
        for s in ["missing", "locked", "unmatched", "", "failed"] {
            assert!(decision(s).is_err());
        }
    }

    fn data() -> Result<PathBuf> {
        dirs::data_local_dir().context("无法定位用户应用目录")
    }
    fn extension() -> Result<PathBuf> {
        Ok(data()?.join("gnome-shell/extensions").join(ID))
    }
    pub fn installed() -> bool {
        extension().is_ok_and(|p| p.join("extension.js").is_file())
    }
    pub fn install() -> Result<()> {
        let dest = extension()?;
        fs::create_dir_all(&dest)?;
        for (name, content) in [
            (
                "extension.js",
                include_str!("../packaging/gnome/extension.js"),
            ),
            (
                "metadata.json",
                include_str!("../packaging/gnome/metadata.json"),
            ),
        ] {
            let path = dest.join(name);
            if fs::read_to_string(&path).is_ok_and(|s| s == content) {
                continue;
            }
            let file = tempfile::NamedTempFile::new_in(&dest)?;
            fs::write(file.path(), content)?;
            file.persist(path)?;
        }
        // GNOME discovers new local extensions at login. Update the preference
        // without touching the other entries, even if this session predates it.
        let js = r#"const Gio=imports.gi.Gio;
        const settings=new Gio.Settings({schema_id:'org.gnome.shell'});
        const id='tapfold@local';
        const enabled=settings.get_strv('enabled-extensions');
        const disabled=settings.get_strv('disabled-extensions');
        if(disabled.includes(id)) settings.set_strv('disabled-extensions',disabled.filter(x=>x!==id));
        if(!enabled.includes(id)) settings.set_strv('enabled-extensions',[...enabled,id]);
        Gio.Settings.sync();
        if(!settings.get_strv('enabled-extensions').includes(id)) throw Error('cannot enable extension');"#;
        ensure!(
            Command::new("/usr/bin/gjs")
                .args(["-c", js])
                .status()?
                .success(),
            "请在 GNOME 扩展管理器中启用 Tapfold"
        );
        Ok(())
    }
    fn roots() -> Vec<PathBuf> {
        let mut roots: Vec<_> = dirs::data_local_dir().into_iter().collect();
        let dirs = std::env::var_os("XDG_DATA_DIRS")
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        roots.extend(std::env::split_paths(&dirs).filter(|d| d.is_absolute()));
        roots.into_iter().map(|p| p.join("applications")).collect()
    }
    pub fn launch(id: &str) -> Result<()> {
        let path = roots()
            .iter()
            .map(|r| r.join(id))
            .find(|p| p.is_file())
            .context("找不到应用启动文件")?;
        let mut gio = Command::new("/usr/bin/gio");
        gio.arg("launch").arg(path);
        crate::launch::start(gio, id)
    }
    fn app_for_class(class: &str) -> Option<String> {
        static CLASSES: std::sync::OnceLock<BTreeMap<String, String>> = std::sync::OnceLock::new();
        let classes = CLASSES.get_or_init(|| {
            let mut lookup = BTreeMap::new();
            for root in roots() {
                for f in fs::read_dir(root).into_iter().flatten().flatten() {
                    let id = f.file_name().to_string_lossy().to_string();
                    if let Some(stem) = id.strip_suffix(".desktop") {
                        lookup.entry(stem.to_lowercase()).or_insert(id.clone());
                        if let Ok(text) = fs::read_to_string(f.path())
                            && let Some(key) =
                                text.lines().find_map(|l| l.strip_prefix("StartupWMClass="))
                        {
                            lookup.entry(key.trim().to_lowercase()).or_insert(id);
                        }
                    }
                }
            }
            lookup
        });
        classes.get(&class.to_lowercase()).cloned()
    }
    pub fn display_name(id: &str) -> Option<String> {
        if id.is_empty() || id.contains(['/', '\\']) {
            return None;
        }
        roots().into_iter().find_map(|dir| app_name(&dir.join(id)))
    }
    pub fn icon(id: &str) -> Option<cpui::Bitmap> {
        let resolved;
        let id = if let Some(class) = id.strip_prefix("class:") {
            resolved = app_for_class(class)?;
            &resolved
        } else {
            id
        };
        if id.is_empty() || id.contains(['/', '\\']) {
            return None;
        }
        let paths = roots();
        let text = paths
            .iter()
            .find_map(|dir| fs::read_to_string(dir.join(id)).ok())?;
        let name = text.lines().find_map(|s| s.strip_prefix("Icon="))?.trim();
        let load = super::icons::load;
        if Path::new(name).is_absolute() {
            return load(Path::new(name));
        }
        if name.contains('/') {
            return None;
        }
        let stem = name
            .trim_end_matches(".png")
            .trim_end_matches(".svg")
            .trim_end_matches(".xpm");
        let file = format!("{stem}.png");
        for root in paths {
            let root = root.parent()?;
            for size in [48, 64, 32, 128, 256, 96, 24, 512] {
                for theme in ["hicolor", "Yaru", "Adwaita"] {
                    if let Some(icon) =
                        load(&root.join(format!("icons/{theme}/{size}x{size}/apps/{file}")))
                    {
                        return Some(icon);
                    }
                }
            }
            for theme in ["hicolor", "Yaru", "Adwaita"] {
                if let Some(icon) =
                    load(&root.join(format!("icons/{theme}/scalable/apps/{stem}.svg")))
                {
                    return Some(icon);
                }
            }
            if let Some(icon) = load(&root.join("pixmaps").join(format!("{stem}.xpm"))) {
                return Some(icon);
            }
            if let Some(icon) = load(&root.join("pixmaps").join(&file)) {
                return Some(icon);
            }
        }
        None
    }
    fn app_name(path: &Path) -> Option<String> {
        let text = fs::read_to_string(path).ok()?;
        let mut name = None;
        let mut zh = None;
        for line in text
            .lines()
            .skip_while(|s| s.trim() != "[Desktop Entry]")
            .skip(1)
        {
            if line.starts_with('[') {
                break;
            }
            if matches!(line, "Hidden=true" | "NoDisplay=true") {
                return None;
            }
            if let Some(v) = line.strip_prefix("Name=") {
                name = Some(v.into());
            }
            if let Some(v) = line.strip_prefix("Name[zh_CN]=") {
                zh = Some(v.into());
            }
        }
        zh.or(name)
    }
    pub fn apps() -> Vec<(String, String)> {
        let mut found = BTreeMap::new();
        for root in roots() {
            for f in fs::read_dir(root).into_iter().flatten().flatten() {
                let id = f.file_name().to_string_lossy().to_string();
                if id.ends_with(".desktop")
                    && let Some(title) = app_name(&f.path())
                {
                    found.entry(id).or_insert(title);
                }
            }
        }
        let mut choices: Vec<_> = found.into_iter().collect();
        choices.sort_by_cached_key(|(_, name)| name.to_lowercase());
        choices.insert(0, (String::new(), "自定义匹配".into()));
        choices
    }
}

#[cfg(test)]
mod recall_tests {
    use super::{Mode, Recall::*, choose};
    #[test]
    fn cycle_follows_recency_not_creation_order() {
        let mut order = vec![23, 71, 12];
        let mut current = Some(80);
        for expected in [23, 12, 71, 23] {
            assert_eq!(
                choose(&order, current, None, Mode::Cycle),
                Some(Raise(expected))
            );
            order.retain(|v| *v != expected);
            order.insert(0, expected);
            current = Some(expected);
        }
        assert_eq!(choose(&[23], current, None, Mode::Cycle), Some(Keep));
        assert_eq!(choose(&[], current, None, Mode::Cycle), None);
    }
    #[test]
    fn pinned_and_toggle_are_explicit() {
        let order = &[9, 3, 1];
        assert_eq!(choose(order, Some(3), Some(1), Mode::Focus), Some(Raise(1)));
        assert_eq!(choose(order, Some(1), Some(1), Mode::Focus), Some(Keep));
        assert_eq!(choose(order, None, Some(17), Mode::Focus), Some(Raise(9)));
        assert_eq!(choose(order, Some(3), None, Mode::Focus), Some(Keep));
        assert_eq!(
            choose(order, Some(3), None, Mode::Toggle),
            Some(Minimize(3))
        );
        assert_eq!(choose(order, None, None, Mode::Toggle), Some(Raise(9)));
    }
}
