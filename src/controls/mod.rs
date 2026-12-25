//! Mouse and gamepad bindings. No raw keystrokes or audio are read here.
pub(crate) mod cli;
mod diagram;
mod engine;
mod layers;
mod panel;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
pub use panel::Panel;
pub use platform::list;

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Button {
    A,
    B,
    X,
    Y,
    LB,
    RB,
    LT,
    RT,
    L3,
    R3,
    Start,
    Back,
    Up,
    Down,
    Left,
    Right,
    Middle,
    Side,
    Extra,
}
use Button::*;

const PAD: &[(Button, &str)] = &[
    (A, "A"),
    (B, "B"),
    (X, "X"),
    (Y, "Y"),
    (LB, "LB"),
    (RB, "RB"),
    (LT, "LT"),
    (RT, "RT"),
    (L3, "L3"),
    (R3, "R3"),
    (Start, "Start"),
    (Back, "Back"),
    (Up, "↑"),
    (Down, "↓"),
    (Left, "←"),
    (Right, "→"),
];
const MOUSE: &[(Button, &str)] = &[(Middle, "中键"), (Side, "侧键 1"), (Extra, "侧键 2")];

impl Button {
    fn name(self) -> &'static str {
        PAD.iter().chain(MOUSE).find(|(b, _)| *b == self).unwrap().1
    }
    fn mouse(self) -> bool {
        matches!(self, Middle | Side | Extra)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub prefix: Option<Button>,
    pub button: Button,
    pub output: String,
    pub tap: bool,
}

