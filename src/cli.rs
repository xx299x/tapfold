use crate::{
    backend,
    cloud::{self, Job, Reply},
    config::Config,
    profile::{self, ACTIONS, Profile, State},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{env, fs, io::Read, path::Path};

const HELP: &str = r#"Tapfold
  tapfold                              打开编辑器
  tapfold desktop status|install|apps  查看 GNOME 集成、安装或列出应用
  tapfold bind LAYER KEY --app ID      以 .desktop 文件名绑定应用
  tapfold status                       查看本机配置与同步状态
  tapfold actions                      列出按键和常用动作
  tapfold config get                   导出可同步的 JSON
  tapfold config check [FILE|-]        校验方案，省略文件时检查本机
  tapfold config apply FILE|-          校验并替换方案，保留备份
  tapfold config restore               恢复上次替换前的方案
  tapfold layer options [KEY]          列出触发键或当前键的组合、占用和冲突
  tapfold layer resolve KEY [KEY]      解析按键，预览触发方式与占用，不写入
  tapfold layer show KEY               查看一个键层的绑定与组合
  tapfold layer rename KEY NAME        只修改层名
  tapfold layer list                   列出触发键、名称和映射
  tapfold layer add KEY NAME           添加单键层或组合层
  tapfold layer edit KEY NEW_KEY NAME  修改触发键和名称
  tapfold layer remove KEY             移除自定义层
  tapfold layer grave                  添加反引号指针层
  tapfold bind LAYER KEY ACTION        设置常用动作或 shortcut:Ctrl+Shift+P
  tapfold bind LAYER KEY --command -   从标准输入读取本机命令
  tapfold unbind LAYER KEY             清除绑定
  tapfold mouse|pad layer ...          设备键层 list / show / options / add / edit / rename / remove
  tapfold mouse|pad bind LAYER KEY OUTPUT tap|hold   绑定快捷键或动作
  tapfold mouse|pad unbind LAYER KEY   清除绑定
  tapfold pad sticks LAYER LEFT RIGHT  摇杆模式 off / pointer / scroll
  tapfold pad sticks LAYER inherit     恢复沿用基础层摇杆
  tapfold pad tuning [KEY VALUE]       查询或修改摇杆参数
  tapfold pad starter                  空白手柄载入常用方案
  tapfold devices                      列出识别到的键盘、鼠标和手柄
  tapfold startup status|on|off        查看或设置登录自启
  tapfold startup auto [keyboard mouse pad]  启动时启用列出的设备，省略全部关闭
  tapfold update status                查看本机版本与自动更新设置，不联网
  tapfold update auto on|off           设置自动检查和下载，仅本机生效
  tapfold update check                 在线检查签名版本
  tapfold update download              下载并核验新版安装包
  tapfold update install               校验后启动系统安装流程
  tapfold sync status                  本地同步信息，不联网
  tapfold sync pull [ID] [--apply]     默认只预览，--apply 才会替换
  tapfold sync push [ID|--new]         自动查找账号配置，也可指定 ID 或显式新建
  tapfold -V, --version                版本号

LAYER 为 base、spc、caps 或自定义触发键，例如 grv、spc+alt。常用键名见 actions。
键盘指令也可加 keyboard 前缀。设备的基础层为 base。先用 mouse layer options 或 pad layer options 查询键名。
同步使用 TAPFOLD_GIST_TOKEN 或系统钥匙串。命令正文不导出、不上传。
数据写入标准输出，失败时标准错误输出 JSON，退出码非零。"#;

pub fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.is_empty() || args == ["--autostart"] {
        return crate::desktop::run();
    }
    let args = args
        .iter()
        .map(|s| s.to_str().context("参数不是 UTF-8"))
        .collect::<Result<Vec<_>>>()?;
    match args.as_slice() {
        ["-h" | "--help" | "help"] => println!("{HELP}"),
        ["-V" | "--version"] => println!("tapfold {}", env!("CARGO_PKG_VERSION")),
        ["run-local", trigger, key] => backend::run_local(trigger.parse()?, key.parse()?)?,
        _ => println!(
            "{}",
            serde_json::to_string_pretty(&execute(&profile::root()?, &args)?)?
        ),
    }
    Ok(())
}

