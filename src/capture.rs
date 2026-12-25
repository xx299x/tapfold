//! A one-shot trigger picker. Only the foreground layer form polls for input.
//! Keep at most one chord, never typed text or a history of key presses.
use crate::profile::{MODIFIERS, combo_title, editable};
use anyhow::{Result, bail, ensure};
use std::time::{Duration, Instant};

pub(super) const LIMIT: Duration = Duration::from_secs(15);

fn normalized(k: &str) -> &str {
    match k {
        "space" | " " => "spc",
        "capslock" => "caps",
        "win" | "meta" => "super",
        "`" => "grv",
        _ => MODIFIERS
            .iter()
            .find(|(_, _, sides)| sides.contains(&k))
            .map_or(k, |m| m.0),
    }
}

pub(crate) fn resolve(keys: &[String], layout: &[String]) -> Result<String> {
    let is_modifier = |k: &str| MODIFIERS.iter().any(|m| m.0 == k);
    match keys {
        [one] => {
            let k = normalized(one);
            ensure!(
                is_modifier(k)
                    || matches!(k, "caps" | "spc")
                    || (editable(k) && layout.iter().any(|s| s == k)),
                "该键不能单独切层，请换一个键或按组合键"
            );
            Ok(k.into())
        }
        [one, two] => {
            let (mut a, mut b) = (normalized(one), normalized(two));
            if (a == "spc" && b == "caps")
                || (is_modifier(a)
                    && (!is_modifier(b) || combo_title(&format!("{b}+{a}")).is_some()))
            {
                std::mem::swap(&mut a, &mut b);
            }
            let id = format!("{a}+{b}");
            ensure!(
                combo_title(&id).is_some(),
                "请按一个触发键与 Shift、Alt、Ctrl、Super 之一，或按空格与 Caps"
            );
            Ok(id)
        }
        _ => bail!("一次只能录入一个触发键或一组双键组合"),
    }
}

#[derive(Default)]
struct Chord {
    #[cfg(any(not(target_os = "macos"), test))]
    held: Vec<String>,
    keys: Vec<String>,
}

#[cfg(any(not(target_os = "macos"), test))]
impl Chord {
    fn change(&mut self, key: &str, down: bool) -> bool {
        if down {
            if !self.held.iter().any(|k| k == key) {
                self.held.push(key.into());
                if self.keys.len() < 4 {
                    self.keys.push(key.into());
                }
            }
            false
        } else {
            self.held.retain(|k| k != key);
            self.held.is_empty() && !self.keys.is_empty()
        }
    }
}

pub(super) struct Capture {
    pub resume: bool,
    pub started: Instant,
    chord: Chord,
    #[cfg(target_os = "linux")]
    devices: Vec<evdev::Device>,
    #[cfg(windows)]
    previous: [u8; 256],
}

impl Capture {
    pub fn new(choice: &str, resume: bool) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = choice;
        Self {
            resume,
            started: Instant::now(),
            chord: Chord::default(),
            #[cfg(target_os = "linux")]
            devices: if cfg!(test) {
                Vec::new()
            } else {
                crate::backend::capture_devices(choice).unwrap_or_default()
            },
            #[cfg(windows)]
            previous: keyboard_state().unwrap_or([0; 256]),
        }
    }

    pub fn preview(&self) -> String {
        self.chord
            .keys
            .iter()
            .map(|k| crate::desktop::key_name(k))
            .collect::<Vec<_>>()
            .join("  +  ")
    }

    pub fn window_only(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            true
        }
        #[cfg(target_os = "linux")]
        {
            self.devices.is_empty()
        }
        #[cfg(windows)]
        {
            false
        }
    }

    pub fn poll(&mut self, input: &cpui::Input, layout: &[String]) -> Result<Option<String>> {
        self.poll_keys(input)?
            .map(|keys| resolve(&keys, layout))
            .transpose()
    }
    pub fn poll_keys(&mut self, input: &cpui::Input) -> Result<Option<Vec<String>>> {
        #[cfg(not(windows))]
        if self.window_only() {
            // Without evdev access CPUI reports key presses and the modifiers held at that time.
            if let Some(sc) = input.shortcuts.first() {
                let k = match sc.key {
                    cpui::KeyCode::Char(c) => c.to_ascii_lowercase().to_string(),
                    cpui::KeyCode::Named(key) => match key {
                        cpui::Key::Backspace => "bspc".into(),
                        cpui::Key::Right => "rght".into(),
                        cpui::Key::Delete => "del".into(),
                        cpui::Key::Insert => "ins".into(),
                        cpui::Key::Enter => "ret".into(),
                        cpui::Key::PageDown => "pgdn".into(),
                        cpui::Key::PageUp => "pgup".into(),
                        _ => format!("{key:?}").to_ascii_lowercase(),
                    },
                };
                let mut keys = vec![k];
                for (held, modifier) in [
                    (sc.mods.ctrl, "ctrl"),
                    (sc.mods.alt, "alt"),
                    (sc.mods.shift, "shift"),
                    (sc.mods.cmd, "super"),
                ] {
                    if held {
                        keys.push(modifier.into());
                    }
                }
                return Ok(Some(keys));
            }
            return Ok(None);
        }
        #[cfg(target_os = "linux")]
        for dev in &mut self.devices {
            let events = match dev.fetch_events() {
                Ok(events) => events,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e.into()),
            };
            for event in events {
                if event.event_type() != evdev::EventType::KEY || event.value() == 2 {
                    continue;
                }
                let name = linux_key(event.code()).unwrap_or("未知键");
                if self.chord.change(name, event.value() == 1) {
                    return Ok(Some(self.chord.keys.clone()));
                }
            }
        }
        #[cfg(windows)]
        {
            let _ = input;
            let now = keyboard_state()?;
            for &(key, _, vk) in KEY_CODES {
                let down = now[vk] & 128 != 0;
                if down != (self.previous[vk] & 128 != 0) && self.chord.change(key, down) {
                    return Ok(Some(self.chord.keys.clone()));
                }
            }
            self.previous = now;
        }
        Ok(None)
    }
}

