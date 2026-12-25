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
  tapfold window list                  当前可选窗口（含标题）
  tapfold window favorites             收藏编号、名称、快捷键和本机关联状态
  tapfold window prompt                弹出收藏前台窗口的确认框
  tapfold window add ID [--separate]   收藏窗口，默认复用同应用条目
  tapfold window link REF ID           为收藏关联本机窗口
  tapfold window rename REF NAME       修改收藏名
  tapfold window share REF on|off      仅上传方案时是否包含名称
  tapfold window bind LAYER KEY REF [--replace]  绑定收藏，缺少键层时创建
  tapfold window mode REF cycle|focus|toggle   轮换、仅唤起或再按最小化，解除指定窗口
  tapfold window title REF TEXT         设置本机标题片段，空字符串清除
  tapfold window recall REF            唤起收藏
  tapfold window remove REF [--detach] 删除收藏，已绑定时需确认解除
  tapfold bind spc f1 window-add       将收藏入口设置为 Space + F1
  tapfold bind LAYER KEY --app ID      绑定 .desktop 文件名、.app 或 EXE 绝对路径
  tapfold status                       查看本机配置与同步状态
  tapfold actions                      列出按键和常用动作
  tapfold config get                   导出可同步的 JSON
  tapfold config default               预览当前系统的默认推荐方案，不写入
  tapfold config reset --apply         恢复默认键盘键位，保留收藏和设备映射，可 restore 撤回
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
  tapfold bind LAYER KEY ACTION        设置动作、单键或组合，例如 Enter、Ctrl+Shift+P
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
  tapfold game status|on|off          查看或设置全屏游戏自动暂停
  tapfold game add|remove NAME        添加或移除游戏程序名或窗口类名
  tapfold game devices keyboard mouse pad  设置暂停的设备，可选一项或多项
  tapfold startup status|on|off        查看或设置登录自启
  tapfold startup auto [keyboard mouse pad]  启动时启用列出的设备，省略全部关闭
  tapfold update status                查看本机版本与自动更新设置，不联网
  tapfold update auto on|off           设置自动检查和下载，仅本机生效
  tapfold update check                 在线检查签名版本
  tapfold update download              下载并核验新版安装包
  tapfold update install               校验后启动系统安装流程
  tapfold sync status                  本地同步信息，不联网
  tapfold sync copy-from linux|windows|macos [ID] [--apply]  预览或复制另一系统的键盘方案
  tapfold sync pull [ID] [--apply]     默认只预览，--apply 才会替换
  tapfold sync apps                    本地预览要同步的本系统收藏、应用名和路径
  tapfold sync push [ID|--new] [--apps] 加 --apps 一起上传本系统收藏、名称和路径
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
        [op @ ("run-local" | "window-key"), trigger, key] => {
            backend::run_local(trigger.parse()?, key.parse()?, *op == "window-key")?
        }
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
                return Ok(json!(gnome::status()));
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
        ["window-device", value] => {
            ensure!(
                s.profile
                    .controls
                    .bindings
                    .iter()
                    .any(|b| b.output == *value),
                "窗口动作已改变"
            );
            crate::windows::execute(&s, value)?;
            return Ok(json!({"ok":true}));
        }
        ["window", "prompt"] => {
            crate::windows::prompt()?;
            return Ok(json!({"ok":true}));
        }
        ["window", "list"] => return Ok(json!(crate::windows::windows(false)?)),
        ["window", "favorites"] => {
            return Ok(
                json!({"collector":s.profile.shortcuts(crate::windows::ADD),"favorites":s.profile.windows.iter().map(|(id,n)|{
                let action=format!("window:{id}");
                json!({"id":id,"name":s.favorite_name(id),"linked":s.favorites.contains_key(id),"mode":s.favorites.get(id).map(|f|if f.target.window.is_empty(){f.target.mode.name()}else{"pinned"}),"share_name":!n.is_empty(),"action":action,"keys":s.profile.shortcuts(&action)})
            }).collect::<Vec<_>>() }),
            );
        }
        ["window", "add", win] | ["window", "add", win, "--separate"] => {
            let w = crate::windows::windows(false)?
                .into_iter()
                .find(|w| w.id == *win)
                .context("窗口已关闭")?;
            result["id"] = json!(s.collect(&w, args.len() == 4)?);
        }
        ["window", "link", id, win] => {
            ensure!(s.profile.windows.contains_key(*id), "收藏不存在");
            let w = crate::windows::windows(false)?
                .into_iter()
                .find(|w| w.id == *win)
                .context("窗口已关闭")?;
            let target = w.target();
            let name = if s.favorites.contains_key(*id) || s.pending_apps.contains_key(*id) {
                s.favorite_name(id).to_owned()
            } else {
                crate::windows::default_name(&target)
            };
            s.pending_apps.remove(*id);
            s.favorites
                .insert(id.to_string(), crate::windows::Favorite { target, name });
        }
        ["window", "rename", id, name] => {
            let share = s.profile.windows.get(*id).is_some_and(|n| !n.is_empty());
            s.rename_favorite(id, name, share)?;
        }
        ["window", "share", id, flag @ ("on" | "off")] => {
            let name = s.favorite_name(id).to_owned();
            s.rename_favorite(id, &name, *flag == "on")?;
        }
        ["window", "bind", t, k, id] | ["window", "bind", t, k, id, "--replace"] => {
            s = crate::windows::plan(&s, t, k, &format!("window:{id}"), args.len() == 6)?;
        }
        ["window", "mode", id, behavior] => {
            use crate::applications::Mode;
            ensure!(s.profile.windows.contains_key(*id), "收藏不存在");
            let target = &mut s.favorites.get_mut(*id).context("请先关联本机应用")?.target;
            let mode = match *behavior {
                "focus" => Mode::Focus,
                "toggle" => Mode::Toggle,
                "cycle" => Mode::Cycle,
                _ => bail!("请选择 cycle、focus 或 toggle。固定窗口请用 window link REF ID"),
            };
            target.set_behavior(mode);
            result["mode"] = json!(target.mode);
        }
        ["window", "title", id, title] => {
            ensure!(s.profile.windows.contains_key(*id), "收藏不存在");
            let t = &mut s.favorites.get_mut(*id).context("请先关联本机应用")?.target;
            ensure!(
                t.window.is_empty(),
                "指定窗口不使用标题条件，请先用 window mode 选择应用唤起方式"
            );
            t.title = title.trim().to_owned();
        }
        ["window", "recall", id] => {
            crate::windows::execute(&s, &format!("window:{id}"))?;
            return Ok(json!({"ok":true}));
        }
        ["window", "remove", id] | ["window", "remove", id, "--detach"] => {
            ensure!(
                args.len() == 4 || s.profile.shortcuts(&format!("window:{id}")).is_empty(),
                "收藏已绑定，请使用 --detach 确认解除关联"
            );
            s.delete_favorite(id)?;
        }
        ["update", "status"] => {
            return Ok(json!({"current":crate::update::CURRENT,"auto":s.auto_update}));
        }
        ["update", "auto", flag @ ("on" | "off")] => {
            ensure!(prev.is_some(), "请先完成首次设置");
            ensure!(
                !cfg!(target_os = "macos") || *flag == "off",
                "macOS 预览版请手动更新"
            );
            s.auto_update = *flag == "on";
        }
        ["update", op @ ("check" | "download" | "install")] => return crate::update::cli(op),
        ["devices"] => {
            #[cfg(target_os = "linux")]
            let keyboards = backend::devices().into_iter().skip(1).collect::<Vec<_>>();
            #[cfg(not(target_os = "linux"))]
            let keyboards = ["系统键盘"];
            return Ok(
                json!({"keyboard":keyboards,"mouse":crate::controls::list(true),"pad":crate::controls::list(false)}),
            );
        }
        ["game", "status"] => {
            let [keyboard, mouse, pad] = s.fullscreen.devices;
            return Ok(
                json!({"enabled":s.fullscreen.enabled,"keyboard":keyboard,"mouse":mouse,"pad":pad,"games":s.fullscreen.games}),
            );
        }
        ["game", rest @ ..] => {
            ensure!(prev.is_some(), "请先完成首次设置");
            match rest {
                [flag @ ("on" | "off")] => s.fullscreen.enabled = *flag == "on",
                ["add", name] => s.fullscreen.add(name)?,
                ["remove", name] => {
                    let i = s
                        .fullscreen
                        .games
                        .iter()
                        .position(|g| g.eq_ignore_ascii_case(name.trim()))
                        .context("该游戏不在列表中")?;
                    s.fullscreen.games.remove(i);
                }
                ["devices", devices @ ..] => {
                    ensure!(
                        !devices.is_empty()
                            && devices
                                .iter()
                                .all(|d| matches!(*d, "keyboard" | "mouse" | "pad")),
                        "请指定 keyboard、mouse 或 pad"
                    );
                    s.fullscreen.devices =
                        ["keyboard", "mouse", "pad"].map(|d| devices.contains(&d));
                }
                _ => bail!("请使用 game status|on|off|add|remove|devices"),
            }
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
                json!({"platform":profile::OS,"configured":prev.is_some(),"root":root,"layers":s.profile.count(),"local_commands":s.commands.values().filter(|c|matches!(c,crate::applications::Local::Script(_))).count(),"applications":s.profile.windows.len(),"gist":s.gist,"matches_last_sync":s.matches_sync(),"backup":s.backup.is_some()}),
            );
        }
        ["config", "get"] => return Ok(serde_json::to_value(&s.profile)?),
        ["config", "default"] => return Ok(serde_json::to_value(Profile::preset(true))?),
        ["config", "reset", "--apply"] => s.reset_keyboard(),
        ["config", "reset"] => bail!(
            "先用 config default 预览；确认后使用 config reset --apply，可用 config restore 撤回"
        ),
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
            let missing = parent.filter(|&k| !profile::modifier(k) && p.find(k).is_none());
            let conflict = p.combo_conflict(&id, None);
            return Ok(
                json!({"trigger":id, "exists":existing.is_some(), "name":existing.map(|i| p.name(i)),
                "missing_parent":missing, "conflict":conflict.is_some(), "available":existing.is_none() && missing.is_none() && conflict.is_none()}),
            );
        }
        ["layer", "options"] => {
            let options = Config::example().kanata.keys.into_iter()
                .filter(|k| profile::editable(k))
                .chain(["spc", "caps", "alt", "super","shift","ctrl"].map(String::from))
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
        ["bind", t, k, "--app", id] => s.bind_app(
            layer(&s.profile, t)?,
            k,
            crate::applications::Target {
                desktop: id.to_string(),
                mode: crate::applications::Mode::Cycle,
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
            let value = if profile::ACTIONS.iter().any(|(name, _)| name == a)
                || crate::controls::validate_chord(a).is_err()
            {
                a.to_string()
            } else {
                format!("shortcut:{a}")
            };
            s.bind(layer(&s.profile, t)?, k, &value, None);
        }
        ["unbind", t, k] => {
            let i = layer(&s.profile, t)?;
            ensure!(!s.profile.get(i, k).is_empty(), "此键位没有绑定");
            s.bind(i, k, "", None);
        }
        ["sync", "apps"] => {
            let catalog = crate::catalog::Catalog::export(&s);
            catalog.validate()?;
            return Ok(json!(catalog));
        }
        ["sync", op @ ("push" | "pull" | "copy-from"), rest @ ..] => {
            let (source, rest) = if *op == "copy-from" {
                let (system, rest) = rest
                    .split_first()
                    .context("请指定来源系统 linux、windows 或 macos")?;
                let (id, _) = profile::sources()
                    .find(|(id, _)| id == system)
                    .context("请指定另一系统 linux、windows 或 macos，同系统下载请用 sync pull")?;
                (Some(id), rest)
            } else {
                (None, rest)
            };
            let pull = *op == "pull" || source.is_some();
            let (rest, apps) = match rest {
                [head @ .., "--apps"] if !pull => (head, true),
                _ => (rest, false),
            };
            let (rest, apply) = match rest {
                [head @ .., "--apply"] if pull => (head, true),
                _ => (rest, false),
            };
            let id = match rest {
                [] => s.gist.clone(),
                ["--new"] if !pull => String::new(),
                [id] if !id.trim().is_empty() && !id.starts_with('-') => id.to_string(),
                _ => bail!(
                    "请使用 sync push [ID|--new] [--apps]、sync pull [ID] [--apply] 或 sync copy-from linux|windows|macos [ID] [--apply]"
                ),
            };
            if !pull {
                ensure!(prev.is_some(), "请先保存配置");
            }
            let token = env::var("TAPFOLD_GIST_TOKEN").unwrap_or_default();
            let (reply, _) = cloud::run(
                if let Some(from) = source {
                    Job::CopyKeys(from)
                } else if pull {
                    Job::Download
                } else if rest == ["--new"] {
                    Job::Create(apps)
                } else {
                    Job::Upload(apps)
                },
                s.clone(),
                id,
                token,
                false,
            )?;
            match reply {
                Reply::Downloaded(id, p, source) if !apply => {
                    let changed = s.profile != p
                        || source
                            .apps
                            .as_ref()
                            .is_some_and(|a| *a != crate::catalog::Catalog::export(&s));
                    return Ok(
                        json!({"gist":id,"changed":changed,"apps":source.apps,"profile":p,"saved":false}),
                    );
                }
                Reply::Downloaded(id, p, baseline) => {
                    baseline.apply(&mut s, id, p);
                }
                Reply::Uploaded(id, p, apps) => {
                    s.uploaded(id, p, apps);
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
