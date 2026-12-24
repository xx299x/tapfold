use super::{Target, Window};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    process::Command,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HWND, LPARAM},
    System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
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
        if hwnd == GetShellWindow() {
            return None;
        }
        let mut text = [0u16; 513];
        let n = if titles {
            GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32)
        } else {
            GetWindowTextLengthW(hwnd)
        };
        if n <= 0 {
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
        .filter_map(|h| describe(h, true))
        .collect())
}

pub fn activate(t: &Target) -> Result<()> {
    // Separate helper processes may run before the first window appears.
    let mut hash = DefaultHasher::new();
    t.desktop.to_lowercase().hash(&mut hash);
    let path = crate::profile::root()?.join(format!("launch-{:x}.lock", hash.finish()));
    let mut guard = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    guard.lock()?;
    let mut candidate = None;
    for hwnd in enumerate()? {
        if let Some(w) = describe(hwnd, false)
            && w.desktop.eq_ignore_ascii_case(&t.desktop)
        {
            candidate.get_or_insert((hwnd, w.id.clone()));
            if w.id == t.window {
                candidate = Some((hwnd, w.id));
                break;
            }
        }
    }
    if let Some((hwnd, id)) = candidate {
        ensure!(
            describe(hwnd, false).is_some_and(|w| w.id == id),
            "窗口已关闭，请再试一次"
        );
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindowAsync(hwnd, SW_RESTORE);
            }
            ensure!(
                GetForegroundWindow() == hwnd || SetForegroundWindow(hwnd) != 0,
                "系统未允许切换到该窗口"
            );
        }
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
    Command::new(&t.desktop)
        .env_remove("TAPFOLD_GIST_TOKEN")
        .env_remove("TAPFOLD_RESTART")
        .spawn()
        .context("应用启动失败")?;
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
