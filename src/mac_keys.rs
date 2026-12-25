//! macOS virtual key codes and the tap/hold decision. No OS calls here.
use crate::profile::{BASE, MODIFIERS, Profile, global};
use std::time::Instant;

pub fn app_path(s: &str) -> bool {
    (s.starts_with("/Applications/")
        || s.starts_with("/System/Applications/")
        || s.starts_with("/System/Library/CoreServices/"))
        && s.ends_with(".app")
        && !s.chars().any(char::is_control)
        && s[1..]
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".."))
}

// Positions, independent of the current input language.
pub const KEYS: &[(&str, u16)] = &[
    ("a", 0),
    ("s", 1),
    ("d", 2),
    ("f", 3),
    ("h", 4),
    ("g", 5),
    ("z", 6),
    ("x", 7),
    ("c", 8),
    ("v", 9),
    ("b", 11),
    ("q", 12),
    ("w", 13),
    ("e", 14),
    ("r", 15),
    ("y", 16),
    ("t", 17),
    ("1", 18),
    ("2", 19),
    ("3", 20),
    ("4", 21),
    ("6", 22),
    ("5", 23),
    ("=", 24),
    ("9", 25),
    ("7", 26),
    ("-", 27),
    ("8", 28),
    ("0", 29),
    ("]", 30),
    ("o", 31),
    ("u", 32),
    ("[", 33),
    ("i", 34),
    ("p", 35),
    ("ret", 36),
    ("l", 37),
    ("j", 38),
    ("'", 39),
    ("k", 40),
    (";", 41),
    ("\\", 42),
    (",", 43),
    ("/", 44),
    ("n", 45),
    ("m", 46),
    (".", 47),
    ("tab", 48),
    ("spc", 49),
    ("grv", 50),
    ("bspc", 51),
    ("esc", 53),
    ("rmet", 54),
    ("lmet", 55),
    ("lsft", 56),
    ("caps", 57),
    ("lalt", 58),
    ("lctl", 59),
    ("rsft", 60),
    ("ralt", 61),
    ("rctl", 62),
    ("f5", 96),
    ("f6", 97),
    ("f7", 98),
    ("f3", 99),
    ("f8", 100),
    ("f9", 101),
    ("f11", 103),
    ("f10", 109),
    ("f12", 111),
    ("ins", 114),
    ("home", 115),
    ("pgup", 116),
    ("del", 117),
    ("f4", 118),
    ("end", 119),
    ("f2", 120),
    ("pgdn", 121),
    ("f1", 122),
    ("left", 123),
    ("rght", 124),
    ("down", 125),
    ("up", 126),
];
pub fn code(key: &str) -> Option<u16> {
    KEYS.iter().find(|x| x.0 == key).map(|x| x.1)
}
pub fn modifier(key: &str) -> u32 {
    match key {
        "lsft" | "rsft" => 1 << 17,
        "lctl" | "rctl" => 1 << 18,
        "lalt" | "ralt" => 1 << 19,
        "lmet" | "rmet" => 1 << 20,
        _ => 0,
    }
}
// Built-in actions describe intent. User-recorded chords retain literal Ctrl.
pub fn chord(value: &str) -> Option<(u16, u32)> {
    let spec = match value {
        "C-left" => "A-left",
        "C-rght" => "A-rght",
        "home" => "M-left",
        "end" => "M-rght",
        "S-home" => "M-S-left",
        "S-end" => "M-S-rght",
        "C-c" | "C-ins" => "M-c",
        "C-x" => "M-x",
        "C-a" => "M-a",
        "C-v" | "paste-ins" => "M-v",
        "C-z" => "M-z",
        "C-f" => "M-f",
        "C-s" => "M-s",
        "C-w" | "A-f4" | "close-window" => "M-w",
        "switch-windows" | "A-tab" => "M-tab",
        "toggle-max" | "M-up" => "C-M-f",
        "M-down" => "M-m",
        "notify-open" => "Fn-n",
        "M-left" | "M-rght" => {
            if value == "M-left" {
                "Fn-C-left"
            } else {
                "Fn-C-rght"
            }
        }
        "M-pgup" | "C-M-left" => "C-left",
        "M-pgdn" | "C-M-rght" => "C-rght",
        "M-d" => "f11",
        "M-l" => "M-C-q",
        "M-e" => "M-A-spc",
        "plain-pgup" => "pgup",
        "plain-pgdn" => "pgdn",
        "plain-ctrl-tab" | "plain-ctrl-pgdn" => "C-tab",
        "plain-ctrl-pgup" => "C-S-tab",
        "screen-left" => "M-S-left",
        "screen-right" | "screen-next" => "M-S-rght",
        "switch-tabs" => "M-S-a",
        "unicode-slash" => "\\",
        "unicode-dot" => ".",
        "unicode-comma" => ",",
        _ => value,
    };
    let mut flags = 0;
    let mut key = None;
    if spec.starts_with("shortcut:") || spec.starts_with("(multi ") {
        let words = crate::profile::output(spec).ok()?;
        for word in words
            .trim_start_matches("(multi ")
            .trim_end_matches(')')
            .split_whitespace()
        {
            flags |= modifier(word);
            key = Some(code(word)?);
        }
    } else {
        if value == "-" {
            return Some((code("-")?, 0));
        }
        let mut rest = spec;
        while let Some((prefix, tail)) = rest.split_once('-') {
            flags |= match prefix {
                "C" => 1 << 18,
                "S" => 1 << 17,
                "A" => 1 << 19,
                "M" => 1 << 20,
                "Fn" => 1 << 23,
                _ => return None,
            };
            rest = tail;
        }
        key = code(rest);
    }
    Some((key?, flags))
}

