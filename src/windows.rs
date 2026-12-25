//! Portable shortcut references and machine-local launch targets.
use crate::{
    applications::{Local, Mode, Target},
    profile::{Profile, State},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[cfg(windows)]
mod win32;
#[cfg(target_os = "linux")]
pub use crate::applications::gnome::{icon, windows};
#[cfg(target_os = "macos")]
pub use crate::macos::{activate, fullscreen, icon, windows};
#[cfg(windows)]
pub use win32::{activate, fullscreen, icon, windows};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Window {
    pub id: String,
    pub desktop: String,
    pub title: String,
}

impl Window {
    pub fn target(&self) -> Target {
        Target {
            desktop: self.desktop.clone(),
            window: self.id.clone(),
            mode: Mode::Focus,

            ..Default::default()
        }
    }
}

pub fn label(app: &Target) -> &str {
    if app.desktop.is_empty() {
        if app.class.is_empty() {
            "待绑定"
        } else {
            &app.class
        }
    } else {
        std::path::Path::new(&app.desktop)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&app.desktop)
    }
}

pub fn shortcut(trigger: &str, key: &str) -> String {
    trigger
        .split('+')
        .filter(|t| *t != "base")
        .chain([key])
        .filter(|t| !t.is_empty())
        .map(|t| match t {
            "shift" => "Shift".into(),
            "alt" => "Alt".into(),
            "super" => "Super".into(),
            "ctrl" => "Ctrl".into(),
            _ => crate::desktop::key_name(t),
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

pub const ADD: &str = "window-add";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Favorite {
    pub target: Target,
    pub name: String,
}
pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
}
pub fn reference(action: &str) -> Option<&str> {
    action.strip_prefix("window:").filter(|id| valid_id(id))
}
pub fn action(value: &str) -> bool {
    value == ADD || reference(value).is_some()
}
pub(crate) fn valid_name(name: &str) -> bool {
    name.chars().count() <= 80 && !name.chars().any(char::is_control)
}
impl Profile {
    pub fn check_windows(&self) -> Result<()> {
        ensure!(
            self.windows.len() <= 2048
                && self
                    .windows
                    .iter()
                    .all(|(id, name)| valid_id(id) && valid_name(name)),
            "收藏名称或编号无效"
        );
        for value in (0..self.count())
            .flat_map(|i| self.map(i).values())
            .chain(self.controls.bindings.iter().map(|b| &b.output))
        {
            if let Some(id) = reference(value) {
                ensure!(self.windows.contains_key(id), "快捷键引用的收藏不存在");
            }
        }
        Ok(())
    }
    pub fn keyboard_slots(&self, action: &str) -> Vec<(usize, String)> {
        (0..self.count())
            .flat_map(|i| {
                self.map(i)
                    .iter()
                    .filter(move |(_, value)| value.as_str() == action)
                    .map(move |(k, _)| (i, k.clone()))
            })
            .collect()
    }
    pub fn shortcuts(&self, action: &str) -> Vec<String> {
        let mut items = self
            .keyboard_slots(action)
            .iter()
            .map(|(i, k)| shortcut(self.trigger(*i), k))
            .collect::<Vec<_>>();
        items.extend(
            self.controls
                .bindings
                .iter()
                .filter(|b| b.output == action)
                .map(|b| b.description()),
        );
        items
    }
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub(crate) fn copy_id(source: &str, n: u32) -> String {
    let seed = format!("tapfold-copy:{}:{source}:{n}", crate::profile::OS);
    let hash = ring::digest::digest(&ring::digest::SHA256, seed.as_bytes());
    hex(&hash.as_ref()[..16])
}
impl State {
    pub fn favorite_name<'a>(&'a self, id: &str) -> &'a str {
        if let Some(name) = self.profile.windows.get(id).filter(|n| !n.is_empty()) {
            return name;
        }
        self.favorites
            .get(id)
            .map(|f| f.name.as_str())
            .or_else(|| self.pending_apps.get(id).map(|a| a.name.as_str()))
            .unwrap_or("待关联应用")
    }
    pub fn action_name<'a>(&'a self, value: &'a str) -> &'a str {
        reference(value).map_or_else(|| crate::profile::label(value), |id| self.favorite_name(id))
    }
    pub fn choices(&self) -> Vec<(String, String)> {
        let mut items = self
            .profile
            .windows
            .keys()
            .map(|id| {
                let action = format!("window:{id}");
                let mut name = self.favorite_name(id).to_owned();
                if !self.favorites.contains_key(id)
                    && !self.pending_apps.contains_key(id)
                    && self.profile.windows[id].is_empty()
                {
                    if let Some(slot) = self.profile.shortcuts(&action).first() {
                        name = format!("待关联 · {slot}");
                    } else {
                        name = format!("待关联 · {}", &id[..6]);
                    }
                }
                (action, name)
            })
            .collect::<Vec<_>>();
        items.sort_by_cached_key(|(_, name)| name.to_lowercase());
        items
    }
    pub fn existing(&self, w: &Window) -> Option<String> {
        self.profile
            .windows
            .keys()
            .filter_map(|id| {
                self.favorites
                    .get(id)
                    .filter(|f| f.target.desktop == w.desktop)
                    .map(|f| (id, f))
            })
            .min_by_key(|(_, f)| {
                if f.target.window == w.id {
                    0
                } else if f.target.window.is_empty() {
                    1
                } else {
                    2
                }
            })
            .map(|(id, _)| id.clone())
    }
    pub fn collect(&mut self, w: &Window, separate: bool) -> Result<String> {
        if let Some(id) = self.existing(w)
            && (!separate || self.favorites[&id].target.window == w.id)
        {
            return Ok(id);
        }
        let mut bytes = [0u8; 16];
        use ring::rand::SecureRandom;
        ring::rand::SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| anyhow::anyhow!("无法生成收藏编号"))?;
        let id = hex(&bytes);
        let target = w.target();
        Local::App(target.clone()).validate()?;
        self.profile.windows.insert(id.clone(), String::new());
        self.favorites.insert(
            id.clone(),
            Favorite {
                name: default_name(&target),
                target,
            },
        );
        Ok(id)
    }
    pub fn rename_favorite(&mut self, id: &str, name: &str, share: bool) -> Result<()> {
        let name = name.trim();
        ensure!(
            !name.is_empty() && valid_name(name),
            "收藏名需为 1 至 80 个可见字符"
        );
        let portable = self.profile.windows.get_mut(id).context("收藏不存在")?;
        if let Some(f) = self.favorites.get_mut(id) {
            f.name = name.into();
        } else if let Some(entry) = self.pending_apps.get_mut(id) {
            entry.name = name.into();
        } else {
            ensure!(share, "请先关联本机窗口");
        }
        *portable = if share { name.into() } else { String::new() };
        Ok(())
    }
    pub fn delete_favorite(&mut self, id: &str) -> Result<()> {
        ensure!(self.profile.windows.remove(id).is_some(), "收藏不存在");
        let action = format!("window:{id}");
        for (i, key) in self.profile.keyboard_slots(&action) {
            self.bind(i, &key, "", None);
        }
        self.profile
            .controls
            .bindings
            .retain(|b| b.output != action);
        self.favorites.remove(id);
        self.pending_apps.remove(id);
        Ok(())
    }
    // 0.1.x stored app targets inline next to shell commands. Stable IDs make
    // repeated reads identical before the first atomic save after an upgrade.
    pub fn migrate_apps(&mut self) -> Result<()> {
        let keys = self
            .commands
            .iter()
            .filter_map(|(k, v)| matches!(v, Local::App(_)).then_some(k.clone()))
            .collect::<Vec<_>>();
        for slot in keys {
            let (trigger, key) = slot.split_once(':').context("应用键位无效")?;
            let i = self.profile.find(trigger).context("应用键层不存在")?;
            ensure!(self.profile.get(i, key) == "local", "应用键位不匹配");
            if let Some(Local::App(target)) = self.commands.remove(&slot) {
                self.bind_app(i, key, target);
            }
        }
        Ok(())
    }
    pub fn edit_app(&mut self, i: usize, key: &str, target: Target) {
        if let Some(id) = reference(self.profile.get(i, key))
            && let Some(f) = self.favorites.get_mut(id)
            && f.target.desktop == target.desktop
        {
            f.target = target;
        } else {
            self.bind_app(i, key, target);
        }
    }
    pub fn link_pending(&mut self, i: usize, key: &str, target: &Target) -> bool {
        let Some(id) = reference(self.profile.get(i, key)) else {
            return false;
        };
        if self.favorites.contains_key(id) {
            return false;
        }
        self.favorites.insert(
            id.to_owned(),
            Favorite {
                name: self
                    .pending_apps
                    .remove(id)
                    .map_or_else(|| default_name(target), |entry| entry.name),
                target: target.clone(),
            },
        );
        true
    }
    pub fn bind_app(&mut self, i: usize, key: &str, target: Target) {
        if self.link_pending(i, key, &target) {
            return;
        }
        let existing = self
            .favorites
            .iter()
            .find(|(_, f)| f.target == target)
            .map(|(id, _)| id.clone());
        let id = existing.unwrap_or_else(|| {
            let mut n = 0;
            loop {
                let seed = format!("{}:{key}:{}:{n}", self.profile.trigger(i), target.desktop);
                let hash = ring::digest::digest(&ring::digest::SHA256, seed.as_bytes());
                let id = hex(&hash.as_ref()[..16]);
                if !self.favorites.contains_key(&id) && !self.profile.windows.contains_key(&id) {
                    break id;
                }
                n += 1;
            }
        });
        self.favorites
            .entry(id.clone())
            .or_insert_with(|| Favorite {
                name: default_name(&target),
                target,
            });
        self.profile.windows.entry(id.clone()).or_default();
        self.bind(i, key, &format!("window:{id}"), None);
    }
}
impl Target {
    pub fn icon_key(&self) -> String {
        #[cfg(target_os = "linux")]
        if self.desktop.is_empty() && !self.class.is_empty() {
            return format!("class:{}", self.class);
        }
        self.desktop.clone()
    }
}
pub fn default_name(t: &Target) -> String {
    #[cfg(target_os = "linux")]
    let name = crate::applications::gnome::display_name(&t.desktop);
    #[cfg(not(target_os = "linux"))]
    let name: Option<String> = None;
    name.as_deref()
        .unwrap_or_else(|| label(t))
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect()
}

