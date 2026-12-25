use crate::{applications::Local, config::Config};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

// Composite triggers have stable command IDs after the physical layout and base.
// Append new ones to preserve IDs used by an already running engine.
const ORIGINAL_COMBOS: &[(&str, &str)] = &[
    ("spc+shift", "空格 + Shift"),
    ("caps+shift", "Caps + Shift"),
    ("caps+spc", "Caps + 空格"),
    ("super", "Super"),
    ("super+shift", "Super + Shift"),
    ("alt", "Alt"),
    ("grv+shift", "反引号 + Shift"),
];
pub const MODIFIERS: [(&str, &str, [&str; 2]); 4] = [
    ("shift", "Shift", ["lsft", "rsft"]),
    ("alt", "Alt", ["lalt", "ralt"]),
    ("ctrl", "Ctrl", ["lctl", "rctl"]),
    ("super", "Super", ["lmet", "rmet"]),
];

// IDs must depend only on the bundled physical layout, never on the order
// in which a user creates or deletes layers.
pub static COMBOS: std::sync::LazyLock<Vec<(String, String)>> = std::sync::LazyLock::new(|| {
    let mut entries: Vec<_> = ORIGINAL_COMBOS
        .iter()
        .map(|&(key, title)| (key.to_owned(), title.to_owned()))
        .collect();
    for key in Config::example().kanata.keys {
        if !editable(&key) && !matches!(key.as_str(), "spc" | "caps") {
            continue;
        }
        let name = match key.as_str() {
            "spc" => "空格".to_owned(),
            "caps" => "Caps".to_owned(),
            "grv" => "反引号".to_owned(),
            _ => crate::desktop::key_name(&key),
        };
        for (modifier, title, _) in MODIFIERS {
            let id = format!("{key}+{modifier}");
            if !ORIGINAL_COMBOS.iter().any(|(k, _)| *k == id) {
                entries.push((id, format!("{name} + {title}")));
            }
        }
    }
    // Keep the original numeric layer IDs stable for running engines.
    for (id, title) in [
        ("ctrl", "Ctrl"),
        ("shift", "Shift"),
        ("ctrl+shift", "Ctrl + Shift"),
        ("ctrl+alt", "Ctrl + Alt"),
        ("alt+shift", "Alt + Shift"),
        ("super+ctrl", "Super + Ctrl"),
        ("super+alt", "Super + Alt"),
    ] {
        entries.push((id.into(), title.into()));
    }
    entries
});
pub fn modifier(key: &str) -> bool {
    MODIFIERS.iter().any(|(m, _, _)| *m == key)
}
pub fn global(trigger: &str) -> bool {
    trigger.split('+').all(modifier)
}

pub fn combo_title(k: &str) -> Option<&'static str> {
    COMBOS.iter().find(|(s, _)| s == k).map(|s| s.1.as_str())
}

pub fn bindable(k: &str) -> bool {
    editable(k) || matches!(k, "caps" | "spc" | "rctl" | "rmet" | "ralt")
}

pub fn held_key(trigger: &str, key: &str) -> bool {
    trigger.split('+').any(|k| {
        k == key
            || MODIFIERS
                .iter()
                .any(|(m, _, keys)| *m == k && keys.contains(&key))
    })
}

pub fn combinations(key: &str) -> Vec<(String, &'static str)> {
    let mut combos = Vec::new();
    for (modifier, name, _) in MODIFIERS {
        let trigger = format!("{key}+{modifier}");
        if combo_title(&trigger).is_some() {
            combos.push((trigger, name));
        }
    }
    if matches!(key, "spc" | "caps") {
        combos.push((
            "caps+spc".to_owned(),
            if key == "spc" { "Caps" } else { "空格" },
        ));
    }
    combos
}

impl Profile {
    pub fn combinations(&self) -> impl Iterator<Item = &'static (String, String)> + '_ {
        COMBOS.iter().filter(|(key, _)| {
            key.split_once('+')
                .is_none_or(|(base, _)| modifier(base) || self.find(base).is_some())
        })
    }
    pub fn combo_conflict(
        &self,
        trigger: &str,
        current: Option<usize>,
    ) -> Option<(&'static str, &'static str)> {
        if trigger != "caps+spc" {
            return None;
        }
        [
            ("spc", "caps"),
            ("caps", "spc"),
            ("spc+shift", "caps"),
            ("caps+shift", "spc"),
        ]
        .into_iter()
        .find(|&(base, key)| {
            self.find(base)
                .is_some_and(|i| Some(i) != current && !self.get(i, key).is_empty())
        })
    }