#[derive(Default)]
pub struct Layers {
    // Only the current trigger and suppressed key-up events are needed.
    held: Option<(&'static str, usize, Instant, bool)>,
    swallowed: std::collections::HashSet<&'static str>,
}
#[derive(Debug, PartialEq)]
pub enum Action {
    Pass,
    Consume,
    Stop,
    Emit(usize, String),
}
impl Layers {
    pub fn event(
        &mut self,
        p: &Profile,
        k: &'static str,
        down: bool,
        repeat: bool,
        flags: u32,
        now: Instant,
    ) -> Action {
        use Action::*;
        if !down {
            if let Some((name, _, at, used)) = self.held
                && name == k
            {
                self.held = None;
                let delay = if k == "caps" {
                    p.caps_ms.unwrap_or(p.hold_ms)
                } else {
                    p.hold_ms
                };
                if used || now.duration_since(at).as_millis() >= u128::from(delay) {
                    return Consume;
                }
                let tap = match p.get(BASE, k) {
                    // The native flags-changed event already carries the lock state.
                    "" if k == "caps" => return Pass,
                    "" => k,
                    value => value,
                };
                return Emit(BASE, tap.into());
            }
            return if self.swallowed.remove(k) {
                Consume
            } else {
                Pass
            };
        }
        if let Some((name, i, _, used)) = &mut self.held {
            if k == *name {
                return Consume;
            }
            if *name == "spc" && k == "esc" && flags & modifier("lctl") != 0 {
                return Stop;
            }
            *used = true;
            if let Some(next) = p.transition(*i, k)
                && modifier(k) == 0
            {
                *i = next;
                self.swallowed.insert(k);
                return Consume;
            }
            if modifier(k) != 0 && !p.get(*i, k).is_empty() {
                self.swallowed.insert(k);
                return Emit(*i, p.get(*i, k).into());
            }
            let layer = MODIFIERS
                .iter()
                .filter(|(_, _, sides)| flags & modifier(sides[0]) != 0)
                .find_map(|(_, _, sides)| p.transition(*i, sides[0]))
                .unwrap_or(*i);
            let binding = p.get(layer, k);
            if !binding.is_empty() {
                self.swallowed.insert(k);
                return Emit(layer, binding.into());
            }
            return if self.swallowed.contains(k) {
                Consume
            } else {
                Pass
            };
        }
        if self.swallowed.contains(k) {
            return Consume;
        }
        if let Some(i) = p.find(k)
            && i != BASE
            && !repeat
        {
            self.held = Some((k, i, now, false));
            return Consume;
        }
        let i = (BASE + 1..p.count())
            .find(|&i| {
                let t = p.trigger(i);
                global(t)
                    && MODIFIERS.iter().all(|(m, _, sides)| {
                        t.split('+').any(|s| s == *m) == (flags & modifier(sides[0]) != 0)
                    })
                    && !p.get(i, k).is_empty()
            })
            .unwrap_or(BASE);
        match p.get(i, k) {
            "" => Pass,
            v => {
                self.swallowed.insert(k);
                Emit(i, v.into())
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mac_tap_hold_chord_and_stop() {
        let p = Profile::preset(true);
        let mut l = Layers::default();
        let t = Instant::now();
        let mut key = |k, d, f| l.event(&p, k, d, false, f, t);
        assert_eq!(key("spc", true, 0), Action::Consume);
        assert_eq!(key("spc", false, 0), Action::Emit(BASE, "spc".into()));
        key("spc", true, 0);
        assert_eq!(key("f", true, 0), Action::Emit(0, "rght".into()));
        assert_eq!(key("spc", false, 0), Action::Consume);
        assert_eq!(key("f", false, 0), Action::Consume);
        key("spc", true, 0);
        assert_eq!(
            key("s", true, modifier("lsft")),
            Action::Emit(p.find("spc+shift").unwrap(), "S-left".into())
        );
        assert_eq!(key("esc", true, modifier("lctl")), Action::Stop);
    }
    #[test]
    fn mac_caps_taps_follow_the_system_unless_bound() {
        use Action::*;
        use std::time::Duration;
        for full in [false, true] {
            let mut p = Profile::preset(full);
            let mut l = Layers::default();
            let t = Instant::now();
            for action in ["", "esc", "shortcut:Esc", ""] {
                p.set(BASE, "caps", action);
                assert_eq!(l.event(&p, "caps", true, false, 0, t), Consume);
                let result = l.event(&p, "caps", false, false, 0, t + Duration::from_millis(50));
                assert_eq!(
                    result,
                    if action.is_empty() {
                        Pass
                    } else {
                        Emit(BASE, action.into())
                    }
                );
            }
            l.event(&p, "caps", true, false, 0, t);
            assert_eq!(
                l.event(&p, "caps", false, false, 0, t + Duration::from_millis(200)),
                Consume
            );
            if full {
                l.event(&p, "caps", true, false, 0, t);
                assert_eq!(
                    l.event(&p, "f", true, false, 0, t),
                    Emit(1, "M-rght".into())
                );
                assert_eq!(l.event(&p, "caps", false, false, 0, t), Consume);
            }
        }
    }

    #[test]
    fn mac_default_keyboard_outputs_are_known() {
        let p = Profile::preset(true);
        for layer in 0..p.count() {
            for value in p.map(layer).values() {
                if matches!(
                    value.as_str(),
                    "window-add" | "mute" | "volu" | "vold" | "pp"
                ) || value.starts_with("mouse-")
                    || value.starts_with("click-")
                    || value.starts_with("scroll-")
                {
                    continue;
                }
                assert!(chord(value).is_some(), "missing macOS action {value}");
            }
        }
    }
    #[test]
    fn mac_chords_and_apps() {
        assert_eq!(chord("C-c"), Some((8, 1 << 20)));
        assert_eq!(chord("shortcut:Ctrl+C"), Some((8, 1 << 18)));
        assert_eq!(
            chord("shortcut:Super+Shift+P"),
            Some((35, (1 << 20) | (1 << 17)))
        );
        assert_eq!(chord("shortcut:Super+-"), Some((27, 1 << 20)));
        assert!(app_path("/System/Applications/Notes.app"));
        assert!(!app_path("/Applications/../tmp/Other.app"));
        assert!(!app_path("/bin/sh"));
    }
}
