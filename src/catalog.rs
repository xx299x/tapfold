//! Same-platform favorites. Keep the wire type separate from local launch targets.
use crate::{
    applications::{Local, Mode, Target},
    profile::{OS, Profile, State},
    windows::{self, Favorite},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub desktop: String,
    pub class: String,
    pub mode: Mode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    version: u8,
    platform: String,
    pub entries: BTreeMap<String, Entry>,
}

#[cfg(any(windows, test))]
fn local_exe(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && &bytes[1..3] == b":\\"
        && path.to_ascii_lowercase().ends_with(".exe")
        && !path[3..].contains([':', '/', '"', '<', '>', '|', '*', '?'])
        && !path.chars().any(char::is_control)
        && path[3..]
            .split('\\')
            .all(|s| !s.is_empty() && !s.ends_with(['.', ' ']))
}

#[cfg(windows)]
fn portable(path: &str) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = std::path::Path::new(path).strip_prefix(home)
        && local_exe(path)
    {
        return format!("%USERPROFILE%\\{}", rest.display());
    }
    path.into()
}

impl Entry {
    fn target(&self) -> Target {
        #[cfg(windows)]
        let desktop = if let Some(rest) = self.desktop.strip_prefix("%USERPROFILE%\\") {
            dirs::home_dir()
                .map(|home| format!("{}\\{rest}", home.display()))
                .unwrap_or_default()
        } else {
            self.desktop.clone()
        };
        #[cfg(not(windows))]
        let desktop = self.desktop.clone();
        Target {
            desktop,
            class: self.class.clone(),
            mode: self.mode,
            ..Default::default()
        }
    }

    fn validate(&self) -> Result<()> {
        let t = self.target();
        ensure!(
            !self.name.trim().is_empty() && windows::valid_name(&self.name),
            "应用名称无效"
        );
        ensure!(
            t.desktop.len() <= 4096
                && !t
                    .desktop
                    .chars()
                    .chain(t.class.chars())
                    .any(char::is_control),
            "应用路径或窗口类名无效"
        );
        #[cfg(windows)]
        ensure!(
            local_exe(&t.desktop) && t.class.is_empty(),
            "收藏需要本机盘符下的 EXE 路径"
        );
        Local::App(t).validate()
    }

    pub fn available(target: &Target) -> bool {
        #[cfg(target_os = "macos")]
        {
            std::path::Path::new(&target.desktop).is_dir()
        }
        #[cfg(windows)]
        {
            local_exe(&target.desktop) && std::path::Path::new(&target.desktop).is_file()
        }
        #[cfg(target_os = "linux")]
        {
            (target.desktop.is_empty() && !target.class.is_empty())
                || crate::applications::gnome::display_name(&target.desktop).is_some()
        }
    }
}

impl Catalog {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && self.platform == OS && self.entries.len() <= 2048,
            "应用清单版本、系统或大小不匹配"
        );
        for (id, entry) in &self.entries {
            ensure!(windows::valid_id(id), "应用清单编号无效");
            entry.validate()?;
        }
        Ok(())
    }

    pub fn export(state: &State) -> Self {
        let mut entries = BTreeMap::new();
        for id in state.profile.windows.keys() {
            let mut entry = if let Some(f) = state.favorites.get(id) {
                Entry {
                    name: f.name.clone(),
                    #[cfg(windows)]
                    desktop: portable(&f.target.desktop),
                    #[cfg(not(windows))]
                    desktop: f.target.desktop.clone(),
                    class: f.target.class.clone(),
                    mode: f.target.mode,
                }
            } else if let Some(entry) = state.pending_apps.get(id) {
                entry.clone()
            } else {
                continue;
            };
            entry.name = state.favorite_name(id).to_owned();
            entries.insert(id.clone(), entry);
        }
        Self {
            version: 1,
            platform: OS.into(),
            entries,
        }
    }

    pub fn import(&self, state: &mut State, profile: &Profile) {
        for (id, entry) in &self.entries {
            if !profile.windows.contains_key(id) {
                continue;
            }
            let name = profile
                .windows
                .get(id)
                .filter(|s| !s.is_empty())
                .unwrap_or(&entry.name)
                .clone();
            if let Some(f) = state.favorites.get_mut(id)
                && (!f.target.command.is_empty() || Entry::available(&f.target))
            {
                // Preserve machine-specific overrides, including local launch commands.
                f.name = name;
                if f.target.window.is_empty() {
                    f.target.mode = entry.mode;
                }
                continue;
            }
            let target = entry.target();
            if Entry::available(&target) {
                state
                    .favorites
                    .insert(id.clone(), Favorite { target, name });
                state.pending_apps.remove(id);
            } else {
                state.favorites.remove(id);
                state.pending_apps.insert(id.clone(), entry.clone());
            }
        }
    }
}

impl State {
    pub fn matches_sync(&self) -> bool {
        self.synced.as_ref() == Some(&self.profile)
            && self
                .synced_apps
                .as_ref()
                .is_none_or(|apps| *apps == Catalog::export(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_local_executables() {
        assert!(local_exe(r"C:\Program Files\Notes\notes.EXE"));
        for path in [
            r"\\files\share\app.exe",
            r"\\?\C:\app.exe",
            r"C:app.exe",
            r"C:\..\app.exe",
            r"C:\app.exe:other.exe",
            r"C:\app.exe /args",
            r"C:\app.lnk",
            r"C:\bad.\app.exe",
        ] {
            assert!(!local_exe(path), "{path}");
        }
    }

    #[test]
    fn a_missing_program_keeps_details_without_creating_a_launch_action() -> Result<()> {
        let mut state = State::default();
        let id = "3".repeat(32);
        state.profile.windows.insert(id.clone(), String::new());
        let mut catalog = Catalog::export(&state);
        catalog.entries.insert(
            id.clone(),
            Entry {
                name: "Notes".to_owned(),
                desktop: if cfg!(windows) {
                    r"C:\nonexistent-tapfold\Notes.exe"
                } else if cfg!(target_os = "macos") {
                    "/Applications/MissingTapfoldNotes.app"
                } else {
                    "missing-tapfold-notes.desktop"
                }
                .into(),
                class: String::new(),
                mode: Mode::Focus,
            },
        );
        catalog.validate()?;
        state.replace_with_apps(state.profile.clone(), false, Some(&catalog));
        assert!(state.favorites.is_empty());
        assert_eq!(state.favorite_name(&id), "Notes");
        assert_eq!(Catalog::export(&state), catalog);
        state.replace(state.backup.clone().unwrap(), true);
        assert!(state.pending_apps.is_empty());
        Ok(())
    }
}