    pub fn reserved_right(&self, group: usize, modifier: &str) -> Option<&'static str> {
        MODIFIERS
            .iter()
            .find(|(_, name, _)| *name == modifier)
            .map(|(_, _, sides)| sides[1])
            .filter(|key| !self.get(group, key).is_empty())
    }

    pub fn transition(&self, i: usize, key: &str) -> Option<usize> {
        let trigger = self.trigger(i);
        match (trigger, key) {
            ("caps" | "caps+shift", "spc") | ("spc" | "spc+shift", "caps") => self.find("caps+spc"),
            _ if trigger.contains('+') || trigger == "base" || modifier(trigger) => None,
            _ => {
                let (modifier, _, _) = MODIFIERS.iter().find(|(_, _, keys)| keys.contains(&key))?;
                // Preserve explicit right modifier bindings such as Space + right Ctrl.
                if !self.get(i, key).is_empty() {
                    return None;
                }
                self.find(&format!("{trigger}+{modifier}"))
            }
        }
    }
}

pub const OS: &str = std::env::consts::OS;
pub const SYSTEMS: [(&str, &str); 3] = [
    ("windows", "Windows"),
    ("linux", "Linux"),
    ("macos", "macOS"),
];
pub fn sources() -> impl Iterator<Item = (&'static str, &'static str)> {
    SYSTEMS.into_iter().filter(|(id, _)| *id != OS)
}
#[cfg(test)]
pub const OTHER_OS: &str = if cfg!(windows) { "linux" } else { "windows" };
pub const DELAYS: [(u16, &str); 4] = [
    (150, "150 ms · 灵敏"),
    (200, "200 ms · 默认"),
    (250, "250 ms · 稳定"),
    (300, "300 ms · 舒缓"),
];

// Only these tokens can enter a generated Kanata file, including after a cloud download.
pub const ACTIONS: &[(&str, &str)] = &[
    ("", "跟随原键"),
    ("window-add", "收藏前台窗口"),
    ("C-ins", "复制 Ins"),
    ("paste-ins", "粘贴 Ins"),
    ("rctl", "右 Ctrl"),
    ("lsft", "左 Shift"),
    ("C-A-[", "前一项"),
    ("C-A-]", "后一项"),
    ("unicode-slash", "反斜杠"),
    ("unicode-dot", "句点"),
    ("unicode-comma", "逗号"),
    ("scroll-left", "左滚"),
    ("scroll-right", "右滚"),
    ("plain-pgup", "上翻页"),
    ("plain-pgdn", "下翻页"),
    ("plain-ctrl-tab", "下标签"),
    ("plain-ctrl-pgup", "前标签"),
    ("plain-ctrl-pgdn", "后标签"),
    ("screen-left", "左屏"),
    ("screen-right", "右屏"),
    ("switch-windows", "切窗口"),
    ("switch-tabs", "找标签"),
    ("toggle-max", "切换最大化"),
    ("close-window", "关闭窗口"),
    ("notify-open", "通知"),
    ("screen-next", "换屏"),
    ("left", "向左"),
    ("down", "向下"),
    ("up", "向上"),
    ("rght", "向右"),
    ("C-left", "上个词"),
    ("C-rght", "下个词"),
    ("home", "行首"),
    ("end", "行尾"),
    ("S-left", "左选"),
    ("S-rght", "右选"),
    ("S-up", "上选"),
    ("S-down", "下选"),
    ("S-home", "选至首"),
    ("S-end", "选至尾"),
    ("pgup", "上翻页"),
    ("pgdn", "下翻页"),
    ("bspc", "退格"),
    ("del", "删除"),
    ("ret", "回车"),
    ("esc", "退出"),
    ("tab", "制表"),
    ("(multi lctl lmet)", "Ctrl+Win"),
    ("C-c", "复制"),
    ("C-v", "粘贴"),
    ("C-x", "剪切"),
    ("C-z", "撤销"),
    ("C-s", "保存"),
    ("C-a", "全选"),
    ("C-f", "查找"),
    ("C-w", "关标签"),
    ("C-tab", "下标签"),
    ("C-S-tab", "上标签"),
    ("A-tab", "切窗口"),
    ("A-f4", "关窗口"),
    ("M-left", "左分屏"),
    ("M-rght", "右分屏"),
    ("M-up", "最大化"),
    ("M-down", "还原"),
    ("M-h", "隐藏"),
    ("M-d", "桌面"),
    ("M-l", "锁屏"),
    ("M-pgup", "上桌面"),
    ("M-pgdn", "下桌面"),
    ("C-M-left", "上桌面"),
    ("C-M-rght", "下桌面"),
    ("M-e", "文件夹"),
    ("C-A-t", "终端"),
    ("volu", "音量+"),
    ("vold", "音量−"),
    ("mute", "静音"),
    ("pp", "播放"),
    ("mouse-up", "鼠标上"),
    ("mouse-down", "鼠标下"),
    ("mouse-left", "鼠标左"),
    ("mouse-right", "鼠标右"),
    ("click-left", "左击"),
    ("click-right", "右击"),
    ("scroll-up", "上滚"),
    ("scroll-down", "下滚"),
];

