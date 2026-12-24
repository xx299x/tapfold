use super::{
    Button::{self, *},
    Controls, Devices, Key,
    engine::{Engine, Event},
};
use anyhow::{Context, Result, ensure};
use std::{cell::RefCell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::{KeyboardAndMouse::*, XboxController::*},
        WindowsAndMessaging::*,
    },
};

fn state(slot: u32) -> Option<XINPUT_GAMEPAD> {
    let mut value = XINPUT_STATE::default();
    // SAFETY: XInput writes to the caller-owned state structure.
    (unsafe { XInputGetState(slot, &mut value) } == 0).then_some(value.Gamepad)
}
pub fn list(mouse: bool) -> Vec<(String, String)> {
    if mouse {
        return vec![("system".into(), "系统鼠标 · 所有设备".into())];
    }
    (0..4)
        .filter(|&i| state(i).is_some())
        .map(|i| (i.to_string(), format!("XInput 手柄 {}", i + 1)))
        .collect()
}

// WH_MOUSE_LL dispatches on this worker's message loop. Only mapped side/middle
// buttons are consumed. No pointer coordinates or keyboard events are retained.
#[derive(Default)]
struct Filter {
    allowed: [bool; 3],
    events: Vec<(Button, bool)>,
}
thread_local! {static FILTER:RefCell<Filter>=RefCell::default();}
unsafe extern "system" fn callback(code: i32, msg: WPARAM, param: LPARAM) -> LRESULT {
    if code == 0 && param != 0 {
        // SAFETY: for HC_ACTION the system supplies a live MSLLHOOKSTRUCT.
        let mouse = unsafe { &*(param as *const MSLLHOOKSTRUCT) };
        let message = msg as u32;
        let event = match message {
            WM_MBUTTONDOWN | WM_MBUTTONUP => Some((0, Middle, message == WM_MBUTTONDOWN)),
            WM_XBUTTONDOWN | WM_XBUTTONUP => match mouse.mouseData >> 16 {
                1 => Some((1, Side, message == WM_XBUTTONDOWN)),
                2 => Some((2, Extra, message == WM_XBUTTONDOWN)),
                _ => None,
            },
            _ => None,
        };
        if mouse.flags & LLMHF_INJECTED == 0
            && let Some((index, b, down)) = event
        {
            let consumed = FILTER.with(|f| {
                let mut f = f.borrow_mut();
                if !f.allowed[index] {
                    return false;
                }
                f.events.push((b, down));
                true
            });
            if consumed {
                return 1;
            }
        }
    }
    // SAFETY: pass the original callback parameters without modification.
    unsafe { CallNextHookEx(null_mut(), code, msg, param) }
}

pub struct Driver {
    slot: Option<u32>,
    hook: HHOOK,
}
impl Driver {
    pub fn open(devices: &Devices, config: &Controls) -> Result<Self> {
        let slot = if devices.pad.is_empty() {
            None
        } else {
            let slot = devices.pad.parse::<u32>()?;
            ensure!(
                slot < 4 && state(slot).is_some(),
                "请选择已连接的 XInput 手柄"
            );
            Some(slot)
        };
        let mut hook = null_mut();
        if !devices.mouse.is_empty() {
            FILTER.with(|f| f.borrow_mut().allowed = [Middle, Side, Extra].map(|b| config.uses(b)));
            // SAFETY: callback lives for this executable's lifetime, and is removed in Drop.
            hook = unsafe {
                SetWindowsHookExW(WH_MOUSE_LL, Some(callback), GetModuleHandleW(null_mut()), 0)
            };
            ensure!(!hook.is_null(), "鼠标按键监听启动失败");
        }
        Ok(Self { slot, hook })
    }
    pub fn read(&mut self, engine: &mut Engine) -> Result<()> {
        if !self.hook.is_null() {
            let mut msg = MSG::default();
            // SAFETY: valid local buffer, scoped to this worker's own message queue.
            unsafe {
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
            }
            FILTER.with(|f| {
                for (b, down) in f.borrow_mut().events.drain(..) {
                    engine.button(b, down);
                }
            });
        }
        if let Some(slot) = self.slot {
            let p = state(slot).context("手柄已断开")?;
            for (mask, b) in [
                (XINPUT_GAMEPAD_LEFT_SHOULDER, LB),
                (XINPUT_GAMEPAD_RIGHT_SHOULDER, RB),
                (XINPUT_GAMEPAD_A, A),
                (XINPUT_GAMEPAD_B, B),
                (XINPUT_GAMEPAD_X, X),
                (XINPUT_GAMEPAD_Y, Y),
                (XINPUT_GAMEPAD_DPAD_UP, Up),
                (XINPUT_GAMEPAD_DPAD_DOWN, Down),
                (XINPUT_GAMEPAD_DPAD_LEFT, Left),
                (XINPUT_GAMEPAD_DPAD_RIGHT, Right),
                (XINPUT_GAMEPAD_LEFT_THUMB, L3),
                (XINPUT_GAMEPAD_RIGHT_THUMB, R3),
                (XINPUT_GAMEPAD_START, Start),
                (XINPUT_GAMEPAD_BACK, Back),
            ] {
                engine.button(b, p.wButtons & mask != 0);
            }
            engine.trigger(LT, f32::from(p.bLeftTrigger) / 255.);
            engine.trigger(RT, f32::from(p.bRightTrigger) / 255.);
            for (i, n) in [p.sThumbLX, p.sThumbLY, p.sThumbRX, p.sThumbRY]
                .into_iter()
                .enumerate()
            {
                engine.axis(i, n as f32 / if i % 2 == 0 { 32767. } else { -32767. });
            }
        }
        Ok(())
    }
    pub fn send(&mut self, event: Event) -> Result<()> {
        fn mouse(flags: u32, dx: i32, dy: i32, data: i32) -> INPUT {
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx,
                        dy,
                        mouseData: data as u32,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            }
        }
        fn send(input: INPUT) -> Result<()> {
            // SAFETY: INPUT's union member matches r#type; one valid element is supplied.
            ensure!(
                unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } == 1,
                "Windows 拒绝模拟输入，请检查目标窗口权限"
            );
            Ok(())
        }
        match event {
            Event::Key(Key::Code(_, vk), down) => {
                let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
                if matches!(vk, 33..=40 | 45 | 46 | 91) {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                send(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: vk,
                            dwFlags: flags,
                            ..Default::default()
                        },
                    },
                })?;
            }
            Event::Key(Key::Mouse(left), down) => send(mouse(
                match (left, down) {
                    (true, true) => MOUSEEVENTF_LEFTDOWN,
                    (true, false) => MOUSEEVENTF_LEFTUP,
                    (false, true) => MOUSEEVENTF_RIGHTDOWN,
                    (false, false) => MOUSEEVENTF_RIGHTUP,
                },
                0,
                0,
                0,
            ))?,
            Event::Motion(x, y) => send(mouse(MOUSEEVENTF_MOVE, x, y, 0))?,
            Event::Scroll(x, y) => {
                if x != 0 {
                    send(mouse(MOUSEEVENTF_HWHEEL, 0, 0, x * 120))?;
                }
                if y != 0 {
                    send(mouse(MOUSEEVENTF_WHEEL, 0, 0, y * 120))?;
                }
            }
        }
        Ok(())
    }
}
impl Drop for Driver {
    fn drop(&mut self) {
        // SAFETY: hook is owned by this driver and is unregistered once.
        if !self.hook.is_null() {
            unsafe {
                UnhookWindowsHookEx(self.hook);
            }
        }
    }
}