impl Binding {
    pub fn description(&self) -> String {
        let prefix = self
            .prefix
            .map(|b| format!("{} + ", b.name()))
            .unwrap_or_default();
        format!(
            "{} {prefix}{}",
            if self.button.mouse() {
                "鼠标"
            } else {
                "手柄"
            },
            self.button.name()
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Off,
    Pointer,
    Scroll,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Controls {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub layers: std::collections::BTreeMap<Button, DeviceLayer>,
    pub bindings: Vec<Binding>,
    pub sticks: [Mode; 2],
    pub dead_zone: u32,
    pub speed: u32,
    pub curve: u32,
    pub scroll: u32,
    pub precision: u32,
    pub invert_y: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceLayer {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticks: Option<[Mode; 2]>,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            layers: Default::default(),
            bindings: vec![],
            sticks: [Mode::Off; 2],
            dead_zone: 16,
            speed: 1000,
            curve: 180,
            scroll: 12,
            precision: 20,
            invert_y: false,
        }
    }
}

impl Controls {
    pub fn same_device(&self, other: &Self, mouse: bool) -> bool {
        let same_bindings = self
            .bindings
            .iter()
            .filter(|b| b.button.mouse() == mouse)
            .eq(other.bindings.iter().filter(|b| b.button.mouse() == mouse));
        let same_layers = self
            .layers
            .iter()
            .filter(|(k, _)| k.mouse() == mouse)
            .eq(other.layers.iter().filter(|(k, _)| k.mouse() == mouse));
        same_bindings
            && same_layers
            && (mouse
                || (self.sticks == other.sticks
                    && self.dead_zone == other.dead_zone
                    && self.speed == other.speed
                    && self.curve == other.curve
                    && self.scroll == other.scroll
                    && self.precision == other.precision
                    && self.invert_y == other.invert_y))
    }
    pub fn count(&self, mouse: bool) -> usize {
        self.bindings
            .iter()
            .filter(|b| b.button.mouse() == mouse)
            .count()
    }
    fn response(&self, radius: f32) -> f32 {
        let dead = self.dead_zone as f32 / 100.;
        ((radius.clamp(dead, 1.) - dead) / (1. - dead)).powf(self.curve as f32 / 100.)
    }
    pub(crate) fn starter(&mut self) {
        self.bindings.retain(|b| b.button.mouse());
        for (prefix, button, output, tap) in [
            (None, A, "MouseLeft", false),
            (None, B, "MouseRight", false),
            (None, X, "Ctrl+C", true),
            (None, Y, "Ctrl+V", true),
            (None, LB, "Fine", false),
            (None, RT, "Ctrl+Win", false),
            (Some(RB), X, "Ctrl+Z", true),
            (Some(RB), Y, "Ctrl+Shift+Z", true),
            (None, Up, "Up", false),
            (None, Down, "Down", false),
            (None, Left, "Left", false),
            (None, Right, "Right", false),
        ] {
            self.bindings.push(Binding {
                prefix,
                button,
                output: output.into(),
                tap,
            });
        }
        self.sticks = [Mode::Pointer, Mode::Scroll];
    }
    fn uses(&self, button: Button) -> bool {
        self.bindings
            .iter()
            .any(|b| b.button == button || b.prefix == Some(button))
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (5..=45).contains(&self.dead_zone)
                && (100..=2500).contains(&self.speed)
                && (100..=300).contains(&self.curve)
                && (1..=40).contains(&self.scroll)
                && (5..=80).contains(&self.precision),
            "摇杆参数超出范围"
        );
        for (button, layer) in &self.layers {
            ensure!(
                !layer.name.trim().is_empty()
                    && layer.name.chars().count() <= 24
                    && !layer.name.chars().any(char::is_control),
                "键层名称应为 1 到 24 个可见字符"
            );
            ensure!(
                !button.mouse() || layer.sticks.is_none(),
                "鼠标层不能控制手柄摇杆"
            );
        }
        let mut pairs = HashSet::new();
        for b in &self.bindings {
            ensure!(
                b.prefix != Some(b.button)
                    && b.prefix.is_none_or(|p| p.mouse() == b.button.mouse()),
                "请使用同一设备上的不同按键"
            );
            ensure!(pairs.insert((b.prefix, b.button)), "同一按键组合重复绑定");
            ensure!(!b.tap || b.output != "Fine", "精细模式需要按住");
            if crate::windows::action(&b.output) {
                ensure!(b.tap, "窗口动作需要点按");
                continue;
            }
            let _ = shortcut(&b.output)?;
            if !b.tap && b.output != "Fine" {
                ensure!(
                    b.prefix.is_some()
                        || (!self.bindings.iter().any(|v| v.prefix == Some(b.button))
                            && self
                                .layers
                                .get(&b.button)
                                .is_none_or(|l| l.sticks.is_none())),
                    "{} 已用于组合前缀，单键只能设为点按或精细模式",
                    b.button.name()
                );
            }
        }
        Ok(())
    }
}

fn set_mapping(c: &mut Controls, button: Button, prefix: Option<Button>, output: &str, tap: bool) {
    let slot = c
        .bindings
        .iter()
        .position(|b| b.button == button && b.prefix == prefix);
    let binding = Binding {
        button,
        prefix,
        output: output.into(),
        tap,
    };
    match slot {
        Some(i) if output.is_empty() => {
            c.bindings.remove(i);
        }
        Some(i) => c.bindings[i] = binding,
        None if !output.is_empty() => c.bindings.push(binding),
        None => {}
    }
}

// Device identifiers belong to this host and never enter the Gist.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Devices {
    pub pad: String,
    pub mouse: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Code(u16, u16),
    Mouse(bool),
}
use Key::Code;

