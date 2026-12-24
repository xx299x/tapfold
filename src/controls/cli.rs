use super::{Button, Controls, DeviceLayer, MOUSE, Mode, PAD, set_mapping};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

// Read commands return JSON immediately. Mutations return None to use the
// same profile validation, lock and atomic write as keyboard changes.
pub(crate) fn execute(c: &mut Controls, mouse: bool, args: &[&str]) -> Result<Option<Value>> {
    let buttons = if mouse { MOUSE } else { PAD };
    let button = |name: &str| {
        buttons
            .iter()
            .map(|&(key, _)| key)
            .find(|key| format!("{key:?}").eq_ignore_ascii_case(name))
            .context("未知按键，使用 layer options 查看本设备的按键")
    };
    let triggers = c.layer_keys(mouse);
    let existing = |name: &str| -> Result<Button> {
        let key = button(name)?;
        ensure!(triggers.contains(&key), "找不到此设备键层");
        Ok(key)
    };
    let layer = |name: &str| {
        if name == "base" {
            Ok(None)
        } else {
            existing(name).map(Some)
        }
    };
    let describe = |key: Option<Button>| {
        let meta = key.and_then(|k| c.layers.get(&k));
        let mut row = json!({
            "trigger":key.map_or_else(||"base".to_string(),|b|format!("{b:?}")),
            "name":meta.map_or(if key.is_none(){"基础层"}else{"组合层"},|m|&m.name),
            "bindings":c.bindings.iter().filter(|b|b.button.mouse()==mouse&&b.prefix==key).collect::<Vec<_>>()
        });
        if !mouse {
            row["sticks"] = if key.is_none() {
                json!(c.sticks)
            } else {
                json!(meta.and_then(|m| m.sticks))
            };
        }
        row
    };
    match args {
        ["layer", "list"] => {
            return Ok(Some(json!(
                std::iter::once(None)
                    .chain(triggers.iter().copied().map(Some))
                    .map(describe)
                    .collect::<Vec<_>>()
            )));
        }
        ["layer", "show", key] => return Ok(Some(describe(layer(key)?))),
        ["layer", "options"] => {
            let options=buttons.iter().map(|&(key,name)|{
                let conflict=c.bindings.iter().any(|b|b.button==key&&b.prefix.is_none()&&!b.tap&&b.output!="Fine");
                json!({"trigger":key,"label":name,"exists":triggers.contains(&key),"hold_conflict":conflict})
            }).collect::<Vec<_>>();
            return Ok(Some(json!(options)));
        }
        ["layer", "remove", key] => c.remove_layer(existing(key)?),
        ["layer", "add", key, name]
        | ["layer", "rename", key, name]
        | ["layer", "edit", _, key, name] => {
            let trigger = button(key)?;
            let old = if args[1] == "add" {
                None
            } else {
                Some(existing(args[2])?)
            };
            ensure!(
                old == Some(trigger) || !triggers.contains(&trigger),
                "此按键已有键层"
            );
            ensure!(
                !c.bindings.iter().any(|b| b.button == trigger
                    && b.prefix.is_none()
                    && !b.tap
                    && b.output != "Fine"),
                "该键已绑定持续按住动作，请先改为点按"
            );
            c.put_layer(old, trigger, name.trim().to_owned());
        }
        ["bind", level, key, output, mode] => {
            let tap = match *mode {
                "tap" => true,
                "hold" => false,
                _ => bail!("触发方式为 tap 或 hold"),
            };
            ensure!(!output.trim().is_empty(), "清除动作请使用 unbind");
            ensure!(!mouse || *output != "Fine", "精细模式仅用于手柄");
            set_mapping(c, button(key)?, layer(level)?, output, tap);
        }
        ["unbind", level, key] => {
            let (key, prefix) = (button(key)?, layer(level)?);
            ensure!(
                c.bindings
                    .iter()
                    .any(|b| b.button == key && b.prefix == prefix),
                "按键尚未绑定"
            );
            set_mapping(c, key, prefix, "", false);
        }
        ["sticks", level, left, right] if !mouse => {
            let mode = |s: &str| match s {
                "off" => Ok(Mode::Off),
                "pointer" => Ok(Mode::Pointer),
                "scroll" => Ok(Mode::Scroll),
                _ => bail!("摇杆模式为 off、pointer 或 scroll"),
            };
            let pair = [mode(left)?, mode(right)?];
            if let Some(k) = layer(level)? {
                c.layers
                    .entry(k)
                    .or_insert_with(|| DeviceLayer {
                        name: "组合层".into(),
                        sticks: None,
                    })
                    .sticks = Some(pair);
            } else {
                c.sticks = pair;
            }
        }
        ["sticks", level, "inherit"] if !mouse => {
            if let Some(l) = c.layers.get_mut(&existing(level)?) {
                l.sticks = None;
            }
        }
        ["tuning"] if !mouse => {
            return Ok(Some(
                json!({"dead_zone":c.dead_zone,"speed":c.speed,"curve":c.curve,"scroll":c.scroll,"precision":c.precision,"invert_y":c.invert_y}),
            ));
        }
        ["tuning", key, value] if !mouse => match *key {
            "dead_zone" => c.dead_zone = value.parse()?,
            "speed" => c.speed = value.parse()?,
            "curve" => c.curve = value.parse()?,
            "scroll" => c.scroll = value.parse()?,
            "precision" => c.precision = value.parse()?,
            "invert_y" => c.invert_y = value.parse()?,
            _ => bail!("未知参数，使用 pad tuning 查看可调项"),
        },
        ["starter"] if !mouse => {
            ensure!(
                c.count(false) == 0 && triggers.is_empty(),
                "已有手柄方案，不能覆盖"
            );
            c.starter();
        }
        _ => bail!("设备命令无效，运行 tapfold --help 查看用法"),
    }
    c.validate()?;
    Ok(None)
}
