use super::{
    Button::{self, *},
    Controls, Devices, Key,
    engine::{Engine, Event},
};
use crate::{
    mac_keys,
    macos::{self, Tap},
};
use anyhow::{Context, Result};
use std::ffi::c_void;

pub fn list(mouse: bool) -> Vec<(String, String)> {
    if mouse {
        return vec![("system".into(), "系统鼠标 · 所有设备".into())];
    }
    (0..4)
        .filter(|&n| macos::pad(n, &mut [0.; 6]).is_some())
        .map(|n| (n.to_string(), format!("手柄 {}", n + 1)))
        .collect()
}

struct Filter {
    mapped: [bool; 3],
    events: Vec<(Button, bool)>,
}
extern "C" fn mouse(data: *mut c_void, button: u16, down: bool, _: bool, _: u32) -> bool {
    if !(2..=4).contains(&button) {
        return false;
    }
    // SAFETY: tap owns a pointer to Driver.filter until the tap is dropped.
    let filter = unsafe { &mut *data.cast::<Filter>() };
    let i = button as usize - 2;
    if !filter.mapped[i] {
        return false;
    }
    filter.events.push(([Middle, Side, Extra][i], down));
    true
}

pub struct Driver {
    tap: Option<Tap>,
    filter: Box<Filter>,
    slot: Option<i32>,
    flags: u32,
}
impl Driver {
    pub fn open(dev: &Devices, c: &Controls) -> Result<Self> {
        let mut filter = Box::new(Filter {
            mapped: [Middle, Side, Extra].map(|b| c.uses(b)),
            events: vec![],
        });
        let tap = if dev.mouse.is_empty() {
            None
        } else {
            Some(unsafe { Tap::open(true, mouse, (&raw mut *filter).cast())? })
        };
        let slot = if dev.pad.is_empty() {
            None
        } else {
            Some(dev.pad.parse()?)
        };
        Ok(Self {
            tap,
            filter,
            slot,
            flags: 0,
        })
    }
    pub fn read(&mut self, engine: &mut Engine) -> Result<()> {
        if let Some(t) = &self.tap {
            t.tick(0.)?;
            for (b, d) in self.filter.events.drain(..) {
                engine.button(b, d);
            }
        }
        if let Some(slot) = self.slot {
            let mut values = [0.; 6];
            let mask = macos::pad(slot, &mut values).context("手柄已断开")?;
            for (i, b) in [
                LB, RB, A, B, X, Y, Up, Down, Left, Right, L3, R3, Start, Back,
            ]
            .into_iter()
            .enumerate()
            {
                engine.button(b, mask & (1 << i) != 0);
            }
            engine.trigger(LT, values[4]);
            engine.trigger(RT, values[5]);
            for (i, v) in values[..4].iter().enumerate() {
                engine.axis(i, *v);
            }
        }
        Ok(())
    }
    pub fn send(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Motion(x, y) => macos::pointer(0, x, y),
            Event::Scroll(x, y) => macos::pointer(1, x, y),
            Event::Key(Key::Mouse(left), down) => {
                macos::pointer(if left { 2 } else { 3 }, down as i32, 0)
            }
            Event::Key(Key::Code(n, _), down) => {
                let k = crate::capture::linux_key(n).context("未识别的按键")?;
                let code = mac_keys::code(k).context("此键在 macOS 不可用")?;
                let m = mac_keys::modifier(k);
                if down {
                    self.flags |= m;
                } else {
                    self.flags &= !m;
                }
                macos::key(code, down, self.flags);
            }
        }
        Ok(())
    }
}
