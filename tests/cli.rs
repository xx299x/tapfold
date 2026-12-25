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
fn default_keyboard_preview_reset_and_restore_keep_local_data() {
    let dir = tempfile::tempdir().unwrap();
    let call = |args: &[&str], ok| run(dir.path(), args, "", ok);
    let recommended = call(&["config", "default"], true);
    assert_eq!(call(&["status"], true)["configured"], false);
    call(&["layer", "add", "menu", "我的键位"], true);
    run(
        dir.path(),
        &["bind", "base", "f8", "--command", "-"],
        "echo local-only",
        true,
    );
    call(&["bind", "spc", "1", "--app", "notes.desktop"], true);
    call(&["mouse", "bind", "base", "Side", "Ctrl+C", "tap"], true);
    call(&["pad", "starter"], true);
    call(&["update", "auto", "on"], true);
    let original = call(&["config", "get"], true);
    let favorites = call(&["window", "favorites"], true);
    let file = dir.path().join("tapfold/linux.json");
    let disk = std::fs::read(&file).unwrap();
    call(&["config", "reset"], false);
    assert_eq!(std::fs::read(&file).unwrap(), disk);
    call(&["config", "reset", "--apply"], true);
    let reset = call(&["config", "get"], true);
    assert_eq!(reset["layers"], recommended["layers"]);
    assert_eq!(reset["space"], recommended["space"]);
    assert_eq!(reset["controls"], original["controls"]);
    assert_eq!(reset["windows"], original["windows"]);
    assert_eq!(call(&["status"], true)["local_commands"], 0);
    assert_eq!(call(&["update", "status"], true)["auto"], true);
    assert_eq!(
        call(&["window", "favorites"], true)["favorites"][0]["id"],
        favorites["favorites"][0]["id"]
    );
    call(&["config", "restore"], true);
    assert_eq!(call(&["config", "get"], true), original);
    assert_eq!(call(&["status"], true)["local_commands"], 1);
    assert!(
        std::fs::read_to_string(file)
            .unwrap()
            .contains("echo local-only")
    );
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
    let id = state["profile"]["base"]["f8"]
        .as_str()
        .unwrap()
        .strip_prefix("window:")
        .unwrap()
        .to_owned();
    state["favorites"][&id]["target"]["command"] = json!("touch \"$XDG_CONFIG_HOME/launched\"");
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
            .args(["--", env!("CARGO_BIN_EXE_tapfold"), "window-key"])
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

#[test]
fn favorites_protect_existing_actions_and_survive_unbinding() {
    let dir = tempfile::tempdir().unwrap();
    let call = |args: &[&str], ok| run(dir.path(), args, "", ok);
    call(&["bind", "spc", "1", "--app", "editor.desktop"], true);
    let initial = call(&["window", "favorites"], true);
    let id = initial["favorites"][0]["id"].as_str().unwrap();
    assert_eq!(initial["collector"], json!(["Space + F1"]));
    call(&["window", "bind", "spc", "e", id], false);
    call(&["window", "bind", "spc", "e", id, "--replace"], true);
    call(&["window", "bind", "spc+alt", "2", id], true);
    call(&["unbind", "spc", "1"], true);
    for mode in ["toggle", "focus", "cycle"] {
        call(&["window", "mode", id, mode], true);
        assert_eq!(
            call(&["window", "favorites"], true)["favorites"][0]["mode"],
            mode
        );
        assert_eq!(call(&["sync", "apps"], true)["entries"][id]["mode"], mode);
    }
    call(&["window", "mode", id, "invalid"], false);
    call(&["window", "title", id, "private-title"], true);
    assert!(
        !call(&["sync", "apps"], true)
            .to_string()
            .contains("private-title")
    );
    call(&["window", "title", id, ""], true);
    call(&["window", "rename", id, "Private name"], true);
    let profile = call(&["config", "get"], true);
    assert!(!profile.to_string().contains("Private name"));
    let action = format!("window:{id}");
    call(&["mouse", "bind", "base", "Side", &action, "tap"], true);
    call(&["pad", "bind", "base", "A", &action, "tap"], true);
    assert_eq!(
        call(&["window", "favorites"], true)["favorites"][0]["keys"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    call(&["window", "remove", id], false);
    call(&["window", "share", id, "on"], true);
    assert_eq!(
        call(&["config", "get"], true)["windows"][id],
        "Private name"
    );
    call(&["window", "remove", id, "--detach"], true);
    assert!(!call(&["config", "get"], true).to_string().contains(id));
    call(&["window", "bind", "spc", "1", id], false);
}

#[test]
fn foreground_helper_and_manual_picker_use_the_same_local_binding() {
    use dbus::{
        blocking::Connection,
        channel::{MatchingReceiver, Sender},
        message::MatchRule,
    };
    use std::{
        io::{BufRead, BufReader},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };
    // Create a private bus even when a real desktop is running.
    let mut daemon = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut address = String::new();
    BufReader::new(daemon.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let bus = Connection::new_address(address.trim()).unwrap();
    bus.request_name("org.gnome.Shell", false, false, true)
        .unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let stop = done.clone();
    let worker = std::thread::spawn(move || {
        let mut reads = 0;
        let mut calls = 0;
        bus.start_receive(MatchRule::new_method_call(),Box::new(move |msg,bus|{
            let reply=match &*msg.member().unwrap(){
                "Windows"=>{
                    if msg.read1::<bool>().unwrap(){
                        reads+=1;
                        if reads==1 {r#"[{"id":"ab:2","desktop":"notes.desktop","title":""}]"#}
                        else { "[]" }
                    }else{
                        r#"[{"id":"ab:1","desktop":"notes.desktop","title":"private title"},{"id":"ab:2","desktop":"notes.desktop","title":"other"}]"#
                    }
                }
                "Feedback"=>"ok",
                "Request"=>{
                    let (desktop,class,title,mode)=msg.read4::<String,String,String,String>().unwrap();
                    assert_eq!(desktop,"notes.desktop");
                    assert!(class.is_empty() && title.is_empty());
                    assert_eq!(mode,"cycle");
                    "focused"
                }
                "Focus"=>{
                    let (desktop,id)=msg.read2::<String,String>().unwrap();
                    assert_eq!(desktop,"notes.desktop");
                    assert_eq!(id,if calls==0{"ab:1"}else{"ab:2"});
                    calls+=1;
                    "focused"
                }
                _=>panic!("unexpected call"),
            };
            bus.send(msg.method_return().append1(reply)).unwrap();
            true
        }));
        while !stop.load(Ordering::Relaxed) {
            bus.process(Duration::from_millis(20)).unwrap();
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let call = |args: &[&str], success| {
        let out = Command::new(env!("CARGO_BIN_EXE_tapfold"))
            .env("XDG_CONFIG_HOME", dir.path())
            .env("DBUS_SESSION_BUS_ADDRESS", address.trim())
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.success(), success, "{args:?} {out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap_or(Value::Null)
    };
    assert_eq!(call(&["window", "list"], true)[0]["id"], "ab:1");
    let added = call(&["window", "add", "ab:1"], true);
    let id = added["id"].as_str().unwrap();
    assert_eq!(call(&["window", "add", "ab:1"], true)["id"], id);
    assert_eq!(
        call(&["window", "favorites"], true)["favorites"][0]["keys"],
        json!([])
    );
    call(&["window", "bind", "spc", "1", id], true);
    call(&["window", "recall", id], true);
    call(&["window", "link", id, "ab:2"], true);
    let keys = call(&["actions"], true)["keys"].as_array().unwrap().clone();
    let code = |key: &str| keys.iter().position(|v| v == key).unwrap().to_string();
    call(&["window-key", &code("spc"), &code("1")], true);
    call(&["run-local", &code("spc"), &code("1")], false);
    assert_eq!(
        call(&["window", "favorites"], true)["favorites"][0]["mode"],
        "pinned"
    );
    call(&["window", "mode", id, "cycle"], true);
    call(&["window-key", &code("spc"), &code("1")], true);
    let action = format!("window:{id}");
    call(&["pad", "bind", "base", "A", &action, "tap"], true);
    call(&["window-device", &action], true);
    let saved = std::fs::read_to_string(dir.path().join("tapfold/linux.json")).unwrap();
    assert!(!saved.contains("private title"));
    assert!(
        !call(&["config", "get"], true)
            .to_string()
            .contains("notes.desktop")
    );
    done.store(true, Ordering::Relaxed);
    worker.join().unwrap();
    daemon.kill().unwrap();
    daemon.wait().unwrap();
}

#[test]
fn fullscreen_preferences_stay_local_and_pad_keys_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let call = |args: &[&str], ok| run(dir.path(), args, "", ok);
    call(&["pad", "bind", "base", "A", "Enter", "tap"], true);
    call(&["pad", "bind", "base", "B", "Delete", "hold"], true);
    call(&["pad", "layer", "add", "RB", "More"], true);
    call(&["pad", "bind", "RB", "A", "Home", "tap"], true);
    let base = call(&["pad", "layer", "show", "base"], true);
    assert_eq!(base["bindings"][0]["output"], "Enter");
    assert_eq!(base["bindings"][1]["output"], "Delete");
    assert_eq!(
        call(&["pad", "layer", "show", "RB"], true)["bindings"][0]["output"],
        "Home"
    );
    let original = call(&["config", "get"], true);
    let settings = call(&["game", "status"], true);
    for field in ["enabled", "keyboard", "mouse", "pad"] {
        assert_eq!(settings[field], true);
    }
    call(&["game", "add", "Private.exe"], true);
    call(&["game", "add", "private.exe"], false);
    call(&["game", "add", "/tmp/test"], false);
    call(&["game", "devices"], false);
    call(&["game", "devices", "keyboard", "pad"], true);
    call(&["game", "off"], true);
    let settings = call(&["game", "status"], true);
    assert_eq!(settings["enabled"], false);
    assert_eq!(settings["mouse"], false);
    assert!(
        settings["games"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "Private.exe")
    );
    assert_eq!(call(&["config", "get"], true), original);
    call(&["game", "remove", "PRIVATE.EXE"], true);
    call(&["game", "on"], true);
}

#[test]
fn plain_keys_and_chords_do_not_require_a_prefix() {
    let dir = tempfile::tempdir().unwrap();
    for key in [
        "Enter",
        "Home",
        "Delete",
        "Ctrl+Shift+P",
        "F8",
        "A",
        "1",
        "Ctrl+/",
        "Ctrl+;",
        "Grave",
        "Ctrl+\\",
        "Ctrl+'",
    ] {
        run(dir.path(), &["bind", "base", "f8", key], "", true);
        assert_eq!(
            run(dir.path(), &["config", "get"], "", true)["base"]["f8"],
            format!("shortcut:{key}")
        );
    }
    run(dir.path(), &["sync", "copy-from", "linux"], "", false);
    run(dir.path(), &["sync", "pull", "--apps"], "", false);
    run(dir.path(), &["sync", "push", "--apply"], "", false);
    assert_eq!(
        run(dir.path(), &["sync", "apps"], "", true)["entries"],
        json!({})
    );
}
