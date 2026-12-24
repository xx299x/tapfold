use super::{Binding, Button, Controls, Devices, Key, Mode, platform, shortcut};
use anyhow::{Result, ensure};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) enum Event {
    Key(Key, bool),
    Motion(i32, i32),
    Scroll(i32, i32),
}
#[derive(Default, Clone)]
pub(super) struct Status {
    pub buttons: Vec<Button>,
    pub axes: [f32; 4],
}

struct Active {
    button: Button,
    prefix: Option<Button>,
    keys: Vec<Key>,
    fine: bool,
}

#[derive(Default)]
pub(super) struct Engine {
    config: Controls,
    status: Status,
    consumed: HashSet<Button>,
    active: Vec<Active>,
    remainder: [f32; 4],
    queue: Vec<Event>,
    windows: Vec<String>,
}

impl Engine {
    fn press(&mut self, b: &Binding, tap: bool) {
        if crate::windows::action(&b.output) {
            self.windows.push(b.output.clone());
            return;
        }
        let keys = shortcut(&b.output).expect("validated binding");
        for &k in &keys {
            if !self.active.iter().any(|a| a.keys.contains(&k)) {
                self.queue.push(Event::Key(k, true));
            }
        }
        self.active.push(Active {
            button: b.button,
            prefix: b.prefix,
            keys,
            fine: b.output == "Fine",
        });
        if tap {
            self.release(self.active.len() - 1);
        }
    }
    fn release(&mut self, index: usize) {
        let action = self.active.remove(index);
        for k in action.keys.into_iter().rev() {
            if !self.active.iter().any(|a| a.keys.contains(&k)) {
                self.queue.push(Event::Key(k, false));
            }
        }
    }
    pub fn button(&mut self, button: Button, down: bool) {
        if self.status.buttons.contains(&button) == down {
            return;
        }
        let single = self
            .config
            .bindings
            .iter()
            .find(|b| b.button == button && b.prefix.is_none())
            .cloned();
        let prefix = self
            .config
            .layers
            .get(&button)
            .is_some_and(|l| l.sticks.is_some())
            || self
                .config
                .bindings
                .iter()
                .any(|b| b.prefix == Some(button));
        if down {
            let pair = self
                .status
                .buttons
                .iter()
                .rev()
                .find_map(|held| {
                    self.config
                        .bindings
                        .iter()
                        .find(|b| b.prefix == Some(*held) && b.button == button)
                })
                .cloned();
            self.status.buttons.push(button);
            if let Some(binding) = pair {
                self.consumed.insert(binding.prefix.unwrap());
                self.consumed.insert(button);
                self.press(&binding, binding.tap);
            } else if let Some(b) = single
                && (!prefix || b.output == "Fine")
            {
                self.press(&b, b.tap);
            }
        } else {
            self.status.buttons.retain(|v| *v != button);
            for index in (0..self.active.len()).rev() {
                let a = &self.active[index];
                if a.button == button || a.prefix == Some(button) {
                    self.release(index);
                }
            }
            if !self.consumed.remove(&button)
                && prefix
                && let Some(b) = single
                && b.tap
            {
                self.press(&b, true);
            }
        }
    }
    pub fn trigger(&mut self, button: Button, depth: f32) {
        // Separate thresholds keep the trigger stable when resting near halfway.
        let threshold = if self.status.buttons.contains(&button) {
            0.35
        } else {
            0.55
        };
        self.button(button, depth >= threshold);
    }
    pub fn axis(&mut self, index: usize, value: f32) {
        self.status.axes[index] = value.clamp(-1., 1.);
    }
    #[cfg(target_os = "linux")]
    #[cfg(test)]
    pub(super) fn snapshot(&self) -> &Status {
        &self.status
    }
    #[cfg(target_os = "linux")]
    pub fn mapped(&self, b: Button) -> bool {
        self.config.uses(b)
    }
    fn motion(&mut self, dt: f32) {
        let c = &self.config;
        let dead = c.dead_zone as f32 / 100.;
        let fine = if self.active.iter().any(|a| a.fine) {
            c.precision as f32 / 100.
        } else {
            1.
        };
        let override_modes = self
            .status
            .buttons
            .iter()
            .rev()
            .find_map(|b| c.layers.get(b).and_then(|l| l.sticks.map(|m| (*b, m))));
        let modes = override_modes.map_or(c.sticks, |(_, m)| m);
        if let Some((b, _)) = override_modes
            && self
                .status
                .axes
                .as_chunks::<2>()
                .0
                .iter()
                .any(|a| a[0].hypot(a[1]) > dead)
        {
            self.consumed.insert(b);
        }
        for (i, mode) in modes.iter().enumerate() {
            let (idx, speed) = match mode {
                Mode::Off => continue,
                Mode::Pointer => (0, c.speed),
                Mode::Scroll => (2, c.scroll),
            };
            let x = self.status.axes[i * 2];
            let y = self.status.axes[i * 2 + 1] * if c.invert_y { -1. } else { 1. };
            let radius = x.hypot(y);
            if radius <= dead {
                continue;
            }
            let magnitude = c.response(radius);
            let scale = speed as f32 * dt.min(0.04) * fine * magnitude / radius;
            self.remainder[idx] += x * scale;
            self.remainder[idx + 1] += y * scale;
        }
        let [x, y, h, v] = self.remainder.map(|n| n.trunc() as i32);
        self.remainder = self.remainder.map(f32::fract);
        if x != 0 || y != 0 {
            self.queue.push(Event::Motion(x, y));
        }
        if h != 0 || v != 0 {
            self.queue.push(Event::Scroll(h, -v));
        }
    }
}

