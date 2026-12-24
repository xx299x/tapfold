#![cfg(target_os = "linux")]
use serde_json::{Value, json};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn run(home: &Path, args: &[&str], data: &str, ok: bool) -> Value {
    let mut p = Command::new(env!("CARGO_BIN_EXE_tapfold"))
        .env("XDG_CONFIG_HOME", home)
        .env("TAPFOLD_GIST_TOKEN", "invalid test token")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(data.as_bytes()).unwrap();
    let out = p.wait_with_output().unwrap();
    assert_eq!(out.status.success(), ok, "{args:?}, {:?}", out);
    let value: Value = serde_json::from_slice(if ok { &out.stdout } else { &out.stderr }).unwrap();
    if !ok {
        assert!(value["error"].is_string());
    }
    value
}

#[test]
fn commands_layers_and_portable_profile() {
    let dir = tempfile::tempdir().unwrap();
    let call = |args: &[&str], stdin: &str, ok| run(dir.path(), args, stdin, ok);
    call(&["layer", "add", "menu", "开发"], "", true);
    call(&["layer", "add", "menu", "重复"], "", false);
    call(&["bind", "menu", "a", "shortcut:Ctrl+Shift+P"], "", true);
    call(&["bind", "menu", "menu", "up"], "", false);
    call(
        &["bind", "base", "f8", "--command", "-"],
        "printf 'private-测试' > \"$XDG_CONFIG_HOME/done\"",
        true,
    );
    let portable = call(&["config", "get"], "", true);
    assert_eq!(portable["base"]["f8"], "local");
    assert!(!portable.to_string().contains("private-"));
    let keys = call(&["actions"], "", true)["keys"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        Command::new(env!("CARGO_BIN_EXE_tapfold"))
            .env("XDG_CONFIG_HOME", dir.path())
            .args(["run-local", &keys.len().to_string(), "8"])
            .status()
            .unwrap()
            .success()
    );
    for _ in 0..100 {
        if std::fs::read_to_string(dir.path().join("done")).is_ok_and(|s| s == "private-测试") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(
        std::fs::read_to_string(dir.path().join("done")).unwrap(),
        "private-测试"
    );
    let second = tempfile::tempdir().unwrap();
    run(
        second.path(),
        &["config", "apply", "-"],
        &portable.to_string(),
        true,
    );
    assert_eq!(
        run(second.path(), &["status"], "", true)["local_commands"],
        0
    );
    run(
        second.path(),
        &["run-local", &keys.len().to_string(), "8"],
        "",
        false,
    );
    let mut bad = portable.clone();
    bad["base"]["a"] = json!("shortcut:ctrl+(cmd whoami)");
    call(&["config", "apply", "-"], &bad.to_string(), false);
    assert_eq!(call(&["config", "get"], "", true), portable);
    call(&["layer", "edit", "menu", "tab", "启动"], "", true);
    call(&["layer", "remove", "tab"], "", true);
    call(&["config", "check"], "", true);
    call(&["sync", "push"], "", false);
    call(&["sync", "pull", "--apply"], "", false);
}

#[test]
fn restore_swaps_profiles_and_local_bindings() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = |args: &[&str], data: &str| run(dir.path(), args, data, true);
    let initial = cmd(&["config", "get"], "");
    cmd(&["bind", "base", "f8", "--command", "-"], "echo hello");
    cmd(&["config", "apply", "-"], &initial.to_string());
    assert_eq!(cmd(&["status"], "")["local_commands"], 0);
    cmd(&["config", "restore"], "");
    assert_eq!(cmd(&["status"], "")["local_commands"], 1);
    cmd(&["config", "restore"], "");
    assert_eq!(cmd(&["status"], "")["local_commands"], 0);
}

#[test]
fn missing_window_service_never_starts_an_application() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let keys = run(home, &["actions"], "", true)["keys"]
        .as_array()
        .unwrap()
        .clone();
    let key = keys.iter().position(|k| k == "f8").unwrap();
    run(
        home,
        &["bind", "base", "f8", "--app", "fixture.desktop"],
        "",
        true,
    );
    let path = home.join("tapfold/linux.json");
    let mut state: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    state["commands"]["base:f8"]["command"] = json!("touch \"$XDG_CONFIG_HOME/launched\"");
    std::fs::write(path, state.to_string()).unwrap();

    // A live bus with no GNOME Shell returns ServiceUnknown. This used to
    // fall through to the launch command on every keypress.
    for _ in 0..3 {
        let out = Command::new("dbus-run-session")
            .env("XDG_CONFIG_HOME", home)
            .env("XDG_DATA_HOME", home)
            .env("XDG_DATA_DIRS", home)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .args(["--", env!("CARGO_BIN_EXE_tapfold"), "run-local"])
            .arg(keys.len().to_string())
            .arg(key.to_string())
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("已阻止新建窗口"),
            "{out:?}"
        );
        assert!(!home.join("launched").exists());
    }
}