pub const BASE: usize = 2;
pub type Bindings = BTreeMap<String, String>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub trigger: String,
    pub name: String,
    pub bindings: Bindings,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub windows: BTreeMap<String, String>,
    #[serde(default)]
    pub base: Bindings,
    #[serde(default)]
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub controls: crate::controls::Controls,
    version: u8,
    platform: String,
    pub hold_ms: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caps_ms: Option<u16>,
    pub space: BTreeMap<String, String>,
    pub caps: BTreeMap<String, String>,
}

impl Profile {
    pub fn preset(full: bool) -> Self {
        let mut p = Self {
            windows: Default::default(),
            version: 1,
            base: Default::default(),
            layers: vec![],
            controls: Default::default(),
            platform: OS.into(),
            hold_ms: 200,
            caps_ms: None,
            space: BTreeMap::new(),
            caps: BTreeMap::new(),
        };
        p.set(0, "f1", crate::windows::ADD);
        for (key, act) in [("s", "left"), ("d", "down"), ("e", "up"), ("f", "rght")] {
            p.set(0, key, act);
        }
        if full {
            p.grave().expect("valid built-in layer");
            for (key, act) in [
                ("a", "C-left"),
                ("g", "C-rght"),
                ("j", "S-left"),
                ("l", "S-rght"),
                ("i", "S-up"),
                ("k", "S-down"),
                ("u", "S-home"),
                ("o", "S-end"),
                ("p", "home"),
                (";", "end"),
                ("b", "esc"),
                ("r", "del"),
                ("t", "ret"),
                ("w", "bspc"),
                ("x", "C-x"),
                ("z", "C-z"),
                ("c", "C-c"),
                ("v", "C-v"),
            ] {
                p.set(0, key, act);
            }
            for (key, act) in [
                ("b", "mute"),
                ("g", "vold"),
                ("t", "volu"),
                ("s", "M-left"),
                ("d", "M-down"),
                ("e", "M-up"),
                ("f", "M-rght"),
                ("q", "A-f4"),
                ("w", "A-tab"),
            ] {
                p.set(1, key, act);
            }
            let shortcuts = if OS == "windows" {
                [
                    ("j", "C-M-left"),
                    ("l", "C-M-rght"),
                    ("a", "M-e"),
                    (",", "M-d"),
                ]
            } else {
                [
                    ("j", "M-pgup"),
                    ("l", "M-pgdn"),
                    ("a", "C-A-t"),
                    (",", "M-h"),
                ]
            };
            for (k, v) in shortcuts {
                p.set(1, k, v);
            }
            for (key, act) in [
                ("q", "C-a"),
                ("h", "C-f"),
                ("n", "C-s"),
                ("y", "shortcut:Ctrl+Shift+Z"),
                (",", "pgup"),
                (".", "pgdn"),
            ] {
                p.set(0, key, act);
            }
            for (trigger, name, bindings) in [
                (
                    "spc+shift",
                    "文字选区",
                    &[
                        ("e", "S-up"),
                        ("s", "S-left"),
                        ("d", "S-down"),
                        ("f", "S-rght"),
                        ("a", "shortcut:Ctrl+Shift+Left"),
                        ("g", "shortcut:Ctrl+Shift+Right"),
                        ("p", "S-home"),
                        (";", "S-end"),
                        (",", "shortcut:Shift+PageUp"),
                        (".", "shortcut:Shift+PageDown"),
                    ][..],
                ),
                (
                    "caps+shift",
                    "浏览器",
                    &[
                        ("t", "shortcut:Ctrl+T"),
                        ("r", "shortcut:Ctrl+Shift+T"),
                        ("w", "C-w"),
                        ("h", "C-S-tab"),
                        ("l", "C-tab"),
                        ("a", "shortcut:Alt+Left"),
                        ("g", "shortcut:Alt+Right"),
                        ("f", "C-f"),
                        ("d", "shortcut:Ctrl+L"),
                        ("e", "shortcut:Ctrl+R"),
                        ("b", "shortcut:Ctrl+D"),
                        ("j", "shortcut:Ctrl+-"),
                        ("k", "shortcut:Ctrl+0"),
                        ("u", "shortcut:Ctrl+="),
                    ][..],
                ),
                (
                    "caps+alt",
                    "开发工具",
                    &[
                        ("p", "shortcut:Ctrl+Shift+P"),
                        ("f", "shortcut:Ctrl+P"),
                        ("s", "shortcut:Ctrl+Shift+F"),
                        ("b", "shortcut:Ctrl+B"),
                        ("j", "shortcut:Ctrl+J"),
                        ("k", "shortcut:Ctrl+Grave"),
                        ("e", "shortcut:Ctrl+Shift+E"),
                        ("g", "shortcut:Ctrl+Shift+G"),
                    ][..],
                ),
            ] {
                let i = p.add(trigger, name).expect("valid built-in combination");
                for &(key, action) in bindings {
                    p.set(i, key, action);
                }
            }
        }
        #[cfg(target_os = "macos")]
        if full {
            for map in
                std::iter::once(&mut p.space).chain(p.layers.iter_mut().map(|l| &mut l.bindings))
            {
                for action in map.values_mut() {
                    *action = match action.as_str() {
                        "shortcut:Ctrl+Shift+Left" => "shortcut:Alt+Shift+Left".into(),
                        "shortcut:Ctrl+Shift+Right" => "shortcut:Alt+Shift+Right".into(),
                        "shortcut:Alt+Left" => "shortcut:Super+[".into(),
                        "shortcut:Alt+Right" => "shortcut:Super+]".into(),
                        _ => action.replace("shortcut:Ctrl+", "shortcut:Super+"),
                    };
                }
            }
            p.set(1, "a", "M-e");
        }
        p
    }