pub fn plan(state: &State, trigger: &str, key: &str, value: &str, replace: bool) -> Result<State> {
    ensure!(action(value), "无效窗口动作");
    let mut next = state.clone();
    let p = &mut next.profile;
    if let Some((parent, _)) = trigger.split_once('+')
        && !crate::profile::modifier(parent)
        && p.find(parent).is_none()
    {
        p.add(parent, &format!("{} 层", crate::desktop::key_name(parent)))?;
    }
    let i = match p.find(trigger) {
        Some(i) => i,
        None => p.add(trigger, &format!("{} 层", shortcut(trigger, "")))?,
    };
    let old = p.get(i, key);
    ensure!(
        old.is_empty() || old == value || replace,
        "{} 已用于「{}」，请确认替换",
        shortcut(trigger, key),
        state.action_name(old)
    );
    next.bind(i, key, value, None);
    next.validate()?;
    Ok(next)
}
pub fn foreground() -> Result<String> {
    let w = windows(true)?
        .into_iter()
        .next()
        .context("当前窗口没有可用的启动应用")?;
    Ok(w.id)
}
pub fn prompt() -> Result<()> {
    let current = foreground();
    let id = current.as_deref().unwrap_or("");
    let reply =
        cpui_desktop::SingleInstance::acquire_with(crate::studio::tray::ID, ["collect", id])?;
    ensure!(
        matches!(reply, cpui_desktop::Acquired::Forwarded),
        "请先启动 Tapfold"
    );
    current.map(|_| ())
}
pub fn execute(state: &State, value: &str) -> Result<()> {
    if value == ADD {
        return prompt();
    }
    let id = reference(value).context("未知收藏动作")?;
    ensure!(state.profile.windows.contains_key(id), "收藏不存在");
    let f = state.favorites.get(id).context("请先关联本机应用")?;
    crate::backend::run_target(&Local::App(f.target.clone()))
}

