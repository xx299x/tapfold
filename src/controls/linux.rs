use super::{
    Button::*,
    Controls, Devices, Key,
    engine::{Engine, Event},
};
use anyhow::{Context, Result, ensure};
use evdev::{
    AttributeSet, Device, EventType, InputEvent, KeyCode, RelativeAxisCode, uinput::VirtualDevice,
};
use std::{collections::HashSet, fs, io::ErrorKind, path::Path, process::Command};

fn has(bits: &str, bit: usize) -> bool {
    bits.split_whitespace()
        .rev()
        .nth(bit / 64)
        .and_then(|v| u64::from_str_radix(v, 16).ok())
        .is_some_and(|n| n & (1u64 << (bit % 64)) != 0)
}
fn matches_device(keys: &str, axes: &str, relative: &str, mouse: bool) -> bool {
    if mouse {
        has(keys, 272) && has(keys, 273) && has(relative, 0) && has(relative, 1) && !has(keys, 30)
    } else {
        has(keys, 304) && has(keys, 305) && has(axes, 0) && has(axes, 1)
    }
}

struct Source {
    id: String,
    label: String,
    node: String,
}
fn discover(mouse: bool) -> Vec<Source> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for dir in ["/dev/input/by-id", "/dev/input/by-path", "/dev/input"] {
        let mut paths: Vec<_> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|d| d.path())
            .collect();
        paths.sort();
        for path in paths {
            let Ok(node) = path.canonicalize() else {
                continue;
            };
            let Some(name) = node.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if node.parent() != Some(Path::new("/dev/input"))
                || name
                    .strip_prefix("event")
                    .is_none_or(|n| n.parse::<u32>().is_err())
                || !seen.insert(node.clone())
            {
                continue;
            }
            let sys = Path::new("/sys/class/input").join(name).join("device");
            let read = |file: &str| {
                fs::read_to_string(sys.join(file))
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            };
            let title = read("name");
            let seat = std::env::var("XDG_SEAT").unwrap_or_else(|_| "seat0".into());
            let info = fs::read_to_string(format!(
                "/run/udev/data/c{}",
                fs::read_to_string(Path::new("/sys/class/input").join(name).join("dev"))
                    .unwrap_or_default()
                    .trim()
            ))
            .unwrap_or_default();
            if info
                .lines()
                .find_map(|l| l.strip_prefix("E:ID_SEAT="))
                .unwrap_or("seat0")
                != seat
                || (sys
                    .canonicalize()
                    .is_ok_and(|p| p.starts_with("/sys/devices/virtual"))
                    && read("id/bustype") != "0005")
            {
                continue;
            }
            if title.starts_with("Tapfold") || title.to_lowercase().contains("kanata") {
                continue;
            }
            if !matches_device(
                &read("capabilities/key"),
                &read("capabilities/abs"),
                &read("capabilities/rel"),
                mouse,
            ) {
                continue;
            }
            let id = if dir == "/dev/input" {
                format!("{}|{}|{}", title, read("uniq"), read("phys"))
            } else {
                path.to_string_lossy().into_owned()
            };
            found.push(Source {
                id,
                label: format!("{title} · {name}"),
                node: node.to_string_lossy().into_owned(),
            });
        }
    }
    found
}
pub fn list(mouse: bool) -> Vec<(String, String)> {
    discover(mouse)
        .into_iter()
        .map(|s| (s.id, s.label))
        .collect()
}
fn node(id: &str, mouse: bool) -> Result<String> {
    discover(mouse)
        .into_iter()
        .find(|s| s.id == id)
        .map(|s| s.node)
        .context("设备未连接，请刷新列表后重新选择")
}

pub fn grant(ids: &[String], mouse: bool) -> Result<()> {
    let paths = ids
        .iter()
        .map(|id| node(id, mouse))
        .collect::<Result<Vec<_>>>()?;
    ensure!(!paths.is_empty(), "未发现设备");
    // SAFETY: getuid has no arguments.
    let uid = unsafe { libc::getuid() };
    let status = Command::new("/usr/bin/pkexec")
        .args(["/usr/bin/setfacl", "-m", &format!("u:{uid}:rw"), "--"])
        .args(paths)
        .arg("/dev/uinput")
        .status()?;
    ensure!(status.success(), "授权取消或失败");
    Ok(())
}