fn input(path: &str) -> Result<Profile> {
    if path == "-" {
        Ok(serde_json::from_reader(std::io::stdin().lock())?)
    } else {
        Ok(serde_json::from_reader(fs::File::open(path)?)?)
    }
}
fn execute(root: &Path, args: &[&str]) -> Result<Value> {
    #[cfg(target_os = "linux")]
    {
        use crate::applications::gnome;
        match args {
            ["desktop", "apps"] => return Ok(json!(gnome::apps())),
            ["desktop", op @ ("install" | "status")] => {
                if *op == "install" {
                    gnome::install()?;
                }
                return Ok(json!({"installed":gnome::installed(),"connected":gnome::connected()}));
            }
            ["desktop", "action", name] => {
                gnome::action(name)?;
                return Ok(json!({"ok":true}));
            }
            _ => {}
        }
    }
    let args = args.strip_prefix(&["keyboard"]).unwrap_or(args);
    if args == ["actions"] {
        return Ok(
            json!({"combinations":State::load(root)?.unwrap_or_default().profile.combinations().collect::<Vec<_>>(),"keys":Config::example().kanata.keys,"actions":ACTIONS,"shortcut":"shortcut:Ctrl+Shift+P"}),
        );
    }
    let prev = State::load(root)?;
    let mut s = prev.clone().unwrap_or_default();
    let layer = |p: &Profile, t: &str| p.find(t).context("找不到键层，使用 layer list 查看触发键");
    let config = |p: &Profile| {
        (0..p.count())
            .map(|i| json!({"name":p.name(i),"trigger":p.trigger(i),"bindings":p.map(i)}))
            .collect::<Vec<_>>()
    };
    let mut result = json!({"saved":true});
    match args {
        ["update", "status"] => {
            return Ok(json!({"current":crate::update::CURRENT,"auto":s.auto_update}));
        }
        ["update", "auto", flag @ ("on" | "off")] => {
            ensure!(prev.is_some(), "请先完成首次设置");
            s.auto_update = *flag == "on";
        }
        ["update", op @ ("check" | "download" | "install")] => return crate::update::cli(op),
        ["devices"] => {
            #[cfg(target_os = "linux")]
            let keyboards = backend::devices().into_iter().skip(1).collect::<Vec<_>>();
            #[cfg(windows)]
            let keyboards = ["系统键盘"];
            return Ok(
                json!({"keyboard":keyboards,"mouse":crate::controls::list(true),"pad":crate::controls::list(false)}),
            );
        }
        ["startup", op @ ("status" | "on" | "off")] => {
            if *op != "status" {
                crate::startup::register(root, *op == "on")?;
            }
            let [keyboard, mouse, pad] = s.auto_enable;
            return Ok(
                json!({"login":crate::startup::enabled(root),"keyboard":keyboard,"mouse":mouse,"pad":pad}),
            );
        }
        ["startup", "auto", devices @ ..] => {
            ensure!(prev.is_some(), "请先完成首次设置");
            ensure!(
                devices
                    .iter()
                    .all(|d| matches!(*d, "keyboard" | "mouse" | "pad")),
                "设备应为 keyboard、mouse 或 pad"
            );
            s.auto_enable = ["keyboard", "mouse", "pad"].map(|d| devices.contains(&d));
        }
        ["status"] | ["sync", "status"] => {
            return Ok(
                json!({"platform":profile::OS,"configured":prev.is_some(),"root":root,"layers":s.profile.count(),"local_commands":s.commands.values().filter(|c|matches!(c,crate::applications::Local::Script(_))).count(),"applications":s.commands.values().filter(|c|matches!(c,crate::applications::Local::App(_))).count(),"gist":s.gist,"matches_last_sync":s.synced.as_ref()==Some(&s.profile),"backup":s.backup.is_some()}),
            );
        }
        ["config", "get"] => return Ok(serde_json::to_value(&s.profile)?),
        ["config", "check"] | ["config", "check", _] => {
            if let Some(file) = args.get(2) {
                s.replace(input(file)?, false);
            }
            backend::check(root, &s)?;
            return Ok(json!({"valid":true}));
        }
        ["config", "apply", file] => s.replace(input(file)?, false),
        ["config", "restore"] => s.replace(s.backup.clone().context("没有可恢复的备份")?, true),
        [device @ ("mouse" | "pad"), rest @ ..] => {
            if let Some(info) =
                crate::controls::cli::execute(&mut s.profile.controls, *device == "mouse", rest)?
            {
                return Ok(info);
            }
        }
        ["layer", "resolve", keys @ ..] => {
            let keys = keys
                .iter()
                .map(|k| k.to_ascii_lowercase())
                .collect::<Vec<_>>();
            let id = crate::capture::resolve(&keys, &Config::example().kanata.keys)?;
            let p = &s.profile;
            let existing = p.find(&id);
            let parent = id.split_once('+').map(|pair| pair.0);
            let missing = parent.filter(|&k| k != "super" && p.find(k).is_none());
            let conflict = p.combo_conflict(&id, None);
            return Ok(
                json!({"trigger":id, "exists":existing.is_some(), "name":existing.map(|i| p.name(i)),
                "missing_parent":missing, "conflict":conflict.is_some(), "available":existing.is_none() && missing.is_none() && conflict.is_none()}),
            );
        }
        ["layer", "options"] => {
            let options = Config::example().kanata.keys.into_iter()
                .filter(|k| profile::editable(k))
                .chain(["spc", "caps", "alt", "super"].map(String::from))
                .map(|key| {
                    let modifiers = profile::combinations(&key).into_iter().map(|(_, name)| name).collect::<Vec<_>>();
                    json!({"trigger":key, "exists":s.profile.find(&key).is_some(), "modifiers":modifiers})
                }).collect::<Vec<_>>();
            return Ok(json!(options));
        }
        ["layer", op @ ("show" | "options"), key] => {
            let p = &s.profile;
            let i = layer(p, key)?;
            let combos = profile::combinations(key).into_iter().map(|(id, modifier)| {
                let idx = p.find(&id);
                let conflict = p.combo_conflict(&id, None);
                json!({
                    "trigger":id, "modifier":modifier, "exists":idx.is_some(),
                    "name":idx.map(|j|p.name(j)), "bindings":idx.map(|j|p.map(j).len()),
                    "conflict":conflict.is_some(), "blocked_by":conflict.map(|(t,k)|json!({"layer":t,"key":k})),
                    "reserved_right":p.reserved_right(i, modifier)
                })
            }).collect::<Vec<_>>();
            if *op == "options" {
                return Ok(json!(combos));
            }
            return Ok(
                json!({"trigger":key,"name":p.name(i),"bindings":p.map(i),"combinations":combos,"builtin":i<=profile::BASE}),
            );
        }
        ["layer", "rename", key, name] => s.edit_layer(layer(&s.profile, key)?, key, name)?,
        ["layer", "list"] => return Ok(json!(config(&s.profile))),
        ["layer", "grave"] => {
            s.profile.grave()?;
        }
        ["layer", "add", key, name] => {
            s.profile.add(key, name)?;
        }
        ["layer", "edit", key, to, name] => s.edit_layer(layer(&s.profile, key)?, to, name)?,
        ["layer", "remove", t] => s.remove_layer(layer(&s.profile, t)?)?,
        #[cfg(target_os = "linux")]
        ["bind", t, k, "--app", id] => s.bind_app(
            layer(&s.profile, t)?,
            k,
            crate::applications::Target {
                desktop: id.to_string(),
                ..Default::default()
            },
        ),
        ["bind", t, k, "--command", "-"] => {
            let mut cmd = String::new();
            std::io::stdin().take(8193).read_to_string(&mut cmd)?;
            ensure!(cmd.len() <= 8192, "命令过长");
            s.bind(layer(&s.profile, t)?, k, "", Some(cmd.trim_end()));
        }
        ["bind", t, k, a] => {
            ensure!(
                !a.is_empty() && *a != "local",
                "本机命令请通过 --command - 传入"
            );
            s.bind(layer(&s.profile, t)?, k, a, None);
        }
        ["unbind", t, k] => {
            let i = layer(&s.profile, t)?;
            ensure!(!s.profile.get(i, k).is_empty(), "此键位没有绑定");
            s.bind(i, k, "", None);
        }
        ["sync", op @ ("push" | "pull"), rest @ ..] => {
            let pull = *op == "pull";
            let (rest, apply) = match rest {
                [head @ .., "--apply"] if pull => (head, true),
                _ => (rest, false),
            };
            let id = match rest {
                [] => s.gist.clone(),
                ["--new"] if !pull => String::new(),
                [id] if !id.trim().is_empty() && !id.starts_with('-') => id.to_string(),
                _ => bail!("请使用 sync push [ID|--new] 或 sync pull [ID] [--apply]"),
            };
            if !pull {
                ensure!(prev.is_some(), "请先保存配置");
            }
            let token = env::var("TAPFOLD_GIST_TOKEN").unwrap_or_default();
            let (reply, _) = cloud::run(
                if pull {
                    Job::Download
                } else if rest == ["--new"] {
                    Job::Create
                } else {
                    Job::Upload
                },
                s.clone(),
                id,
                token,
                false,
            )?;
            match reply {
                Reply::Downloaded(id, p) if !apply => {
                    return Ok(json!({"gist":id,"changed":s.profile!=p,"profile":p,"saved":false}));
                }
                Reply::Downloaded(id, p) => {
                    s.gist = id;
                    s.synced = Some(p.clone());
                    s.replace(p, false);
                }
                Reply::Uploaded(id, p) => {
                    s.gist = id;
                    s.synced = Some(p);
                }
                Reply::Forgotten => unreachable!(),
            }
            result["gist"] = json!(s.gist);
        }
        _ => bail!("参数错误，运行 tapfold --help 查看用法"),
    }
    backend::check(root, &s)?;
    if let Err(e) = s.save(root, prev.as_ref()) {
        if args.starts_with(&["sync", "push"]) {
            bail!("已上传 Gist {}，写入本机失败，{e}", s.gist);
        }
        return Err(e);
    }
    Ok(result)
}