    pub fn count(&self) -> usize {
        3 + self.layers.len()
    }
    pub fn trigger(&self, i: usize) -> &str {
        match i {
            0 => "spc",
            1 => "caps",
            BASE => "base",
            _ => &self.layers[i - 3].trigger,
        }
    }
    pub fn name(&self, i: usize) -> &str {
        match i {
            0 => "空格层",
            1 => "窗口层",
            BASE => "基础层",
            _ => &self.layers[i - 3].name,
        }
    }
    pub fn find(&self, trigger: &str) -> Option<usize> {
        (0..self.count()).find(|&i| self.trigger(i) == trigger)
    }
    pub fn map(&self, i: usize) -> &Bindings {
        match i {
            0 => &self.space,
            1 => &self.caps,
            BASE => &self.base,
            _ => &self.layers[i - 3].bindings,
        }
    }
    pub fn set(&mut self, layer: usize, key: &str, value: &str) {
        let map = match layer {
            0 => &mut self.space,
            1 => &mut self.caps,
            BASE => &mut self.base,
            _ => &mut self.layers[layer - 3].bindings,
        };
        if value.is_empty() {
            map.remove(key);
        } else {
            map.insert(key.to_owned(), value.to_owned());
        }
    }
    pub fn get(&self, layer: usize, key: &str) -> &str {
        self.map(layer).get(key).map(String::as_str).unwrap_or("")
    }
    pub fn add(&mut self, trigger: &str, name: &str) -> Result<usize> {
        self.check_layer(trigger, name, None)?;
        self.layers.push(Layer {
            name: name.trim().into(),
            trigger: trigger.into(),
            bindings: Bindings::new(),
        });
        Ok(self.count() - 1)
    }
    pub fn check_layer(&self, trigger: &str, name: &str, current: Option<usize>) -> Result<()> {
        ensure!(
            combo_title(trigger).is_some()
                || editable(trigger) && Config::example().kanata.keys.iter().any(|k| k == trigger),
            "请选择可用的长按键"
        );
        if let Some((parent, _)) = trigger.split_once('+')
            && !modifier(parent)
        {
            ensure!(
                self.find(parent).is_some_and(|i| Some(i) != current),
                "请先创建对应的单键层"
            );
        }
        if let Some((base, key)) = self.combo_conflict(trigger, current) {
            anyhow::bail!("{base} 层的 {key} 已有绑定，先清除才能切层");
        }
        if let Some(i) = current {
            ensure!(
                !self.map(i).keys().any(|key| held_key(trigger, key)),
                "目标触发键已绑定动作，请先清除绑定"
            );
        }
        ensure!(
            !name.trim().is_empty()
                && name.chars().count() <= 24
                && !name.contains(char::is_control),
            "层名需为 1 至 24 个可见字符"
        );
        for i in 0..self.count() {
            if current != Some(i) {
                ensure!(self.trigger(i) != trigger, "长按键已被其他层使用");
                ensure!(self.name(i) != name.trim(), "层名重复");
            }
        }
        Ok(())
    }
    pub fn grave(&mut self) -> Result<usize> {
        let i = self.add("grv", "指针层")?;
        for (k, v) in [
            ("i", "mouse-up"),
            ("j", "mouse-left"),
            ("k", "mouse-down"),
            ("l", "mouse-right"),
            ("u", "click-left"),
            ("o", "click-right"),
            ("p", "scroll-up"),
            (";", "scroll-down"),
            ("h", "C-S-tab"),
            ("n", "C-tab"),
        ] {
            self.set(i, k, v);
        }
        Ok(i)
    }
    // Explicit cross-platform import only. Ordinary sync still requires the host OS.
    pub fn copy_keyboard(mut self, local: &State, from: &str) -> Result<Self> {
        ensure!(
            self.platform == from && sources().any(|(id, _)| id == from),
            "来源文件的系统标识不匹配"
        );
        self.platform = OS.to_owned();
        self.validate()?;
        self.controls = local.profile.controls.clone();
        self.windows = local.profile.windows.clone();
        let mut groups = BTreeMap::new();
        for i in 0..self.count() {
            // Existing local app and command slots take priority on retained layers.
            if let Some(old) = local.profile.find(self.trigger(i)) {
                for (key, action) in local.profile.map(old) {
                    if action == "local" || crate::windows::reference(action).is_some() {
                        self.set(i, key, action);
                    }
                }
            }
            for (key, action) in self.map(i).clone() {
                let Some(source) = crate::windows::reference(&action) else {
                    continue;
                };
                if local
                    .profile
                    .find(self.trigger(i))
                    .is_some_and(|old| local.profile.get(old, &key) == action)
                {
                    continue;
                }
                // Never resolve a foreign ID against a local launch target, even
                // when the original ID happens to exist in the local catalog.
                let id = groups.entry(source.to_owned()).or_insert_with(|| {
                    let mut n = 0;
                    loop {
                        let id = crate::windows::copy_id(source, n);
                        if !local.favorites.contains_key(&id) && !self.windows.contains_key(&id) {
                            self.windows.insert(id.clone(), String::new());
                            break id;
                        }
                        n += 1;
                    }
                });
                self.set(i, &key, &format!("window:{id}"));
            }
        }
        self.validate().context("复制后与本机保留的键位冲突")?;
        Ok(self)
    }

