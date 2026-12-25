use super::{Target, Window};
use crate::applications::{Recall, choose};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    process::Command,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HWND, LPARAM},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    System::Threading::{
        AttachThreadInput, GetCurrentThreadId, GetProcessTimes, OpenProcess,
        PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::WindowsAndMessaging::*,
};

fn process_image(hwnd: HWND) -> Option<(String, u32, FILETIME)> {
    // SAFETY: query-only process handle, closed before returning.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let [mut created, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
        let valid = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0
            && GetProcessTimes(process, &mut created, &mut exit, &mut kernel, &mut user) != 0;
        CloseHandle(process);
        if !valid {
            return None;
        }
        Some((
            String::from_utf16(&path[..len as usize]).ok()?,
            pid,
            created,
        ))
    }
}

// None means a transient focus change or an inaccessible desktop. No title is read.
pub fn fullscreen() -> Option<Vec<String>> {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow},
    };
    // SAFETY: Win32 validates the foreground HWND. All outputs are caller-owned.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        if hwnd == GetShellWindow()
            || hwnd == GetDesktopWindow()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
            || (IsZoomed(hwnd) != 0
                && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION)
        {
            return Some(vec![]);
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut rect = RECT::default();
        if monitor.is_null()
            || GetMonitorInfoW(monitor, &mut info) == 0
            || GetWindowRect(hwnd, &mut rect) == 0
        {
            return None;
        }
        let bounds = |r: RECT| [r.left, r.top, r.right, r.bottom];
        if !crate::fullscreen::covers(bounds(rect), bounds(info.rcMonitor)) {
            return Some(vec![]);
        }
        let name = process_image(hwnd).and_then(|(path, _, _)| {
            std::path::Path::new(&path)
                .file_name()?
                .to_str()
                .map(str::to_owned)
        });
        (GetForegroundWindow() == hwnd).then(|| vec![name.unwrap_or_default()])
    }
}

fn cloaked(hwnd: HWND) -> bool {
    let mut state = 0u32;
    // A cloaked window (e.g. on another virtual desktop) is still visible
    // according to IsWindowVisible, but cannot be activated on this desktop.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut state as *mut u32).cast(),
            size_of::<u32>() as u32,
        ) == 0
            && state != 0
    }
}

fn describe(hwnd: HWND, titles: bool) -> Option<Window> {
    // SAFETY: the OS validates HWNDs. Out pointers refer to local buffers.
    unsafe {
        if hwnd.is_null()
            || IsWindowVisible(hwnd) == 0
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
        {
            return None;
        }
        let (desktop, pid, created) = process_image(hwnd)?;
        let path = std::path::Path::new(&desktop);
        if !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
            || matches!(
                path.file_name()?.to_str()?.to_ascii_lowercase().as_str(),
                "applicationframehost.exe"
                    | "shellexperiencehost.exe"
                    | "startmenuexperiencehost.exe"
                    | "sihost.exe"
                    | "dwm.exe"
                    | "searchhost.exe"
                    | "systemsettings.exe"
            )
        {
            return None;
        }
        if hwnd == GetShellWindow() || hwnd == GetDesktopWindow() {
            return None;
        }
        let mut text = [0u16; 513];
        let n = if titles {
            GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32)
        } else {
            GetWindowTextLengthW(hwnd)
        };
        if n <= 0 && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION != WS_CAPTION {
            return None;
        }
        let title = if titles {
            String::from_utf16_lossy(&text[..n as usize])
        } else {
            String::new()
        };
        let id = format!(
            "{:x}:{pid:x}:{:x}{:08x}",
            hwnd as usize, created.dwHighDateTime, created.dwLowDateTime
        );
        Some(Window { id, desktop, title })
    }
}