#[derive(Default)]
struct SentKeys(Vec<Key>);
impl SentKeys {
    fn record(&mut self, event: Event) {
        match event {
            Event::Key(k, true) => self.0.push(k),
            Event::Key(k, false) => self.0.retain(|v| *v != k),
            _ => {}
        }
    }
    fn releases(self) -> impl Iterator<Item = Event> {
        self.0.into_iter().rev().map(|k| Event::Key(k, false))
    }
}
pub(super) struct Worker {
    stop: mpsc::Sender<()>,
    handle: Option<JoinHandle<Result<()>>>,
    pub status: Arc<Mutex<Status>>,
}

impl Worker {
    pub fn start(devices: Devices, config: Controls) -> Result<Self> {
        config.validate()?;
        ensure!(
            !devices.mouse.is_empty() || !devices.pad.is_empty(),
            "请先连接并选择手柄或鼠标"
        );
        if !devices.mouse.is_empty() {
            ensure!(
                config.bindings.iter().any(|b| b.button.mouse()),
                "请先绑定鼠标按键并保存"
            );
        }
        if !devices.pad.is_empty() {
            ensure!(
                config.sticks != [Mode::Off; 2]
                    || config.layers.values().any(|l| l.sticks.is_some())
                    || config.bindings.iter().any(|b| !b.button.mouse()),
                "请先设置手柄按键或摇杆"
            );
        }
        let (stop, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let shared = status.clone();
        let handle = thread::spawn(move || {
            let mut io = platform::Driver::open(&devices, &config)?;
            let mut engine = Engine {
                config,
                ..Default::default()
            };
            let mut last = Instant::now();
            let mut emitted = SentKeys::default();
            let result = (|| -> Result<()> {
                while matches!(
                    rx.recv_timeout(Duration::from_millis(6)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    io.read(&mut engine)?;
                    let now = Instant::now();
                    engine.motion((now - last).as_secs_f32());
                    last = now;
                    for action in engine.windows.drain(..) {
                        // Let the UI thread handle the confirmation without blocking input.
                        let _ = std::process::Command::new(std::env::current_exe()?)
                            .args(["window-device", &action])
                            .env_remove("TAPFOLD_GIST_TOKEN")
                            .spawn()
                            .map(|mut child| thread::spawn(move || child.wait()));
                    }
                    for e in engine.queue.drain(..) {
                        io.send(e)?;
                        emitted.record(e);
                    }
                    shared.lock().unwrap().clone_from(&engine.status);
                }
                Ok(())
            })();
            // Release only confirmed outputs, including a partial chord on transport failure.
            for e in emitted.releases() {
                let _ = io.send(e);
            }
            result
        });
        Ok(Self {
            stop,
            handle: Some(handle),
            status,
        })
    }
    pub fn finished(&mut self) -> Option<Result<()>> {
        if !self.handle.as_ref()?.is_finished() {
            return None;
        }
        Some(
            self.handle
                .take()?
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("设备映射运行异常"))),
        )
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{Button::*, Key::Code};
    const CTRL: Key = Code(29, 17);
    const WIN: Key = Code(125, 91);
    #[test]
    fn gamepad_sends_single_keys_on_base_and_held_layers() {
        for (name, code) in [
            ("Enter", Code(28, 13)),
            ("Delete", Code(111, 46)),
            ("Home", Code(102, 36)),
        ] {
            for tap in [true, false] {
                for prefix in [None, Some(RB)] {
                    let mut e = Engine::default();
                    crate::controls::set_mapping(&mut e.config, A, prefix, name, tap);
                    e.config.validate().unwrap();
                    if let Some(button) = prefix {
                        e.button(button, true);
                    }
                    e.button(A, true);
                    e.button(A, true);
                    assert_eq!(e.queue.len(), if tap { 2 } else { 1 });
                    if let Some(button) = prefix {
                        e.button(button, false);
                    }
                    e.button(A, false);
                    assert_eq!(e.queue, [Event::Key(code, true), Event::Key(code, false)]);
                }
            }
        }
    }
    #[test]
    fn window_action_fires_once_without_synthesizing_a_key() {
        let mut e = Engine::default();
        e.config.bindings.push(Binding {
            button: A,
            prefix: None,
            output: crate::windows::ADD.into(),
            tap: true,
        });
        e.button(A, true);
        e.button(A, true);
        e.button(A, false);
        assert_eq!(e.windows, [crate::windows::ADD]);
        assert!(e.queue.is_empty());
    }
    fn starter() -> Engine {
        let mut e = Engine::default();
        e.config.starter();
        e.config.validate().unwrap();
        e
    }
    #[test]
    fn wechat_hold_is_not_a_tap_and_releases_in_reverse() {
        let mut e = starter();
        e.button(RT, true);
        e.button(RT, true);
        assert_eq!(e.queue, [Event::Key(CTRL, true), Event::Key(WIN, true)]);
        e.queue.clear();
        for _ in 0..100 {
            e.motion(0.01);
        }
        assert!(e.queue.is_empty());
        e.button(RT, false);
        e.button(RT, false);
        assert_eq!(e.queue, [Event::Key(WIN, false), Event::Key(CTRL, false)]);
    }
    #[test]
    fn simultaneous_mouse_and_gamepad_keep_shared_modifiers_held() {
        let mut e = starter();
        e.config.bindings.push(Binding {
            button: Side,
            prefix: None,
            tap: false,
            output: "Ctrl+Shift".into(),
        });
        e.button(RT, true);
        e.button(Side, true);
        e.button(RT, false);
        assert_eq!(
            e.queue,
            [
                Event::Key(CTRL, true),
                Event::Key(WIN, true),
                Event::Key(Code(42, 16), true),
                Event::Key(WIN, false)
            ]
        );
        let mut emitted = SentKeys::default();
        for event in e.queue.drain(..) {
            emitted.record(event);
        }
        e.queue.extend(emitted.releases());
        assert_eq!(
            e.queue,
            [Event::Key(Code(42, 16), false), Event::Key(CTRL, false)]
        );
    }
    #[test]
    fn prefix_consumes_single_action_and_cancels_hold_when_released() {
        let mut e = starter();
        e.config.bindings.push(Binding {
            button: RB,
            prefix: None,
            tap: true,
            output: "Space".into(),
        });
        let pair = e
            .config
            .bindings
            .iter_mut()
            .find(|b| b.prefix == Some(RB) && b.button == X)
            .unwrap();
        pair.tap = false;
        e.config.validate().unwrap();
        e.button(RB, true);
        e.button(X, true);
        assert_eq!(
            e.queue,
            [Event::Key(CTRL, true), Event::Key(Code(44, 90), true)]
        );
        e.queue.clear();
        e.button(RB, false);
        e.button(X, false);
        assert_eq!(
            e.queue,
            [Event::Key(Code(44, 90), false), Event::Key(CTRL, false)]
        );
        e.queue.clear();
        e.button(RB, true);
        e.button(RB, false);
        assert_eq!(
            e.queue,
            [
                Event::Key(Code(57, 32), true),
                Event::Key(Code(57, 32), false)
            ]
        );
    }
    #[test]
    fn radial_deadzone_curve_precision_and_scroll() {
        let mut e = starter();
        e.axis(0, 0.10);
        e.axis(1, 0.10);
        e.motion(0.01);
        assert!(e.queue.is_empty());
        e.axis(1, 0.);
        e.axis(0, 1.);
        e.motion(0.01);
        e.button(LB, true);
        e.motion(0.01);
        e.button(LB, false);
        assert_eq!(e.queue, [Event::Motion(10, 0), Event::Motion(2, 0)]);
        e.queue.clear();
        e.axis(0, 0.2);
        for _ in 0..100 {
            e.motion(0.01);
        }
        assert!(!e.queue.is_empty(), "fractional movement must accumulate");
        e.queue.clear();
        e.axis(0, 0.);
        e.axis(3, 1.);
        for _ in 0..9 {
            e.motion(0.01);
        }
        assert_eq!(e.queue, [Event::Scroll(0, -1)]);
    }
    #[test]
    fn stick_layer_returns_to_pointer_on_release() {
        let mut e = starter();
        e.config.layers.insert(
            RB,
            crate::controls::DeviceLayer {
                name: "阅读".into(),
                sticks: Some([Mode::Scroll, Mode::Off]),
            },
        );
        e.config.scroll = 25;
        e.config.validate().unwrap();
        e.axis(0, 1.);
        e.button(RB, true);
        e.motion(0.04);
        e.button(RB, false);
        e.motion(0.04);
        assert_eq!(e.queue, [Event::Scroll(1, 0), Event::Motion(40, 0)]);
    }
    #[test]
    fn mouse_layer_consumes_tap_and_releases_chord() {
        let mut e = Engine::default();
        e.config.bindings = vec![
            Binding {
                button: Side,
                prefix: None,
                output: "Ctrl+C".into(),
                tap: true,
            },
            Binding {
                button: Middle,
                prefix: Some(Side),
                output: "Ctrl+Win".into(),
                tap: false,
            },
        ];
        e.config.validate().unwrap();
        e.button(Side, true);
        e.button(Middle, true);
        e.button(Side, false);
        e.button(Middle, false);
        assert_eq!(
            e.queue,
            [
                Event::Key(CTRL, true),
                Event::Key(WIN, true),
                Event::Key(WIN, false),
                Event::Key(CTRL, false)
            ]
        );
        e.queue.clear();
        e.button(Side, true);
        e.button(Side, false);
        assert_eq!(e.queue.len(), 4);
    }
    #[test]
    fn trigger_uses_hysteresis() {
        let mut e = starter();
        for value in [0., 0.5, 0.6, 0.47, 0.51, 0.4, 0.56, 0.2] {
            e.trigger(RT, value);
        }
        assert_eq!(
            e.queue,
            [
                Event::Key(CTRL, true),
                Event::Key(WIN, true),
                Event::Key(WIN, false),
                Event::Key(CTRL, false)
            ]
        );
    }
}