    pub fn validate(&self) -> Result<()> {
        self.controls.validate()?;
        self.check_windows()?;
        ensure!(
            self.caps_ms.is_none_or(|ms| (80..=1000).contains(&ms)),
            "Caps 长按时间无效"
        );
        ensure!(
            self.version == 1 && self.platform == OS,
            "配置版本或操作系统不匹配"
        );
        ensure!(
            DELAYS.iter().any(|(ms, _)| *ms == self.hold_ms),
            "长按时间无效"
        );
        let layout = Config::example();
        ensure!(
            self.layers.len() <= layout.kanata.keys.len(),
            "键层数量过多"
        );
        for i in 0..self.count() {
            if i > BASE {
                self.check_layer(self.trigger(i), self.name(i), Some(i))?;
            }
            for (key, action) in self.map(i) {
                ensure!(
                    bindable(key)
                        && !held_key(self.trigger(i), key)
                        && self.transition(i, key).is_none()
                        && layout.kanata.keys.contains(key)
                        && key != self.trigger(i),
                    "按键不可用，{} + {key}",
                    self.name(i)
                );
                ensure!(!action.is_empty(), "空动作请改用删除绑定");
                output(action).with_context(|| format!("{} + {key}", self.name(i)))?;
            }
        }
        Ok(())
    }
}