fn enumerate() -> Result<Vec<HWND>> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: EnumWindows is synchronous and receives our exclusive Vec.
        unsafe {
            (*(data as *mut Vec<HWND>)).push(hwnd);
        }
        1
    }
    let mut handles = Vec::new();
    ensure!(
        unsafe { EnumWindows(Some(collect), &mut handles as *mut Vec<HWND> as LPARAM) } != 0,
        "无法读取窗口列表"
    );
    Ok(handles)
}
pub fn windows(focused: bool) -> Result<Vec<Window>> {
    if focused {
        return Ok(describe(unsafe { GetForegroundWindow() }, false)
            .into_iter()
            .collect());
    }
    Ok(enumerate()?
        .into_iter()
        .filter(|&h| !cloaked(h))
        .filter_map(|h| describe(h, true))
        .collect())
}

fn wait_for(mut done: impl FnMut() -> bool, attempts: usize) -> bool {
    for _ in 0..attempts {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    done()
}

fn is_front(hwnd: HWND) -> bool {
    unsafe { GetForegroundWindow() == hwnd && IsIconic(hwnd) == 0 }
}

// The foreground queue and stacking order can change separately. Finish
// raising before the next shortcut helper enumerates the windows.
fn finish_raise(hwnd: HWND, attempts: usize) -> bool {
    if !wait_for(|| is_front(hwnd), attempts) {
        return false;
    }
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
        SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            0,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            100,
            std::ptr::null_mut(),
        );
    }
    is_front(hwnd)
}

// SetForegroundWindow may return before the target's input queue has
// processed activation. Check the actual foreground, not just its return code.
fn raise(hwnd: HWND, original: HWND) -> Result<()> {
    // SAFETY: Win32 owns and validates the HWNDs. No application data is sent
    // to the target. The temporary queue attachment is detached before waiting.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindowAsync(hwnd, SW_RESTORE);
            ensure!(
                wait_for(|| IsIconic(hwnd) == 0, 30),
                "窗口未能从最小化恢复，请检查应用是否响应"
            );
        }
        let popup = GetLastActivePopup(hwnd);
        let target = if !popup.is_null()
            && popup != hwnd
            && IsWindowVisible(popup) != 0
            && GetAncestor(popup, GA_ROOTOWNER) == hwnd
            && !cloaked(popup)
        {
            popup
        } else {
            hwnd
        };
        if is_front(target) && finish_raise(target, 0) {
            return Ok(());
        }
        ensure!(
            IsWindow(target) != 0 && IsHungAppWindow(target) == 0,
            "目标窗口已关闭或没有响应"
        );
        SetForegroundWindow(target);
        if finish_raise(target, 8) {
            return Ok(());
        }

        let foreground = GetForegroundWindow();
        if !foreground.is_null()
            && (foreground == original || foreground == hwnd)
            && IsHungAppWindow(foreground) == 0
            && IsWindow(target) != 0
        {
            let other = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
            let this = GetCurrentThreadId();
            // A shortcut helper need not have created a message queue yet.
            let mut msg = MSG::default();
            PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
            if other != 0 && other != this && AttachThreadInput(this, other, 1) != 0 {
                SetForegroundWindow(target);
                AttachThreadInput(this, other, 0);
            } else {
                SetForegroundWindow(target);
            }
            if finish_raise(target, 12) {
                return Ok(());
            }
        }
        FlashWindowEx(&FLASHWINFO {
            cbSize: size_of::<FLASHWINFO>() as u32,
            hwnd,
            dwFlags: FLASHW_TRAY,
            uCount: 3,
            dwTimeout: 0,
        });
        anyhow::bail!("Windows 未允许切换前台，请检查目标窗口和权限。未重复启动应用")
    }
}

