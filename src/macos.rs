//! Native bridge. The event tap lives on its worker's run loop. No input
//! history or typed text leaves the worker.
use crate::{
    applications::Target,
    mac_keys::{self, Action, Layers},
    profile::State,
    windows::Window,
};
use anyhow::{Context, Result, ensure};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    path::Path,
    ptr::NonNull,
    sync::mpsc,
    thread,
    time::Instant,
};

type Handler = extern "C" fn(*mut c_void, u16, bool, bool, u32) -> bool;
unsafe extern "C" {
    fn tf_open(mouse: bool, callback: Handler, data: *mut c_void) -> *mut c_void;
    fn tf_tick(tap: *mut c_void, seconds: f64) -> bool;
    fn tf_close(tap: *mut c_void);
    fn tf_key(code: u16, down: bool, flags: u32);
    fn tf_pointer(kind: i32, x: i32, y: i32);
    fn tf_media(code: i32);
    fn tf_apps(focused: bool, full: bool) -> *mut c_char;
    fn tf_free(s: *mut c_char);
    fn tf_activate(path: *const c_char, mode: i32, title: *const c_char, id: *const c_char)
    -> bool;
    fn tf_icon(path: *const c_char, len: *mut usize) -> *mut u8;
    fn tf_pad(index: i32, axes: *mut f32) -> i32;
}
pub(crate) struct Tap(NonNull<c_void>);
impl Tap {
    // SAFETY: caller keeps data pinned on this thread until Tap drops.
    pub(crate) unsafe fn open(mouse: bool, callback: Handler, data: *mut c_void) -> Result<Self> {
        let port = unsafe { tf_open(mouse, callback, data) };
        Ok(Self(NonNull::new(port).context(
            "请在系统设置 → 隐私与安全性 → 辅助功能中允许 Tapfold，重新打开应用后再启用",
        )?))
    }
    pub fn tick(&self, seconds: f64) -> Result<()> {
        ensure!(
            unsafe { tf_tick(self.0.as_ptr(), seconds) },
            "系统已暂停映射，请重新启用"
        );
        Ok(())
    }
}
impl Drop for Tap {
    fn drop(&mut self) {
        unsafe { tf_close(self.0.as_ptr()) }
    }
}

pub fn key(code: u16, down: bool, flags: u32) {
    unsafe { tf_key(code, down, flags) }
}
pub fn pointer(kind: i32, x: i32, y: i32) {
    unsafe { tf_pointer(kind, x, y) }
}
pub fn pad(index: i32, values: &mut [f32; 6]) -> Option<u32> {
    u32::try_from(unsafe { tf_pad(index, values.as_mut_ptr()) }).ok()
}
pub fn check(_: &Path, state: &State) -> Result<()> {
    state.validate()
}