pub fn editable(key: &str) -> bool {
    !matches!(
        key,
        "spc"
            | "caps"
            | "esc"
            | "lctl"
            | "rctl"
            | "lmet"
            | "rmet"
            | "lalt"
            | "ralt"
            | "lsft"
            | "rsft"
            | "scrlck"
            | "prtsc"
            | "pause"
    )
}

// Only constant actions and validated key names can reach Kanata. User commands
// stay out of its configuration, including on a machine receiving a Gist.
pub fn output(action: &str) -> Result<String> {
    if let Some(text) = action.strip_prefix("shortcut:") {
        crate::controls::validate_chord(text)?;
        let mut words = Vec::new();
        for part in text.split('+') {
            let name = part.trim().to_ascii_lowercase();
            let key = match name.as_str() {
                "ctrl" => "lctl",
                "shift" => "lsft",
                "alt" => "lalt",
                "win" | "super" | "meta" => "lmet",
                "grave" => "grv",
                "space" => "spc",
                "enter" | "return" => "ret",
                "insert" => "ins",
                "backspace" => "bspc",
                "delete" => "del",
                "pageup" => "pgup",
                "pagedown" => "pgdn",
                "right" => "rght",
                _ => &name,
            };
            words.push(key.to_owned());
        }
        return Ok(if words.len() == 1 {
            words.remove(0)
        } else {
            format!("(multi {})", words.join(" "))
        });
    }
    if action == "local" || crate::windows::action(action) {
        return Ok("_".into());
    }
    ensure!(ACTIONS.iter().any(|(v, _)| *v == action), "不支持此动作");
    Ok(match action {
        "paste-ins" => "(macro (unshift rsft ins))",
        "unicode-slash" => "(unicode U+005C)",
        "unicode-dot" => "(unicode .)",
        "unicode-comma" => "(unicode ,)",
        "scroll-left" => "(mwheel-accel-left 5 5000 2 0)",
        "scroll-right" => "(mwheel-accel-right 5 5000 2 0)",
        "plain-pgup" => "(macro (unshift pgup))",
        "plain-pgdn" => "(macro (unshift pgdn))",
        "plain-ctrl-tab" => "(macro (unshift lctl tab))",
        "plain-ctrl-pgup" => "(macro (unshift lctl pgup))",
        "plain-ctrl-pgdn" => "(macro (unshift lctl pgdn))",
        "screen-left" => "(macro (unshift lmet lsft left))",
        "screen-right" => "(macro (unshift lmet lsft rght))",
        "screen-next" => "M-S-rght",
        "switch-windows" => "(macro (unmod lalt tab))",
        "switch-tabs" => "C-S-a",
        "toggle-max" => "(macro (unmod lalt f10))",
        "close-window" => "(macro (unmod lalt f4))",
        "notify-open" => "M-n",
        "mouse-up" => "(movemouse-accel-up 10 1000 1 40)",
        "mouse-down" => "(movemouse-accel-down 10 1000 1 40)",
        "mouse-left" => "(movemouse-accel-left 10 1000 1 40)",
        "mouse-right" => "(movemouse-accel-right 10 1000 1 40)",
        "click-left" => "mltp",
        "click-right" => "mrtp",
        "scroll-up" => "(mwheel-accel-up 5 5000 2 0)",
        "scroll-down" => "(mwheel-accel-down 5 5000 2 0)",
        "" => "_",
        _ => action,
    }
    .into())
}
pub fn label(action: &str) -> &str {
    match action {
        "local" => "本机命令",
        _ if action.starts_with("shortcut:") => "快捷键",
        _ => ACTIONS
            .iter()
            .find(|(v, _)| *v == action)
            .map_or("未知", |s| s.1),
    }
}