#[cfg(test)]
#[test]
fn upgrade_keeps_legacy_bindings_and_respects_an_empty_collector() -> Result<()> {
    let mut state = State::default();
    state.profile.set(0, "f1", "");
    let target = Target {
        #[cfg(not(target_os = "macos"))]
        class: "LegacyClass".into(),
        #[cfg(target_os = "macos")]
        desktop: "/Applications/LegacyClass.app".into(),
        command: "example --local".into(),
        ..Default::default()
    };
    for key in ["1", "2"] {
        state.profile.set(0, key, "local");
        state
            .commands
            .insert(format!("spc:{key}"), Local::App(target.clone()));
    }
    state.bind(0, "3", "", Some("echo unchanged"));
    let legacy = state.profile.clone();
    let dir = tempfile::tempdir()?;
    std::fs::write(
        dir.path().join(format!("{}.json", crate::profile::OS)),
        serde_json::to_vec(&state)?,
    )?;
    let mut next = State::load(dir.path())?.unwrap();
    assert_eq!(next.profile.get(0, "f1"), "");
    assert_eq!(next.profile.get(0, "1"), next.profile.get(0, "2"));
    assert_eq!(next.profile.windows.len(), 1);
    assert_eq!(next.commands["spc:3"], state.commands["spc:3"]);
    let id = reference(next.profile.get(0, "1")).unwrap().to_owned();
    assert_eq!(next.favorites[&id].target, target);
    next.replace(legacy, false);
    assert_eq!(reference(next.profile.get(0, "1")), Some(id.as_str()));
    next.save(dir.path(), Some(&next))?;
    assert!(!serde_json::to_string(&next.profile)?.contains("LegacyClass"));
    Ok(())
}