fn shortcut(text: &str) -> Result<Vec<Key>> {
    match text {
        "MouseLeft" => return Ok(vec![Key::Mouse(true)]),
        "MouseRight" => return Ok(vec![Key::Mouse(false)]),
        "Fine" => return Ok(vec![]),
        _ => {}
    }
    ensure!(text.len() <= 64, "快捷键过长");
    let mut mods = Vec::new();
    let mut main = None;
    for part in text.split('+') {
        let name = part.trim().to_ascii_uppercase();
        let token = name.as_str();
        let modifier = match token {
            "CTRL" => Some(Code(29, 0x11)),
            "SHIFT" => Some(Code(42, 0x10)),
            "ALT" => Some(Code(56, 0x12)),
            "WIN" | "SUPER" | "META" => Some(Code(125, 0x5b)),
            _ => None,
        };
        if let Some(key) = modifier {
            ensure!(!mods.contains(&key), "修饰键不能重复");
            mods.push(key);
            continue;
        }
        ensure!(main.is_none(), "快捷键只能包含一个普通按键");
        let key = match token {
            "-" => Code(12, 189),
            "=" => Code(13, 187),
            "[" => Code(26, 219),
            "]" => Code(27, 221),
            ";" => Code(39, 186),
            "'" => Code(40, 222),
            "GRAVE" => Code(41, 192),
            "\\" => Code(43, 220),
            "," => Code(51, 188),
            "." => Code(52, 190),
            "/" => Code(53, 191),
            "SPACE" => Code(57, 32),
            "TAB" => Code(15, 9),
            "ENTER" | "RETURN" => Code(28, 13),
            "ESC" => Code(1, 27),
            "BACKSPACE" => Code(14, 8),
            "INSERT" | "INS" => Code(110, 45),
            "DELETE" | "DEL" => Code(111, 46),
            "HOME" => Code(102, 36),
            "END" => Code(107, 35),
            "PAGEUP" => Code(104, 33),
            "PAGEDOWN" => Code(109, 34),
            "UP" => Code(103, 38),
            "DOWN" => Code(108, 40),
            "LEFT" => Code(105, 37),
            "RIGHT" => Code(106, 39),
            _ if name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase() => {
                let ch = name.as_bytes()[0];
                Code(
                    [
                        30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31,
                        20, 22, 47, 17, 45, 21, 44,
                    ][(ch - b'A') as usize],
                    ch as u16,
                )
            }
            _ if name.len() == 1 && name.as_bytes()[0].is_ascii_digit() => {
                let ch = name.as_bytes()[0];
                Code(
                    if ch == b'0' {
                        11
                    } else {
                        u16::from(ch - b'0') + 1
                    },
                    ch as u16,
                )
            }
            _ if token.starts_with('F') => {
                let n = token[1..].parse::<u16>().unwrap_or_default();
                ensure!((1..=12).contains(&n), "功能键支持 F1 到 F12");
                Code(if n <= 10 { 58 + n } else { 76 + n }, 111 + n)
            }
            _ => bail!("请按键录入，或填写 Enter、Home、Ctrl+Shift+A 等键名"),
        };
        main = Some(key);
    }
    mods.extend(main);
    Ok(mods)
}

pub(crate) fn validate_chord(text: &str) -> Result<()> {
    ensure!(
        !matches!(text, "Fine" | "MouseLeft" | "MouseRight"),
        "请使用键盘快捷键"
    );
    shortcut(text).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Profile, State};
    #[test]
    fn accepts_pure_modifiers_and_rejects_ambiguous_input() {
        assert_eq!(
            shortcut("Ctrl + Win").unwrap(),
            [Code(29, 17), Code(125, 91)]
        );
        assert_eq!(shortcut("shift+ctrl+f12").unwrap().len(), 3);
        for invalid in [
            "",
            "Ctrl+",
            "Win+Super",
            "A+B",
            "F13",
            "(cmd shell)",
            "Fine+A",
        ] {
            assert!(shortcut(invalid).is_err());
        }
        let mut controls = Controls::default();
        controls.starter();
        controls.bindings.push(controls.bindings[0].clone());
        assert!(controls.validate().is_err());
    }
    #[test]
    fn old_profiles_upgrade_and_device_paths_are_never_synced() {
        let mut state = State::default();
        state.peripherals.mouse = "private-path".into();
        state.profile.controls.starter();
        let mut value = serde_json::to_value(&state.profile).unwrap();
        assert!(!value.to_string().contains("private-path"));
        let downloaded: Profile = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(downloaded, state.profile);
        value["controls"]["curve"] = serde_json::json!(0);
        assert!(
            serde_json::from_value::<Profile>(value.clone())
                .unwrap()
                .validate()
                .is_err()
        );
        value.as_object_mut().unwrap().remove("controls");
        let original: Profile = serde_json::from_value(value).unwrap();
        assert_eq!(original.controls, Controls::default());
    }
}