#[test]
fn startup_preferences_are_local_and_registration_is_reversible() {
    let dir = tempfile::tempdir().unwrap();
    let call = |args: &[&str]| run(dir.path(), args, "", true);
    call(&["bind", "base", "f8", "up"]);
    let before = call(&["config", "get"]);
    assert_eq!(call(&["update", "status"])["auto"], false);
    call(&["update", "auto", "on"]);
    assert_eq!(call(&["update", "status"])["auto"], true);
    assert_eq!(call(&["config", "get"]), before);
    call(&["update", "auto", "off"]);
    call(&["startup", "auto", "keyboard", "pad"]);
    call(&["startup", "on"]);
    assert_eq!(
        call(&["startup", "status"]),
        json!({"login":true,"keyboard":true,"pad":true,"mouse":false})
    );
    assert_eq!(call(&["config", "get"]), before);
    let file = dir.path().join("autostart/tapfold.desktop");
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains(" --autostart")
    );
    call(&["startup", "off"]);
    assert!(!file.exists());
    call(&["startup", "auto"]);
    assert_eq!(
        call(&["startup", "status"]),
        json!({"login":false,"keyboard":false,"pad":false,"mouse":false})
    );
}

#[test]
fn keyboard_combo_lifecycle_and_reserved_right_modifier() {
    let dir = tempfile::tempdir().unwrap();
    let call = |args: &[&str], ok| run(dir.path(), args, "", ok);
    let resolved = call(&["keyboard", "layer", "resolve", "Space", "Alt"], true);
    assert_eq!(resolved["trigger"], "spc+alt");
    assert_eq!(resolved["available"], true);
    assert_eq!(
        call(&["layer", "resolve", "menu", "Alt"], true)["missing_parent"],
        "menu"
    );
    call(&["layer", "resolve", "e", "q"], false);
    let options = call(&["layer", "options", "spc"], true);
    assert!(
        options
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["trigger"] == "spc+alt" && o["exists"] == false)
    );
    assert_eq!(call(&["status"], true)["configured"], false);
    call(&["bind", "spc", "ralt", "ret"], true);
    call(&["keyboard", "layer", "add", "spc+alt", "导航"], true);
    call(&["layer", "add", "spc+alt", "重复"], false);
    call(&["bind", "spc+alt", "ralt", "up"], false);
    call(&["bind", "spc+alt", "e", "up"], true);
    assert_eq!(
        call(&["layer", "show", "spc"], true)["bindings"]["ralt"],
        "ret"
    );
    call(&["layer", "rename", "spc+alt", "新导航"], true);
    call(&["layer", "edit", "spc+alt", "spc+ctrl", "新导航"], true);
    assert_eq!(
        call(&["layer", "show", "spc+ctrl"], true)["bindings"]["e"],
        "up"
    );
    call(&["layer", "remove", "spc+ctrl"], true);
    call(&["layer", "add", "menu+alt", "缺少父层"], false);
    call(&["layer", "add", "menu", "工作"], true);
    call(&["layer", "add", "menu+alt", "工作增强"], true);
    call(&["layer", "remove", "menu"], false);
    call(&["layer", "remove", "menu+alt"], true);
    call(&["layer", "remove", "menu"], true);
}

#[test]
fn peripheral_cli_scopes_edits_to_the_device_and_validates_outputs() {
    let dir = tempfile::tempdir().unwrap();
    let call = |args: &[&str], ok| run(dir.path(), args, "", ok);
    assert_eq!(
        call(&["mouse", "layer", "options"], true)
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        call(&["pad", "layer", "options"], true)
            .as_array()
            .unwrap()
            .len(),
        16
    );
    call(&["mouse", "layer", "add", "Side", "网页"], true);
    call(&["mouse", "bind", "Side", "Middle", "Ctrl+T", "tap"], true);
    call(&["mouse", "bind", "Side", "Middle", "bad", "tap"], false);
    call(&["mouse", "layer", "edit", "Side", "Extra", "标签"], true);
    call(&["pad", "layer", "add", "Side", "跨设备"], false);
    call(&["pad", "layer", "add", "LB", "阅读"], true);
    call(&["pad", "sticks", "LB", "scroll", "off"], true);
    call(&["pad", "tuning", "speed", "1200"], true);
    call(&["pad", "tuning", "speed", "99999"], false);
    assert_eq!(call(&["pad", "tuning"], true)["speed"], 1200);
    assert_eq!(
        call(&["pad", "layer", "show", "LB"], true)["sticks"],
        json!(["Scroll", "Off"])
    );
    call(&["pad", "sticks", "LB", "inherit"], true);
    call(&["pad", "bind", "LB", "X", "Ctrl+Win", "hold"], true);
    call(&["pad", "unbind", "LB", "X"], true);
    call(&["pad", "layer", "remove", "LB"], true);
    assert_eq!(
        call(&["mouse", "layer", "show", "Extra"], true)["bindings"][0]["output"],
        "Ctrl+T"
    );
    call(&["mouse", "layer", "remove", "Extra"], true);
    assert_eq!(
        call(&["mouse", "layer", "list"], true)
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