fn event_key(code: u16, down: bool) -> InputEvent {
    InputEvent::new(EventType::KEY.0, code, i32::from(down))
}
fn rel(code: u16, value: i32) -> InputEvent {
    InputEvent::new(EventType::RELATIVE.0, code, value)
}

pub struct Driver {
    pad: Option<Device>,
    mouse: Option<Device>,
    ranges: [(i32, i32); 6],
    pointer: VirtualDevice,
    keys: VirtualDevice,
}

impl Driver {
    pub fn open(devices: &Devices, config: &Controls) -> Result<Self> {
        let open = |id: &str, mouse| -> Result<Option<Device>> {
            if id.is_empty() {
                return Ok(None);
            }
            let dev = Device::open(node(id, mouse)?).context("无法读取设备，请先授权")?;
            dev.set_nonblocking(true)?;
            Ok(Some(dev))
        };
        let pad = open(&devices.pad, false)?;
        let mut mouse = open(&devices.mouse, true)?;
        let mut ranges = [(0, 0); 6];
        if let Some(pad) = &pad {
            for (code, info) in pad.get_absinfo()? {
                if let Some(range) = ranges.get_mut(code.0 as usize) {
                    *range = (info.minimum(), info.maximum());
                }
            }
        }
        if let Some(dev) = &mouse {
            let keys = dev.supported_keys().context("鼠标无可用按键")?;
            ensure!(
                !keys.contains(KeyCode::KEY_A) && keys.contains(KeyCode::BTN_LEFT),
                "设备类型已变化，请重新选择"
            );
            for (button, code) in [(Middle, 274), (Side, 275), (Extra, 276)] {
                ensure!(
                    !config.uses(button) || keys.contains(KeyCode(code)),
                    "所选鼠标不支持{}",
                    button.name()
                );
            }
        }
        let pointer_keys = AttributeSet::from_iter((272..=279).map(KeyCode));
        let mut axes = AttributeSet::from_iter([0, 1, 6, 8].map(RelativeAxisCode));
        if let Some(caps) = mouse.as_ref().and_then(|m| m.supported_relative_axes()) {
            for axis in caps.iter() {
                axes.insert(axis);
            }
        }
        let pointer = VirtualDevice::builder()
            .context("请先授权 /dev/uinput")?
            .name("Tapfold Pointer")
            .with_relative_axes(&axes)?
            .with_keys(&pointer_keys)?
            .build()?;
        // Advertise a normal keyboard even when only modifiers are bound.
        let keys = VirtualDevice::builder()?
            .name("Tapfold Shortcuts")
            .with_keys(&AttributeSet::from_iter((1..=126).map(KeyCode)))?
            .build()?;
        // Give the compositor time to register the virtual pointer before grabbing the mouse.
        std::thread::sleep(std::time::Duration::from_millis(250));
        if let Some(dev) = &mut mouse {
            dev.grab().context("鼠标已由其他程序接管")?;
        }
        Ok(Self {
            mouse,
            pad,
            ranges,
            pointer,
            keys,
        })
    }
    pub fn read(&mut self, engine: &mut Engine) -> Result<()> {
        if let Some(pad) = &mut self.pad {
            match pad.fetch_events() {
                Ok(events) => {
                    for e in events {
                        pad_event(engine, e, &self.ranges);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) => return Err(e).context("手柄已断开"),
            }
        }
        if let Some(mouse) = &mut self.mouse {
            match mouse.fetch_events() {
                Ok(events) => {
                    let mut forward = Vec::new();
                    for e in events {
                        if e.event_type() == EventType::KEY {
                            let b = match e.code() {
                                274 => Some(Middle),
                                275 => Some(Side),
                                276 => Some(Extra),
                                _ => None,
                            };
                            if let Some(b) = b
                                && engine.mapped(b)
                            {
                                engine.button(b, e.value() != 0);
                                continue;
                            }
                            if (272..=279).contains(&e.code()) {
                                forward.push(e);
                            }
                        } else if e.event_type() == EventType::RELATIVE {
                            forward.push(e);
                        } else if e.event_type() == EventType::SYNCHRONIZATION
                            && !forward.is_empty()
                        {
                            self.pointer.emit(&forward)?;
                            forward.clear();
                        }
                    }
                    if !forward.is_empty() {
                        self.pointer.emit(&forward)?;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) => return Err(e).context("鼠标已断开"),
            }
        }
        Ok(())
    }
    pub fn send(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Key(Key::Code(k, _), down) => self.keys.emit(&[event_key(k, down)])?,
            Event::Key(Key::Mouse(left), down) => self
                .pointer
                .emit(&[event_key(if left { 272 } else { 273 }, down)])?,
            Event::Motion(x, y) => self.pointer.emit(&[rel(0, x), rel(1, y)])?,
            Event::Scroll(x, y) => self.pointer.emit(&[rel(6, x), rel(8, y)])?,
        }
        Ok(())
    }
}

fn pad_event(engine: &mut Engine, e: InputEvent, ranges: &[(i32, i32); 6]) {
    let code = e.code();
    let value = e.value();
    if e.event_type() == EventType::KEY {
        let button = match code {
            304 => A,
            305 => B,
            307 => X,
            308 => Y,
            310 => LB,
            311 => RB,
            312 => LT,
            313 => RT,
            314 => Back,
            315 => Start,
            317 => L3,
            318 => R3,
            544 => Up,
            545 => Down,
            546 => Left,
            547 => Right,
            _ => return,
        };
        engine.button(button, value != 0);
    } else if e.event_type() == EventType::ABSOLUTE {
        match code {
            16 => {
                engine.button(Left, value < 0);
                engine.button(Right, value > 0);
            }
            17 => {
                engine.button(Up, value < 0);
                engine.button(Down, value > 0);
            }
            0..=5 => {
                let (min, max) = ranges[code as usize];
                if max <= min {
                    return;
                }
                let v = (value as f32 - min as f32) / (max as f32 - min as f32);
                match code {
                    2 | 5 => engine.trigger(if code == 2 { LT } else { RT }, v),
                    _ => engine.axis(if code < 2 { code } else { code - 1 } as usize, v * 2. - 1.),
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[test]
fn receiver_with_joystick_symlink_is_not_a_gamepad() {
    assert!(!matches_device(
        "c000 0 0 40000001000000 1200000000 0 100000800000000 40000010cc00 10168000000000 0",
        "10000030000",
        "0",
        false
    ));
    assert!(matches_device("3000000000000 0 0 0 0", "3", "0", false));
    assert!(matches_device("1f0000 0 0 0 0", "0", "3", true));
}

#[test]
fn axis_events_handle_trigger_hat_and_signed_ranges() {
    let mut e = Engine::default();
    let mut ranges = [(-32768, 32767); 6];
    ranges[5] = (0, 255);
    let abs = |engine: &mut Engine, code, value| {
        pad_event(
            engine,
            InputEvent::new(EventType::ABSOLUTE.0, code, value),
            &ranges,
        )
    };
    abs(&mut e, 0, -32768);
    abs(&mut e, 4, 32767);
    assert_eq!(e.snapshot().axes, [-1., 0., 0., 1.]);
    abs(&mut e, 5, 255);
    abs(&mut e, 16, 1);
    assert_eq!(e.snapshot().buttons, [RT, Right]);
    abs(&mut e, 5, 110);
    abs(&mut e, 16, -1);
    assert_eq!(e.snapshot().buttons, [RT, Left]);
    abs(&mut e, 5, 0);
    abs(&mut e, 16, 0);
    assert!(e.snapshot().buttons.is_empty());
}