#[cfg(windows)]
fn keyboard_state() -> Result<[u8; 256]> {
    let mut keys = [0u8; 256];
    // GetKeyboardState reads the UI thread's own input queue.
    let ok = unsafe {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardState(keys.as_mut_ptr())
    };
    ensure!(ok != 0, "无法读取当前窗口按键");
    Ok(keys)
}

// Kanata name, Linux evdev code, Windows virtual key.
const KEY_CODES: &[(&str, u16, usize)] = &[
    ("esc", 1, 27),
    ("1", 2, 49),
    ("2", 3, 50),
    ("3", 4, 51),
    ("4", 5, 52),
    ("5", 6, 53),
    ("6", 7, 54),
    ("7", 8, 55),
    ("8", 9, 56),
    ("9", 10, 57),
    ("0", 11, 48),
    ("-", 12, 189),
    ("=", 13, 187),
    ("bspc", 14, 8),
    ("tab", 15, 9),
    ("q", 16, 81),
    ("w", 17, 87),
    ("e", 18, 69),
    ("r", 19, 82),
    ("t", 20, 84),
    ("y", 21, 89),
    ("u", 22, 85),
    ("i", 23, 73),
    ("o", 24, 79),
    ("p", 25, 80),
    ("[", 26, 219),
    ("]", 27, 221),
    ("ret", 28, 13),
    ("lctl", 29, 162),
    ("a", 30, 65),
    ("s", 31, 83),
    ("d", 32, 68),
    ("f", 33, 70),
    ("g", 34, 71),
    ("h", 35, 72),
    ("j", 36, 74),
    ("k", 37, 75),
    ("l", 38, 76),
    (";", 39, 186),
    ("'", 40, 222),
    ("grv", 41, 192),
    ("lsft", 42, 160),
    ("\\", 43, 220),
    ("z", 44, 90),
    ("x", 45, 88),
    ("c", 46, 67),
    ("v", 47, 86),
    ("b", 48, 66),
    ("n", 49, 78),
    ("m", 50, 77),
    (",", 51, 188),
    (".", 52, 190),
    ("/", 53, 191),
    ("rsft", 54, 161),
    ("lalt", 56, 164),
    ("spc", 57, 32),
    ("caps", 58, 20),
    ("f1", 59, 112),
    ("f2", 60, 113),
    ("f3", 61, 114),
    ("f4", 62, 115),
    ("f5", 63, 116),
    ("f6", 64, 117),
    ("f7", 65, 118),
    ("f8", 66, 119),
    ("f9", 67, 120),
    ("f10", 68, 121),
    ("scrlck", 70, 145),
    ("f11", 87, 122),
    ("f12", 88, 123),
    ("rctl", 97, 163),
    ("prtsc", 99, 44),
    ("ralt", 100, 165),
    ("home", 102, 36),
    ("up", 103, 38),
    ("pgup", 104, 33),
    ("left", 105, 37),
    ("rght", 106, 39),
    ("end", 107, 35),
    ("down", 108, 40),
    ("pgdn", 109, 34),
    ("ins", 110, 45),
    ("del", 111, 46),
    ("pause", 119, 19),
    ("lmet", 125, 91),
    ("rmet", 126, 92),
    ("menu", 127, 93),
];

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn linux_key(code: u16) -> Option<&'static str> {
    KEY_CODES
        .iter()
        .find(|entry| entry.1 == code)
        .map(|entry| entry.0)
}

