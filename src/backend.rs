#[cfg(target_os = "macos")]
pub use crate::macos::{Engine, check};
#[cfg(not(target_os = "macos"))]
use crate::profile::{BASE, MODIFIERS, combo_title, output};
use crate::profile::{COMBOS, State};
#[cfg(not(target_os = "macos"))]
use anyhow::bail;
use anyhow::{Context, Result, ensure};
use std::process::{Command, Stdio};
#[cfg(not(target_os = "macos"))]
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Child,
    time::{Duration, Instant},
};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const BIN: &[u8] = include_bytes!("../vendor/kanata/linux-x86_64/kanata");
#[cfg(all(windows, target_arch = "x86_64"))]
const BIN: &[u8] = include_bytes!("../vendor/kanata/windows-x86_64/kanata.exe");

#[cfg(not(target_os = "macos"))]
fn binary(root: &Path) -> Result<PathBuf> {
    let dir = root.join("bin").join("1.11.0");
    fs::create_dir_all(&dir)?;
    let path = dir.join(if cfg!(windows) {
        "kanata.exe"
    } else {
        "kanata"
    });
    if fs::read(&path).as_deref().ok() != Some(BIN) {
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        file.write_all(BIN)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.as_file()
                .set_permissions(fs::Permissions::from_mode(0o700))?;
        }
        file.persist(&path)?;
    }
    Ok(path)
}

#[cfg(target_os = "linux")]
#[derive(Debug, PartialEq, Eq)]
struct Keyboard {
    id: String,
    title: String,
    event: String,
}

#[cfg(target_os = "linux")]
fn physical_keyboard(
    title: &str,
    keys: &str,
    physical: bool,
    bluetooth: bool,
    seat: &str,
    current: &str,
) -> bool {
    let low = keys
        .split_whitespace()
        .last()
        .and_then(|x| u64::from_str_radix(x, 16).ok())
        .unwrap_or_default();
    // Q, A, Z, Enter and Space distinguish a typing keyboard from remote controls.
    let required = (1 << 16) | (1 << 30) | (1 << 44) | (1 << 28) | (1 << 57);
    let lower = title.to_lowercase();
    (physical || bluetooth)
        && seat == current
        && low & required == required
        && ![
            "consumer control",
            "system control",
            "tapfold",
            "kanata",
            "virtual keyboard",
        ]
        .iter()
        .any(|part| lower.contains(part))
}