// Device selection and sync metadata never travel with the portable profile.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct State {
    #[serde(default)]
    pub pending_apps: BTreeMap<String, crate::catalog::Entry>,
    #[serde(default)]
    pub synced_apps: Option<crate::catalog::Catalog>,
    #[serde(default)]
    pub backup_favorites: Option<BTreeMap<String, crate::windows::Favorite>>,
    #[serde(default)]
    pub backup_pending: BTreeMap<String, crate::catalog::Entry>,
    #[serde(default)]
    pub favorites: BTreeMap<String, crate::windows::Favorite>,
    #[serde(default)]
    pub commands: BTreeMap<String, Local>,
    #[serde(default)]
    pub backup_commands: BTreeMap<String, Local>,
    #[serde(default)]
    pub auto_enable: [bool; 3],
    #[serde(default)]
    pub auto_update: bool,
    #[serde(default)]
    pub fullscreen: crate::fullscreen::Settings,
    #[serde(default)]
    pub peripherals: crate::controls::Devices,
    pub profile: Profile,
    pub device: String,
    pub gist: String,
    pub synced: Option<Profile>,
    pub backup: Option<Profile>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            favorites: Default::default(),
            pending_apps: Default::default(),
            synced_apps: None,
            backup_favorites: None,
            backup_pending: Default::default(),
            profile: Profile::preset(true),
            commands: Default::default(),
            backup_commands: Default::default(),
            auto_enable: [false; 3],
            auto_update: false,
            fullscreen: Default::default(),
            peripherals: Default::default(),
            device: "auto".into(),
            gist: String::new(),
            synced: None,
            backup: None,
        }
    }
}

pub fn root() -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .context("无法定位用户配置目录")?
        .join("tapfold"))
}

impl State {
    /// Reset keyboard mappings while keeping device mappings and app favorites.
    /// replace() retains a recoverable copy, including local command bodies.
    pub fn reset_keyboard(&mut self) {
        let mut p = Profile::preset(true);
        p.controls = self.profile.controls.clone();
        p.windows = self.profile.windows.clone();
        self.replace(p, false);
    }