fn path_key(path: &str) -> String {
    path.strip_prefix(r"\\?\")
        .unwrap_or(path)
        .replace('/', r"\")
        .to_lowercase()
}

fn recall(t: &Target) -> Result<bool> {
    let foreground = unsafe { GetForegroundWindow() };
    let mut order = Vec::new();
    let mut pinned = None;
    let mut found = false;
    let mut candidates = std::collections::HashMap::new();
    let path = path_key(&t.desktop);
    for hwnd in enumerate()? {
        let Some(w) = describe(hwnd, false) else {
            continue;
        };
        if path_key(&w.desktop) != path {
            continue;
        }
        found = true;
        if cloaked(hwnd)
            || (!t.title.is_empty()
                && !describe(hwnd, true)
                    .is_some_and(|matched| matched.id == w.id && matched.title.contains(&t.title)))
        {
            continue;
        }
        if w.id == t.window {
            pinned = Some(hwnd);
        }
        candidates.insert(hwnd, w.id);
        order.push(hwnd);
    }
    // A modal dialog and its owner count as one application window. Never
    // collapse a separately pinned dialog or a taskbar window into the owner.
    let owner_of = |h| unsafe { GetAncestor(h, GA_ROOTOWNER) };
    order.retain(|&h| {
        let owner = owner_of(h);
        h == owner
            || Some(h) == pinned
            || !candidates.contains_key(&owner)
            || unsafe { GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW != 0 }
    });
    let active = if order.contains(&foreground) {
        foreground
    } else {
        owner_of(foreground)
    };
    let current = (!active.is_null() && unsafe { IsIconic(active) == 0 }).then_some(active);
    let Some(action) = choose(&order, current, pinned, t.mode) else {
        ensure!(
            !found,
            "应用已打开，但没有可用的匹配窗口。请检查虚拟桌面或标题条件"
        );
        return Ok(false);
    };
    let hwnd = match action {
        Recall::Keep => return Ok(true),
        Recall::Minimize(h) | Recall::Raise(h) => h,
    };
    ensure!(
        describe(hwnd, false).is_some_and(|w| w.id == candidates[&hwnd]),
        "窗口已关闭，请再试一次"
    );
    if matches!(action, Recall::Minimize(_)) {
        unsafe {
            ShowWindowAsync(hwnd, SW_MINIMIZE);
        }
        ensure!(
            wait_for(|| unsafe { IsIconic(hwnd) != 0 }, 25),
            "窗口未允许最小化"
        );
    } else {
        raise(hwnd, foreground)?;
    }
    Ok(true)
}

pub fn activate(t: &Target) -> Result<()> {
    // Separate helper processes may run before the first window appears.
    let mut hash = DefaultHasher::new();
    path_key(&t.desktop).hash(&mut hash);
    let path = crate::profile::root()?.join(format!("launch-{:x}.lock", hash.finish()));
    let mut guard = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    guard.lock()?;
    if recall(t)? {
        guard.set_len(0)?;
        return Ok(());
    }
    let meta = guard.metadata()?;
    if meta.len() > 0
        && meta
            .modified()?
            .elapsed()
            .is_ok_and(|d| d < Duration::from_secs(30))
    {
        return Ok(());
    }
    // A captured local executable only, never interpolate a title or run a shell.
    let child = Command::new(&t.desktop)
        .env_remove("TAPFOLD_GIST_TOKEN")
        .env_remove("TAPFOLD_RESTART")
        .spawn()
        .context("应用启动失败")?;
    // Where the shell permits it, pass foreground activation to this new
    // process only. Cold starts must not poll or steal focus seconds later.
    unsafe {
        AllowSetForegroundWindow(child.id());
    }
    use std::io::Write;
    guard.write_all(b"1")?;
    Ok(())
}

pub fn icon(path: &str) -> Option<cpui::Bitmap> {
    use windows_sys::Win32::{
        Graphics::Gdi::*,
        UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGetFileInfoW},
    };
    if path.is_empty() || !std::path::Path::new(path).is_file() {
        return None;
    }
    let path = path.encode_utf16().chain([0]).collect::<Vec<_>>();
    // SAFETY: request a shell icon, extract a fixed-size top-down 32-bit copy,
    // then release all icon, bitmap and DC resources before returning.
    unsafe {
        let mut file = SHFILEINFOW::default();
        if SHGetFileInfoW(
            path.as_ptr(),
            0,
            &mut file,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON,
        ) == 0
        {
            return None;
        }
        let mut info = ICONINFO::default();
        let ok = GetIconInfo(file.hIcon, &mut info);
        DestroyIcon(file.hIcon);
        if ok == 0 {
            return None;
        }
        DeleteObject(info.hbmMask);
        if info.hbmColor.is_null() {
            return None;
        }
        let mut bmp = BITMAP::default();
        GetObjectW(
            info.hbmColor,
            size_of::<BITMAP>() as i32,
            (&mut bmp as *mut BITMAP).cast(),
        );
        let (w, h) = (bmp.bmWidth, bmp.bmHeight);
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
            DeleteObject(info.hbmColor);
            return None;
        }
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let lines = GetDIBits(
            dc,
            info.hbmColor,
            0,
            h as u32,
            pixels.as_mut_ptr().cast(),
            &mut bi,
            DIB_RGB_COLORS,
        );
        DeleteDC(dc);
        DeleteObject(info.hbmColor);
        if lines != h {
            return None;
        }
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        cpui::Bitmap::from_rgba(w as u32, h as u32, pixels)
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires an isolated Windows desktop with a foreground input queue"]
fn windows_recall_real_windows() -> Result<()> {
    use crate::applications::Mode;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;

    // A dedicated UI thread keeps pumping while a helper restores and focuses
    // the windows. Use only this test process. No real application is started.
    let (send, recv) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || unsafe {
        let class = "STATIC\0".encode_utf16().collect::<Vec<_>>();
        let mut handles = vec![];
        for index in 0..3 {
            let title = format!("Tapfold test {index}\0")
                .encode_utf16()
                .collect::<Vec<_>>();
            let h = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                20 + index * 40,
                30,
                280,
                140,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!h.is_null());
            handles.push(h as usize);
        }
        send.send((GetCurrentThreadId(), handles.clone())).unwrap();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
        for h in handles {
            DestroyWindow(h as HWND);
        }
    });
    let (tid, handles) = recv.recv_timeout(Duration::from_secs(5))?;
    let first = handles[0] as HWND;
    let w = describe(first, true).context("测试窗口不可用")?;
    let mut t = w.target();
    t.desktop = t.desktop.replace('\\', "/").to_uppercase();
    let result = (|| -> Result<()> {
        ensure!(recall(&t)? && is_front(first), "未能切换到指定窗口");
        t.set_behavior(Mode::Focus);
        ensure!(recall(&t)? && is_front(first), "仅唤起改变了前台窗口");
        t.set_behavior(Mode::Cycle);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..3 {
            ensure!(recall(&t)?, "没有匹配的窗口");
            seen.insert(unsafe { GetForegroundWindow() } as usize);
        }
        ensure!(seen.len() == 3 && is_front(first), "轮换未遍历全部窗口");
        t.set_behavior(Mode::Toggle);
        ensure!(recall(&t)? && unsafe { IsIconic(first) != 0 }, "未最小化");
        ensure!(
            recall(&w.target())? && is_front(first),
            "未恢复最小化的窗口"
        );
        t.title = "Tapfold test 1".into();
        t.mode = Mode::Focus;
        ensure!(recall(&t)? && is_front(handles[1] as HWND), "未匹配标题");
        let mut stale = w.target();
        stale.window = "0:0:0".into();
        ensure!(
            recall(&stale)? && is_front(handles[1] as HWND),
            "指定窗口失效时不应跳走"
        );
        t.title = "Tapfold missing".into();
        ensure!(recall(&t).is_err(), "标题不匹配时不应启动新进程");
        Ok(())
    })();
    unsafe {
        PostThreadMessageW(tid, WM_QUIT, 0, 0);
    }
    worker.join().unwrap();
    result
}