#[cfg(target_os = "linux")]
fn keyboards() -> Vec<Keyboard> {
    let current = std::env::var("XDG_SEAT").unwrap_or_else(|_| "seat0".into());
    let mut result = Vec::new();
    for entry in fs::read_dir("/sys/class/input")
        .into_iter()
        .flatten()
        .flatten()
    {
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name
            .strip_prefix("event")
            .is_none_or(|n| n.parse::<u32>().is_err())
        {
            continue;
        }
        let read = |file: &str| {
            fs::read_to_string(path.join(file))
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let number = read("dev");
        let Ok(info) = fs::read_to_string(format!("/run/udev/data/c{number}")) else {
            continue;
        };
        let property = |key: &str| info.lines().find_map(|line| line.strip_prefix(key));
        let seat = property("E:ID_SEAT=").unwrap_or("seat0");
        if property("E:ID_INPUT_KEYBOARD=") != Some("1") {
            continue;
        }
        let Ok(device) = path.join("device").canonicalize() else {
            continue;
        };
        let title = read("device/name");
        let keys = read("device/capabilities/key");
        if !physical_keyboard(
            &title,
            &keys,
            !device.starts_with("/sys/devices/virtual"),
            read("device/id/bustype") == "0005",
            seat,
            &current,
        ) {
            continue;
        }
        let event = format!("/dev/input/{name}");
        if !Path::new(&event).exists() {
            continue;
        }
        let id = info
            .lines()
            .filter_map(|l| l.strip_prefix("S:input/"))
            .filter(|s| s.ends_with("-event-kbd"))
            .map(|s| format!("/dev/input/{s}"))
            .filter(|p| fs::canonicalize(p).is_ok_and(|real| real == Path::new(&event)))
            .min()
            .unwrap_or_else(|| {
                format!("{}|{}|{}", title, read("device/uniq"), read("device/phys"))
            });
        result.push(Keyboard {
            id,
            title: format!("{title} · {name}"),
            event,
        });
    }
    result.sort_by(|a, b| a.id.cmp(&b.id));
    result
}

#[cfg(target_os = "linux")]
pub fn devices() -> Vec<(String, String)> {
    let found = keyboards();
    let mut options = vec![(
        "auto".into(),
        format!("自动识别 · 当前 {} 把键盘", found.len()),
    )];
    options.extend(found.into_iter().map(|k| (k.id, k.title)));
    options
}

#[cfg(target_os = "linux")]
fn select(found: Vec<Keyboard>, choice: &str) -> Result<Vec<String>> {
    let paths: Vec<_> = found
        .into_iter()
        .filter(|k| choice == "auto" || k.id == choice)
        .map(|k| k.event)
        .collect();
    ensure!(
        !paths.is_empty(),
        if choice == "auto" {
            "暂未检测到实体键盘，连接键盘后请重试"
        } else {
            "原键盘未连接。请在「设置」切换为自动识别"
        }
    );
    Ok(paths)
}

#[cfg(target_os = "linux")]
pub fn capture_devices(choice: &str) -> Result<Vec<evdev::Device>> {
    select(keyboards(), choice)?
        .into_iter()
        .map(|path| {
            let device = evdev::Device::from_fd(fs::File::open(path)?.into())?;
            device.set_nonblocking(true)?;
            Ok(device)
        })
        .collect()
}

#[cfg(target_os = "linux")]
pub fn needs_access(choice: &str) -> Result<Option<Vec<String>>> {
    ensure!(!other_running(), "已有 Kanata 实例，请先暂停其他键盘服务");
    let paths = select(keyboards(), choice)?;
    let ok = paths.iter().all(|p| fs::File::open(p).is_ok())
        && fs::OpenOptions::new()
            .write(true)
            .open("/dev/uinput")
            .is_ok();
    Ok((!ok).then_some(paths))
}

#[cfg(target_os = "linux")]
pub fn grant(choice: &str, paths: &[String]) -> Result<()> {
    ensure!(
        select(keyboards(), choice)? == paths,
        "键盘连接已变化，请重新启用"
    );
    // SAFETY: getuid has no arguments and cannot fail.
    let uid = unsafe { libc::getuid() };
    let status = Command::new("/usr/bin/pkexec")
        .args(["/usr/bin/setfacl", "-m", &format!("u:{uid}:rw"), "--"])
        .args(paths)
        .arg("/dev/uinput")
        .status()?;
    ensure!(
        status.success(),
        "授权已取消或失败，请检查 acl、pkexec 和 uinput"
    );
    ensure!(needs_access(choice)?.is_none(), "设备访问权限不足，请重试");
    Ok(())
}

#[cfg(target_os = "linux")]
fn keyboard_list(paths: &[String]) -> String {
    format!("({})", paths.join(" "))
}
#[cfg(not(target_os = "macos"))]
fn render(state: &State, event: Option<&str>) -> Result<String> {
    state.validate()?;
    let p = &state.profile;
    let mut keys = std::collections::BTreeSet::new();
    for i in 0..p.count() {
        if i != BASE && combo_title(p.trigger(i)).is_none() {
            keys.insert(p.trigger(i));
        }
        keys.extend(p.map(i).keys().map(String::as_str));
    }
    for (modifier, _, sides) in MODIFIERS {
        if p.layers.iter().any(|l| {
            l.trigger
                .split_once('+')
                .is_some_and(|(base, m)| !crate::profile::modifier(base) && m == modifier)
        }) {
            keys.extend(sides);
        }
    }
    let keys: Vec<_> = keys.into_iter().collect();
    let mut cfg = String::from("(defcfg process-unmapped-keys yes concurrent-tap-hold yes");
    if !state.commands.is_empty()
        || (0..p.count()).any(|i| p.map(i).values().any(|a| crate::windows::action(a)))
    {
        cfg.push_str(" danger-enable-cmd yes");
    }
    if let Some(path) = event {
        cfg.push_str(&format!(
            " linux-dev {path} linux-output-device-name Tapfold"
        ));
    }
    let layout = crate::config::Config::example();
    let local = |i, key: &str, operation: &str| -> Result<String> {
        let exe = std::env::current_exe()?;
        let exe = exe.to_str().context("程序路径不是 UTF-8")?;
        ensure!(
            !exe.contains(['"', '\n', '\r']) && !exe.contains("#|") && !exe.contains(";;"),
            "程序路径含有 Kanata 特殊字符"
        );
        let index = |s: &str| {
            layout
                .kanata
                .keys
                .iter()
                .position(|k| k == s)
                .unwrap_or_else(|| {
                    layout.kanata.keys.len()
                        + COMBOS.iter().position(|(t, _)| t == s).map_or(0, |n| n + 1)
                })
        };
        Ok(format!(
            r#"(cmd "{exe}" {operation} {} {})"#,
            index(p.trigger(i)),
            index(key)
        ))
    };
    let action = |i, key: &str| -> Result<String> {
        let value = p.get(i, key);
        if crate::windows::action(value) {
            return local(i, key, "window-key");
        }
        if value == "local"
            && state
                .commands
                .contains_key(&format!("{}:{key}", p.trigger(i)))
        {
            return local(i, key, "run-local");
        }
        output(value)
    };
    cfg.push_str(&format!(")\n(defsrc {})\n(deflayer base", keys.join(" ")));
    for &key in &keys {
        let mut tap = action(BASE, key)?;
        if tap == "_" {
            tap = key.into();
        }
        let mut primary = if let Some(i) = p.find(key) {
            let ms = if key == "caps" {
                p.caps_ms.unwrap_or(p.hold_ms)
            } else {
                p.hold_ms
            };
            let mut hold = format!("(tap-hold-press {ms} {ms} {tap} (layer-while-held layer{i}))");
            if let Some(j) = p.transition(i, "lsft") {
                let shifted = if key == "grv" {
                    format!("(tap-hold-press {ms} {ms} S-grv (layer-while-held layer{j}))")
                } else {
                    format!("(layer-while-held layer{j})")
                };
                hold = format!("(fork {hold} {shifted} (lsft rsft))");
            }
            hold
        } else {
            tap
        };
        let mut cases = String::new();
        // Match the entire set of active modifiers so Ctrl+Shift+A never
        // falls through to an unrelated Ctrl+A action.
        for i in (BASE + 1..p.count())
            .filter(|i| crate::profile::global(p.trigger(*i)) && !p.get(*i, key).is_empty())
        {
            let trigger = p.trigger(i);
            let mut required = String::new();
            let mut excluded = Vec::new();
            for (m, _, sides) in MODIFIERS {
                if trigger.split('+').any(|part| part == m) {
                    required.push_str(&format!(" (or {} {})", sides[0], sides[1]));
                } else {
                    excluded.extend(sides);
                }
            }
            cases.push_str(&format!(
                " ((and{required} (not (or {})))) {} break",
                excluded.join(" "),
                action(i, key)?
            ));
        }
        if !cases.is_empty() {
            primary = format!("(switch{cases} () {primary} break)");
        }
        cfg.push_str(&format!(" {primary}"));
    }
    cfg.push_str(")\n");
    for i in (0..p.count()).filter(|i| *i != BASE && !crate::profile::global(p.trigger(*i))) {
        cfg.push_str(&format!("(deflayer layer{i}"));
        for &key in &keys {
            cfg.push(' ');
            if let Some(j) = p.transition(i, key) {
                cfg.push_str(&format!("(layer-while-held layer{j})"));
            } else {
                cfg.push_str(&action(i, key)?);
            }
        }
        cfg.push_str(")\n");
    }
    Ok(cfg)
}

// Kanata passes two numeric key positions. Only this account's local settings
// can supply the command, never a string received through the portable profile.
pub fn run_local(trigger: usize, key: usize, window: bool) -> Result<()> {
    let keys = crate::config::Config::example().kanata.keys;
    let layer = if trigger > keys.len() {
        COMBOS
            .get(trigger - keys.len() - 1)
            .context("未知组合层")?
            .0
            .as_str()
    } else if trigger == keys.len() {
        "base"
    } else {
        keys.get(trigger).context("未知触发键")?
    };
    let key = keys.get(key).context("未知按键")?;
    let root = crate::profile::root()?;
    let state = State::load(&root)?.context("未设置本机命令")?;
    if window {
        let i = state.profile.find(layer).context("键层不存在")?;
        return crate::windows::execute(&state, state.profile.get(i, key));
    }
    let cmd = state
        .commands
        .get(&format!("{layer}:{key}"))
        .context("此键未设置本机命令")?;
    run_target(cmd)
}
pub fn run_target(cmd: &crate::applications::Local) -> Result<()> {
    #[cfg(target_os = "linux")]
    let desktop = match cmd {
        crate::applications::Local::App(app) => app.desktop.as_str(),
        _ => "",
    };
    let cmd = match cmd {
        crate::applications::Local::Script(cmd) => cmd,
        crate::applications::Local::App(app) => {
            ensure!(
                !app.desktop.is_empty() || !app.class.is_empty(),
                "请先绑定一个窗口"
            );
            #[cfg(any(windows, target_os = "macos"))]
            if !app.desktop.is_empty() {
                return crate::windows::activate(app);
            }
            #[cfg(target_os = "linux")]
            {
                use crate::applications::gnome;
                if gnome::request(app)? == gnome::Decision::Handled {
                    return Ok(());
                }
                if app.command.is_empty() && !app.desktop.is_empty() {
                    return gnome::launch(&app.desktop);
                }
            }
            ensure!(
                !app.command.trim().is_empty(),
                "目标窗口不存在，未设置启动方式"
            );
            &app.command
        }
    };
    #[cfg(unix)]
    let mut shell = Command::new("/bin/sh");
    #[cfg(unix)]
    {
        shell.arg("-c").arg(cmd);
        #[cfg(target_os = "linux")]
        if !cmd.starts_with("/usr/bin/tapfold desktop action ") {
            return crate::launch::start(shell, desktop);
        }
    }
    #[cfg(windows)]
    let mut shell = Command::new("cmd.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        shell
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/D", "/S", "/C"])
            .raw_arg(format!("\"{cmd}\""));
    }
    let status = shell
        .env_remove("TAPFOLD_GIST_TOKEN")
        .env_remove("TAPFOLD_RESTART")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .status()?;
    ensure!(status.success(), "命令失败，{status}");
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn spawn(root: &Path, cfg: &str, check: bool) -> Result<Child> {
    let mut cmd = Command::new(binary(root)?);
    cmd.args(["--cfg-stdin", "--no-wait"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null());
    if check {
        cmd.arg("--check").stderr(Stdio::piped());
    } else {
        cmd.arg("--quiet")
            .stderr(fs::File::create(root.join("kanata.log"))?);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: the child only makes the prctl syscall before exec.
        unsafe {
            cmd.pre_exec(|| {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Kanata is a console executable. Give it a noninteractive console
        // without opening a Windows Terminal tab for the lifetime of the hook.
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let result = cmd.spawn();
    #[cfg(target_os = "linux")]
    let mut result = result;
    #[cfg(target_os = "linux")]
    for _ in 0..5 {
        // Another concurrent fork can hold the freshly installed executable until exec.
        if !matches!(&result,Err(e) if e.raw_os_error()==Some(libc::ETXTBSY)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
        result = cmd.spawn();
    }
    let mut child = result.context("无法启动内置 Kanata")?;
    if let Err(e) = child.stdin.take().unwrap().write_all(cfg.as_bytes()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.into());
    }
    Ok(child)
}

#[cfg(not(target_os = "macos"))]
fn validate(root: &Path, cfg: &str) -> Result<()> {
    let result = spawn(root, cfg, true)?.wait_with_output()?;
    ensure!(
        result.status.success(),
        "Kanata 校验失败，{}",
        String::from_utf8_lossy(&result.stderr)
            .chars()
            .take(300)
            .collect::<String>()
    );
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn check(root: &Path, p: &State) -> Result<()> {
    validate(root, &render(p, None)?)
}

#[cfg(not(target_os = "macos"))]
fn other_running() -> bool {
    #[cfg(target_os = "linux")]
    {
        fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .any(|d| {
                d.file_name().to_string_lossy().parse::<u32>().is_ok()
                    && fs::read_to_string(d.path().join("comm")).is_ok_and(|s| s.trim() == "kanata")
            })
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        Command::new("tasklist.exe")
            .args(["/FI", "IMAGENAME eq kanata.exe", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .to_ascii_lowercase()
                    .contains("kanata.exe")
            })
    }
}

#[cfg(not(target_os = "macos"))]
pub struct Engine {
    child: Child,
    started: Instant,
}

#[cfg(not(target_os = "macos"))]
impl Engine {
    pub fn start(root: &Path, p: &State, device: &str) -> Result<Self> {
        ensure!(
            !other_running(),
            "已有 Kanata 实例，请先暂停旧版服务，再启用 Tapfold"
        );
        #[cfg(target_os = "linux")]
        let event = {
            let paths = select(keyboards(), device)?;
            ensure!(
                needs_access(device)?.is_none(),
                "需要键盘访问权限，请重新启用"
            );
            Some(keyboard_list(&paths))
        };
        #[cfg(windows)]
        let event: Option<String> = {
            let _ = device;
            None
        };
        let cfg = render(p, event.as_deref())?;
        validate(root, &cfg)?;
        Ok(Self {
            child: spawn(root, &cfg, false)?,
            started: Instant::now(),
        })
    }

    pub fn poll(&mut self, root: &Path) -> Result<bool> {
        if let Some(status) = self.child.try_wait()? {
            let log = fs::read_to_string(root.join("kanata.log")).unwrap_or_default();
            bail!(
                "Kanata 已退出（{status}）。{}",
                log.chars().take(180).collect::<String>()
            );
        }
        Ok(self.started.elapsed() >= Duration::from_secs(1))
    }
}

#[cfg(not(target_os = "macos"))]
impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        profile::{ACTIONS, editable},
    };
    #[test]
    fn clearing_caps_restores_the_original_tap_and_keeps_the_layer() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for full in [false, true] {
            let mut state = State {
                profile: crate::profile::Profile::preset(full),
                ..Default::default()
            };
            let original = render(&state, None)?;
            assert!(original.contains("(tap-hold-press 200 200 caps (layer-while-held layer1))"));
            for value in ["esc", "shortcut:Esc"] {
                state.bind(BASE, "caps", value, None);
                assert!(
                    render(&state, None)?
                        .contains("(tap-hold-press 200 200 esc (layer-while-held layer1))")
                );
                state.bind(BASE, "caps", "", None);
                assert_eq!(render(&state, None)?, original);
            }
            check(dir.path(), &state)?;
        }
        Ok(())
    }

    // Run alone on a Windows CI worker. Attaching to the backend console
    // changes the test process's console association.
    #[cfg(windows)]
    #[test]
    #[ignore = "starts the real keyboard backend on an isolated Windows runner"]
    fn windows_background_keyboard_has_no_visible_console() -> Result<()> {
        use windows_sys::Win32::{
            Foundation::ERROR_INVALID_HANDLE,
            System::Console::{AttachConsole, FreeConsole, GetConsoleWindow},
            UI::WindowsAndMessaging::IsWindowVisible,
        };
        let dir = tempfile::tempdir()?;
        let mut engine = Engine {
            child: spawn(dir.path(), "(defsrc f24)\n(deflayer base f24)\n", false)?,
            started: Instant::now(),
        };
        // Wait past Kanata's two-second startup delay and hook registration.
        std::thread::sleep(Duration::from_secs(4));
        assert!(engine.poll(dir.path())?);
        // SAFETY: this test is the only test in this process. Inspect only
        // the console attached to our own live child, without changing its UI.
        unsafe {
            FreeConsole();
            if AttachConsole(engine.child.id()) != 0 {
                let hwnd = GetConsoleWindow();
                let visible = !hwnd.is_null() && IsWindowVisible(hwnd) != 0;
                FreeConsole();
                assert!(!visible, "Kanata opened a visible console");
            } else {
                // A process without a console has no console window either.
                let err = std::io::Error::last_os_error();
                ensure!(
                    err.raw_os_error() == Some(ERROR_INVALID_HANDLE as i32),
                    "{err}"
                );
            }
        }
        assert!(engine.poll(dir.path())?);
        Ok(())
    }

    #[test]
    fn bundled_kanata_accepts_every_key_and_action() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut p = State::default();
        check(dir.path(), &p)?;
        let layout = Config::example();
        let keys: Vec<_> = layout.kanata.keys.iter().filter(|k| editable(k)).collect();
        for group in ACTIONS[1..].chunks(keys.len()) {
            for (key, (act, _)) in keys.iter().zip(group) {
                p.profile.set(0, key, act);
            }
            check(dir.path(), &p)?;
        }
        let cfg = render(
            &p,
            if cfg!(windows) {
                None
            } else {
                Some("(/dev/input/event3 /dev/input/event9)")
            },
        )?;
        validate(dir.path(), &cfg)?;
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod detection_tests {
    use super::*;
    #[test]
    fn filters_media_interfaces_virtual_inputs_and_other_seats() {
        let keys = "1000000000007 ff800000000007ff febeffdff3cfffff fffffffffffffffe";
        let detect = |name, physical, bluetooth, seat| {
            physical_keyboard(name, keys, physical, bluetooth, seat, "seat0")
        };
        assert!(detect("Keyboard", true, false, "seat0"));
        assert!(detect("BT Keyboard", false, true, "seat0"));
        assert!(!detect("Keyboard Consumer Control", true, false, "seat0"));
        assert!(!detect("system control", true, false, "seat0"));
        assert!(!detect("Keyboard", true, false, "seat1"));
        assert!(!detect("Tapfold Shortcuts", false, false, "seat0"));
        assert!(!physical_keyboard(
            "Mouse",
            "1f0000 0 0 0 0",
            true,
            false,
            "seat0",
            "seat0"
        ));
    }
    #[test]
    fn automatic_selection_never_falls_back_to_unrestricted_grab() -> Result<()> {
        let found = || {
            vec![
                Keyboard {
                    id: "first".into(),
                    event: "/dev/input/event3".into(),
                    title: "".into(),
                },
                Keyboard {
                    id: "second".into(),
                    event: "/dev/input/event9".into(),
                    title: "".into(),
                },
            ]
        };
        assert_eq!(select(found(), "auto")?.len(), 2);
        assert_eq!(select(found(), "second")?, ["/dev/input/event9"]);
        assert!(select(found(), "missing").is_err());
        assert!(select(vec![], "auto").is_err());
        Ok(())
    }
    #[test]
    fn validate_local_device_list_without_grabbing() -> Result<()> {
        let found = keyboards();
        eprintln!("自动识别到 {} 把实体键盘", found.len());
        if !found.is_empty() {
            let paths = select(found, "auto")?;
            let dir = tempfile::tempdir()?;
            let cfg = render(&State::default(), Some(&keyboard_list(&paths)))?;
            validate(dir.path(), &cfg)?;
        }
        Ok(())
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod layer_tests {
    use super::*;

    #[test]
    fn modifier_layers_preserve_explicit_right_bindings() -> Result<()> {
        let mut state = State::default();
        let alt = state.profile.add("spc+alt", "导航")?;
        let menu = state.profile.add("menu", "工具")?;
        let ctrl = state.profile.add("menu+ctrl", "工具扩展")?;
        state.bind(0, "ralt", "ret", None);
        state.bind(alt, "p", "shortcut:Ctrl+P", None);
        state.bind(ctrl, "x", "shortcut:Ctrl+X", None);
        assert_eq!(state.profile.transition(0, "lalt"), Some(alt));
        assert_eq!(state.profile.transition(0, "ralt"), None);
        assert_eq!(state.profile.transition(menu, "rctl"), Some(ctrl));
        let cfg = render(&state, None)?;
        assert_eq!(
            cfg.matches(&format!("(layer-while-held layer{alt})"))
                .count(),
            1
        );
        assert_eq!(
            cfg.matches(&format!("(layer-while-held layer{ctrl})"))
                .count(),
            2
        );
        validate(tempfile::tempdir()?.path(), &cfg)
    }

    #[test]
    fn triggers_are_checked_and_commands_stay_local() -> Result<()> {
        let mut state = State::default();
        let layer = state.profile.add("menu", "工作")?;
        state.bind(layer, "a", "", Some("echo never-synced"));
        state.bind(BASE, "f8", "shortcut:Ctrl+Win", None);
        state.bind(BASE, "grv", "shortcut:Ctrl+Shift+P", None);
        assert!(state.edit_layer(layer, "a", "测试").is_err());
        state.edit_layer(layer, "tab", "测试")?;
        assert_eq!(
            state.commands["tab:a"],
            crate::applications::Local::Script("echo never-synced".into())
        );
        let cfg = render(&state, None)?;
        assert!(cfg.contains("(cmd ") && cfg.contains("(layer-while-held layer3)"));
        assert!(!cfg.contains("never-synced"));
        assert!(!serde_json::to_string(&state.profile)?.contains("never-synced"));
        let dir = tempfile::tempdir()?;
        validate(dir.path(), &cfg)?;
        state.commands.clear();
        state.profile.set(0, "f1", "");
        assert!(!render(&state, None)?.contains("danger-enable-cmd"));
        state.profile.layers[0].trigger = "a) (cmd fake)".into();
        assert!(render(&state, None).is_err());
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn application_targets_and_composite_layers() -> Result<()> {
    use crate::applications::Target;
    let dir = tempfile::tempdir()?;
    let mut s = State::default();
    s.profile.caps_ms = Some(120);
    for (trigger, title) in s.profile.combinations().collect::<Vec<_>>() {
        let i = match s.profile.find(trigger) {
            Some(i) => i,
            None => s.profile.add(trigger, title)?,
        };
        let app = Target {
            desktop: "demo.desktop".into(),
            class: "LocalDemo".into(),
            ..Default::default()
        };
        s.bind_app(i, "f2", app);
    }
    let i = s.profile.find("super").unwrap();
    s.bind(i, "grv", "", Some("echo example"));
    check(dir.path(), &s)?;
    let cfg = render(&s, None)?;
    assert!(cfg.contains("(tap-hold-press 120 120 caps (layer-while-held layer1))"));
    assert!(cfg.contains("(switch") && !cfg.contains("LocalDemo"));
    let text = serde_json::to_string(&s.profile)?;
    assert!(!text.contains("LocalDemo") && !text.contains("demo.desktop"));
    s.save(dir.path(), None)?;
    let restored = State::load(dir.path())?.unwrap();
    assert_eq!(s.commands, restored.commands);
    Ok(())
}