    pub fn bind(&mut self, i: usize, key: &str, action: &str, command: Option<&str>) {
        let slot = format!("{}:{key}", self.profile.trigger(i));
        if let Some(cmd) = command {
            self.commands.insert(slot, Local::Script(cmd.to_owned()));
            self.profile.set(i, key, "local");
        } else {
            self.commands.remove(&slot);
            self.profile.set(i, key, action);
        }
    }
    pub fn edit_layer(&mut self, i: usize, trigger: &str, name: &str) -> Result<()> {
        ensure!(i > BASE, "不能修改内置层");
        self.profile.check_layer(trigger, name, Some(i))?;
        ensure!(
            self.profile.get(i, trigger).is_empty(),
            "目标键已绑定动作，请先清除绑定"
        );
        let old = self.profile.trigger(i).to_owned();
        if old != trigger {
            self.ensure_no_children(&old)?;
        }
        let layer = &mut self.profile.layers[i - 3];
        for key in layer.bindings.keys() {
            if let Some(cmd) = self.commands.remove(&format!("{old}:{key}")) {
                self.commands.insert(format!("{trigger}:{key}"), cmd);
            }
        }
        layer.trigger = trigger.into();
        layer.name = name.trim().into();
        Ok(())
    }
    fn ensure_no_children(&self, parent: &str) -> Result<()> {
        ensure!(
            !self
                .profile
                .layers
                .iter()
                .any(|l| l.trigger.split_once('+').is_some_and(|(p, _)| p == parent)),
            "请先移除该触发键下的组合层"
        );
        Ok(())
    }
    pub fn remove_layer(&mut self, i: usize) -> Result<()> {
        ensure!(i > BASE, "不能删除内置层");
        self.ensure_no_children(self.profile.trigger(i))?;
        let layer = self.profile.layers.remove(i - 3);
        let prefix = format!("{}:", layer.trigger);
        self.commands.retain(|slot, _| !slot.starts_with(&prefix));
        Ok(())
    }
    pub fn prune_commands(&mut self) {
        self.commands.retain(|slot, _| {
            slot.split_once(':').is_some_and(|(trigger, key)| {
                self.profile
                    .find(trigger)
                    .is_some_and(|i| self.profile.get(i, key) == "local")
            })
        });
    }
    pub fn replace(&mut self, p: Profile, restore: bool) {
        self.replace_with_apps(p, restore, None);
    }
    pub fn replace_with_apps(
        &mut self,
        mut p: Profile,
        restore: bool,
        apps: Option<&crate::catalog::Catalog>,
    ) {
        // An older Gist only marked app actions as "local". Keep an existing
        // target at the same slot instead of turning it into an empty script.
        if !restore && p.windows.is_empty() {
            for i in 0..p.count() {
                if let Some(old) = self.profile.find(p.trigger(i)) {
                    for (key, action) in self.profile.map(old) {
                        if p.get(i, key) == "local"
                            && let Some(id) = crate::windows::reference(action)
                        {
                            p.windows
                                .insert(id.to_owned(), self.profile.windows[id].clone());
                            p.set(i, key, action);
                        }
                    }
                }
            }
        }
        let before = self.favorites.clone();
        let pending = self.pending_apps.clone();
        if restore && let Some(old) = self.backup_favorites.take() {
            self.favorites = old;
            self.pending_apps = std::mem::take(&mut self.backup_pending);
        }
        if let Some(apps) = apps {
            // The profile is authoritative for membership, even if an older
            // client has removed an item without updating the catalog.
            apps.import(self, &p);
        }
        if self.profile != p || restore || before != self.favorites || pending != self.pending_apps
        {
            self.backup_favorites = Some(before);
            self.backup_pending = pending;
            self.backup = Some(std::mem::replace(&mut self.profile, p));
            let old = self.commands.clone();
            if restore {
                self.commands = std::mem::take(&mut self.backup_commands);
            }
            self.backup_commands = old;
            self.prune_commands();
        }
    }
    pub fn validate(&self) -> Result<()> {
        self.profile.validate()?;
        self.fullscreen.validate()?;
        for (id, f) in &self.favorites {
            ensure!(crate::windows::valid_id(id), "收藏编号无效");
            Local::App(f.target.clone()).validate()?;
        }
        for (slot, cmd) in &self.commands {
            cmd.validate().with_context(|| format!("本机动作 {slot}"))?;
            let (prefix, key) = slot.split_once(':').context("命令键位格式不正确")?;
            ensure!(
                self.profile
                    .find(prefix)
                    .is_some_and(|i| self.profile.get(i, key) == "local"),
                "未绑定的本机命令 {slot}"
            );
        }
        Ok(())
    }

    fn path(root: &Path) -> PathBuf {
        root.join(format!("{OS}.json"))
    }
    pub fn load(root: &Path) -> Result<Option<Self>> {
        let path = Self::path(root);
        if !path.try_exists()? {
            return Ok(None);
        }
        let mut state: Self = serde_json::from_slice(&fs::read(path)?)?;
        if state.device.is_empty() {
            state.device = "auto".into();
        }
        state.migrate_apps()?;
        if state
            .backup_commands
            .values()
            .any(|v| matches!(v, Local::App(_)))
            && let Some(mut p) = state.backup.take()
        {
            std::mem::swap(&mut state.profile, &mut p);
            std::mem::swap(&mut state.commands, &mut state.backup_commands);
            state.migrate_apps()?;
            std::mem::swap(&mut state.profile, &mut p);
            std::mem::swap(&mut state.commands, &mut state.backup_commands);
            state.backup = Some(p);
        }
        state.validate()?;
        Ok(Some(state))
    }

    pub fn save(&self, root: &Path, expected: Option<&State>) -> Result<()> {
        self.validate()?;
        fs::create_dir_all(root)?;
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("write.lock"))?;
        lock.lock()?;
        ensure!(
            Self::load(root)?.as_ref() == expected,
            "配置已被其他进程修改，请先重新载入"
        );
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.as_file().sync_all()?;
        file.persist(Self::path(root))?;
        Ok(())
    }
}