struct Keyboard {
    state: State,
    layers: Layers,
    stop: bool,
}
extern "C" fn input(data: *mut c_void, code: u16, down: bool, repeat: bool, flags: u32) -> bool {
    // This callback is invoked synchronously on the thread owning Keyboard.
    let kb = unsafe { &mut *data.cast::<Keyboard>() };
    let Some(&(name, _)) = mac_keys::KEYS.iter().find(|x| x.1 == code) else {
        return false;
    };
    match kb
        .layers
        .event(&kb.state.profile, name, down, repeat, flags, Instant::now())
    {
        Action::Pass => return false,
        Action::Consume => {}
        Action::Stop => kb.stop = true,
        Action::Emit(layer, value) => {
            if value == "local" || crate::windows::action(&value) {
                if !repeat {
                    let slot = format!("{}:{name}", kb.state.profile.trigger(layer));
                    let cmd = if value == "local" {
                        kb.state.commands.get(&slot).cloned()
                    } else {
                        crate::windows::reference(&value)
                            .and_then(|id| kb.state.favorites.get(id))
                            .map(|f| crate::applications::Local::App(f.target.clone()))
                    };
                    // Prompt via a separate process so the single-instance handoff
                    // reaches the running editor and window APIs run on the main thread.
                    if let Some(cmd) = cmd {
                        let _ =
                            thread::Builder::new().spawn(move || crate::backend::run_target(&cmd));
                    } else if value == crate::windows::ADD {
                        let _ = thread::Builder::new().spawn(crate::windows::prompt);
                    }
                }
            } else if let Some((code, mask)) = mac_keys::chord(&value) {
                let mask = if layer == crate::profile::BASE
                    && kb.state.profile.get(layer, name).is_empty()
                {
                    flags | mask
                } else {
                    mask
                };
                key(code, true, mask);
                key(code, false, mask);
            } else {
                match value.as_str() {
                    "mouse-left" => pointer(0, -14, 0),
                    "mouse-right" => pointer(0, 14, 0),
                    "mouse-up" => pointer(0, 0, -14),
                    "mouse-down" => pointer(0, 0, 14),
                    "scroll-up" => pointer(1, 0, 1),
                    "scroll-down" => pointer(1, 0, -1),
                    "scroll-left" => pointer(1, 1, 0),
                    "scroll-right" => pointer(1, -1, 0),
                    "click-left" | "click-right" => {
                        let n = if value == "click-left" { 2 } else { 3 };
                        pointer(n, 1, 0);
                        pointer(n, 0, 0);
                    }
                    "volu" | "vold" | "mute" | "pp" => unsafe {
                        tf_media(match value.as_str() {
                            "volu" => 0,
                            "vold" => 1,
                            "mute" => 7,
                            _ => 16,
                        })
                    },
                    _ => {}
                }
            }
        }
    }
    true
}
pub struct Engine {
    cancel: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<Result<()>>>,
}
impl Engine {
    pub fn start(root: &Path, p: &State, _: &str) -> Result<Self> {
        check(root, p)?;
        let mut kb = Box::new(Keyboard {
            state: p.clone(),
            layers: Default::default(),
            stop: false,
        });
        let (cancel, rx) = mpsc::channel();
        let (tx, ready) = mpsc::channel();
        let worker = thread::spawn(move || {
            let tap = match unsafe { Tap::open(false, input, (&raw mut *kb).cast()) } {
                Ok(t) => t,
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return Ok(());
                }
            };
            tx.send(Ok(()))?;
            while matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                tap.tick(0.01)?;
                ensure!(!kb.stop, "已紧急停止键盘映射");
            }
            Ok(())
        });
        ready.recv()??;
        Ok(Self {
            cancel,
            worker: Some(worker),
        })
    }
    pub fn poll(&mut self, _: &Path) -> Result<bool> {
        if self.worker.as_ref().is_some_and(|t| t.is_finished()) {
            self.worker
                .take()
                .unwrap()
                .join()
                .map_err(|_| anyhow::anyhow!("键盘服务异常退出"))??;
            anyhow::bail!("键盘映射已停止");
        }
        Ok(true)
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.cancel.send(());
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}

fn apps(focused: bool, full: bool) -> Result<Vec<Window>> {
    let ptr = NonNull::new(unsafe { tf_apps(focused, full) }).context("无法读取运行中的应用")?;
    let list =
        unsafe { serde_json::from_slice::<Vec<Window>>(CStr::from_ptr(ptr.as_ptr()).to_bytes()) };
    unsafe { tf_free(ptr.as_ptr()) };
    Ok(list?
        .into_iter()
        .filter(|w| mac_keys::app_path(&w.desktop))
        .collect())
}
pub fn windows(focused: bool) -> Result<Vec<Window>> {
    apps(focused, false)
}
pub fn fullscreen() -> Option<Vec<String>> {
    Some(
        apps(true, true)
            .ok()?
            .iter()
            .map(|w| crate::windows::label(&w.target()).to_owned())
            .collect(),
    )
}
pub fn activate(t: &Target) -> Result<()> {
    ensure!(mac_keys::app_path(&t.desktop), "无效的本机应用");
    let path = CString::new(t.desktop.as_str())?;
    let title = CString::new(t.title.as_str())?;
    let id = CString::new(t.window.as_str())?;
    let mode = match t.mode {
        crate::applications::Mode::Focus => 0,
        crate::applications::Mode::Toggle => 1,
        crate::applications::Mode::Cycle => 2,
    };
    ensure!(
        unsafe { tf_activate(path.as_ptr(), mode, title.as_ptr(), id.as_ptr()) },
        "无法唤起应用，请检查关联和辅助功能权限"
    );
    Ok(())
}
pub fn icon(path: &str) -> Option<cpui::Bitmap> {
    if !mac_keys::app_path(path) {
        return None;
    }
    let path = CString::new(path).ok()?;
    let mut len = 0;
    let ptr = NonNull::new(unsafe { tf_icon(path.as_ptr(), &mut len) })?;
    let bitmap =
        cpui::Bitmap::from_png(unsafe { std::slice::from_raw_parts(ptr.as_ptr(), len) }).ok();
    unsafe { tf_free(ptr.as_ptr().cast()) };
    bitmap
}
