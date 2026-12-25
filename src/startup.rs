// Login registration belongs to the current OS account, never to a Gist.
use anyhow::{Context, Result};
use std::path::Path;

#[cfg(target_os = "linux")]
fn entry(root: &Path) -> Result<std::path::PathBuf> {
    Ok(root
        .parent()
        .context("无法定位用户配置目录")?
        .join("autostart/tapfold.desktop"))
}

#[cfg(target_os = "linux")]
pub fn enabled(root: &Path) -> bool {
    entry(root)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .is_some_and(|s| {
            s.lines()
                .any(|l| l.starts_with("Exec=") && l.ends_with(" --autostart"))
                && !s
                    .lines()
                    .any(|l| matches!(l.trim(), "Hidden=true" | "X-GNOME-Autostart-enabled=false"))
        })
}

#[cfg(target_os = "linux")]
pub fn register(root: &Path, on: bool) -> Result<()> {
    use std::{fs, io::Write};
    let path = entry(root)?;
    if !on {
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let exe = exe.to_str().context("程序路径不是 UTF-8")?;
    anyhow::ensure!(
        !exe.contains(['\n', '\r', '"', '`', '$', '\\']),
        "请将程序移到常规路径再设置开机自启"
    );
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    writeln!(
        file,
        "[Desktop Entry]\nType=Application\nName=Tapfold\nIcon=tapfold\nExec=\"{}\" --autostart\nTerminal=false\nX-GNOME-Autostart-enabled=true",
        exe.replace('%', "%%")
    )?;
    file.persist(path)?;
    Ok(())
}

#[cfg(windows)]
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
pub fn enabled(_: &Path) -> bool {
    windows_registry::CURRENT_USER
        .open(RUN)
        .and_then(|k| k.get_string("Tapfold"))
        .is_ok_and(|s| s.ends_with(" --autostart"))
}
#[cfg(windows)]
pub fn register(root: &Path, on: bool) -> Result<()> {
    let key = windows_registry::CURRENT_USER.create(RUN)?;
    if on {
        let exe = std::env::current_exe()?;
        key.set_string(
            "Tapfold",
            format!("\"{}\" --autostart", exe.to_str().context("程序路径无效")?),
        )?;
    } else if enabled(root) {
        key.remove_value("Tapfold")?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn agent(root: &Path) -> Result<std::path::PathBuf> {
    Ok(root
        .parent()
        .and_then(Path::parent)
        .context("无法定位 Library 目录")?
        .join("LaunchAgents/io.github.xx299x.tapfold.plist"))
}
#[cfg(target_os = "macos")]
pub fn enabled(root: &Path) -> bool {
    agent(root).is_ok_and(|p| p.is_file())
}
#[cfg(target_os = "macos")]
pub fn register(root: &Path, on: bool) -> Result<()> {
    use std::io::Write;
    let path = agent(root)?;
    if !on {
        if path.try_exists()? {
            std::fs::remove_file(path)?;
        }
        return Ok(());
    }
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    let exe = std::env::current_exe()?;
    let exe = exe
        .to_str()
        .context("程序路径无效")?
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    writeln!(
        file,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>io.github.xx299x.tapfold</string>
<key>ProgramArguments</key><array><string>{exe}</string><string>--autostart</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>"#
    )?;
    file.persist(path)?;
    Ok(())
}
