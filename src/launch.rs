//! Let the user manager own GUI applications and their descendants. The
//! keyboard helper must return immediately, even for a foreground shell script.
use anyhow::{Result, ensure};
use std::{
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};

const RUN: &str = "/usr/bin/systemd-run";

fn unit_name(desktop: &str) -> String {
    let id = desktop.strip_suffix(".desktop").unwrap_or("");
    let id = if !id.is_empty()
        && id.len() < 96
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        id.replace('-', r"\x2d")
    } else {
        "local-command".into()
    };
    format!("app-{id}@{}.service", std::process::id())
}

fn quiet(cmd: &mut Command) -> &mut Command {
    cmd.env_remove("TAPFOLD_GIST_TOKEN")
        .env_remove("TAPFOLD_RESTART")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
}

pub fn start(mut target: Command, desktop: &str) -> Result<()> {
    let manager = dirs::runtime_dir().is_some_and(|dir| dir.join("systemd/private").exists())
        && Path::new(RUN).is_file()
        && Command::new(RUN)
            .arg("--help")
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("--expand-environment"));
    if manager {
        let mut run = Command::new(RUN);
        run.args([
            "--user",
            "--quiet",
            "--collect",
            "--service-type=exec",
            "--slice=app.slice",
            "--expand-environment=no",
            "--same-dir",
            "--property=ExitType=cgroup",
            "--property=StandardOutput=null",
            "--property=StandardError=null",
            "--property=UnsetEnvironment=TAPFOLD_GIST_TOKEN TAPFOLD_RESTART",
        ])
        .arg(format!("--unit={}", unit_name(desktop)))
        .arg(format!(
            "--description={}",
            desktop
                .strip_suffix(".desktop")
                .filter(|s| !s.is_empty())
                .unwrap_or("Local command")
        ));
        for name in [
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "XAUTHORITY",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_DATA_DIRS",
            "XDG_CURRENT_DESKTOP",
            "PATH",
            "LANG",
            "SSH_AUTH_SOCK",
        ] {
            if std::env::var_os(name).is_some() {
                run.arg(format!("--setenv={name}"));
            }
        }
        run.arg("--")
            .arg(target.get_program())
            .args(target.get_args());
        // Never retry after handing the launch to systemd: it may have started already.
        let status = quiet(&mut run).status()?;
        ensure!(status.success(), "独立启动失败，{status}");
    } else {
        // Without a user manager, remove the parent dependency and controlling terminal.
        // SAFETY: setsid is async-signal-safe. run-local exits immediately after spawn.
        unsafe {
            target.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        quiet(&mut target).spawn()?;
    }
    Ok(())
}

#[test]
fn app_identity_is_a_single_unit_component() {
    assert_eq!(
        unit_name("bytedance-feishu.desktop"),
        format!(r"app-bytedance\x2dfeishu@{}.service", std::process::id())
    );
    assert!(unit_name("bad@id.desktop").starts_with("app-local-command@"));
}