// Device outputs are keyboard chords, independent of keyboard trigger layers.
pub fn device_output(keys: &[String]) -> Result<String> {
    let mut modifiers = Vec::new();
    let mut main = None;
    for key in keys {
        let k = normalized(key);
        let name = match k {
            "ctrl" => "Ctrl",
            "super" => "Win",
            "alt" => "Alt",
            "shift" => "Shift",
            "grv" => "Grave",
            "-" | "=" | "[" | "]" | ";" | "'" | "\\" | "," | "." | "/" => k,
            "spc" => "Space",
            "ret" => "Enter",
            "bspc" => "Backspace",
            "esc" => "Esc",
            "ins" => "Insert",
            "del" => "Delete",
            "pgup" => "PageUp",
            "pgdn" => "PageDown",
            "home" => "Home",
            "end" => "End",
            "tab" => "Tab",
            "left" => "Left",
            "rght" => "Right",
            "up" => "Up",
            "down" => "Down",
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() || k.starts_with('f') => k,
            _ => bail!("暂不支持该键，请重新录入或从单键列表中选择"),
        };
        if crate::profile::modifier(k) {
            modifiers.push(name.to_owned());
        } else {
            ensure!(main.is_none(), "请按一个普通键，可同时按住修饰键");
            main = Some(if name == k {
                k.to_ascii_uppercase()
            } else {
                name.to_owned()
            });
        }
    }
    modifiers.extend(main);
    let text = modifiers.join("+");
    crate::controls::validate_chord(&text)?;
    Ok(text)
}

pub fn shortcut(keys: &[String], layout: &[String]) -> Result<(String, String)> {
    let mut parts = keys.to_vec();
    if parts.len() > 1
        && MODIFIERS
            .iter()
            .any(|m| m.0 == normalized(&parts[parts.len() - 1]))
    {
        // CPUI reports the typed key first and its held modifiers afterwards.
        if let Some(pos) = parts
            .iter()
            .rposition(|key| !MODIFIERS.iter().any(|m| m.0 == normalized(key)))
        {
            let main = parts.remove(pos);
            parts.push(main);
        }
    }
    let key = parts.pop().ok_or_else(|| anyhow::anyhow!("请按下快捷键"))?;
    ensure!(
        layout.contains(&key) && crate::profile::bindable(&key),
        "请选择其他按键"
    );
    let trigger = if parts.is_empty() {
        "base".into()
    } else {
        resolve(&parts, layout)?
    };
    ensure!(
        !crate::profile::held_key(&trigger, &key),
        "目标键已用作触发键"
    );
    Ok((trigger, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_output_is_not_a_layer_trigger() {
        for (key, output) in [
            ("ret", "Enter"),
            ("del", "Delete"),
            ("home", "Home"),
            ("ins", "Insert"),
            ("pgdn", "PageDown"),
            ("spc", "Space"),
            ("f2", "F2"),
        ] {
            assert_eq!(device_output(&[key.into()]).unwrap(), output);
        }
        assert_eq!(
            device_output(&["home".into(), "lctl".into()]).unwrap(),
            "Ctrl+Home"
        );
        assert_eq!(
            device_output(&["lctl".into(), "lmet".into()]).unwrap(),
            "Ctrl+Win"
        );
        assert!(device_output(&["a".into(), "b".into()]).is_err());
    }
    #[test]
    fn physical_chord_waits_for_release_and_ignores_repeat() {
        let mut chord = Chord::default();
        assert!(!chord.change("spc", true));
        assert!(!chord.change("spc", true));
        assert!(!chord.change("lalt", true));
        assert!(!chord.change("spc", false));
        assert!(chord.change("lalt", false));
        let keys = crate::config::Config::example().kanata.keys;
        assert_eq!(resolve(&chord.keys, &keys).unwrap(), "spc+alt");
        assert_eq!(
            resolve(&["rctl".into(), "grv".into()], &keys).unwrap(),
            "grv+ctrl"
        );
        assert_eq!(
            resolve(&["spc".into(), "caps".into()], &keys).unwrap(),
            "caps+spc"
        );
        assert!(resolve(&["esc".into()], &keys).is_err());
        assert!(resolve(&["x".into(), "y".into()], &keys).is_err());
        for k in &keys {
            assert_eq!(
                KEY_CODES.iter().filter(|entry| entry.0 == k).count(),
                1,
                "{k}"
            );
        }
        assert_eq!(keys.len(), KEY_CODES.len());
    }
}
