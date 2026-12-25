use super::Studio;
use crate::applications::Local;
use crate::{
    desktop::{board, key_name},
    profile::{ACTIONS, BASE, MODIFIERS, bindable, combinations, combo_title, editable, held_key},
};
use cpui::{IconName, Ui};

#[derive(Clone, Copy)]
pub(super) enum Output {
    Keyboard,
    Device(usize),
}

// Keep single keys accessible without knowing the action vocabulary.
fn keyboard_outputs() -> &'static [(String, String)] {
    static OUTPUTS: std::sync::LazyLock<Vec<(String, String)>> = std::sync::LazyLock::new(|| {
        let mut choices = vec![(String::new(), "跟随原键".into())];
        for (name, desc) in [
            ("Enter", "回车"),
            ("Delete", "删除"),
            ("Home", "行首"),
            ("End", "行尾"),
            ("Space", "空格"),
            ("Backspace", "退格"),
            ("Tab", "制表"),
            ("Esc", "退出"),
            ("Insert", "插入"),
            ("PageUp", "上翻页"),
            ("PageDown", "下翻页"),
            ("Left", "向左"),
            ("Right", "向右"),
            ("Up", "向上"),
            ("Down", "向下"),
        ] {
            choices.push((format!("shortcut:{name}"), format!("{name} · {desc}")));
        }
        choices.extend(
            ACTIONS
                .iter()
                .skip(1)
                .filter(|(id, _)| {
                    !matches!(
                        *id,
                        "left"
                            | "down"
                            | "up"
                            | "rght"
                            | "home"
                            | "end"
                            | "bspc"
                            | "del"
                            | "ret"
                            | "esc"
                            | "tab"
                            | "pgup"
                            | "pgdn"
                    )
                })
                .map(|(id, name)| (id.to_string(), name.to_string())),
        );
        choices.extend(
            ('A'..='Z')
                .chain('0'..='9')
                .map(|k| k.to_string())
                .chain((1..=12).map(|k| format!("F{k}")))
                .chain(
                    [
                        "Ctrl", "Shift", "Alt", "Win", "Grave", "-", "=", "[", "]", ";", "'", "\\",
                        ",", ".", "/",
                    ]
                    .map(str::to_owned),
                )
                .map(|key| (format!("shortcut:{key}"), key)),
        );
        choices
    });
    &OUTPUTS
}

#[derive(Default)]
pub(super) struct Editor {
    from_space: bool,
    pub(super) combinations: bool,
    search: String,
    details: bool,
    custom: Option<crate::applications::Target>,
    form: Option<LayerForm>,
    capture_issue: Option<(String, Option<usize>)>,
    #[cfg(target_os = "linux")]
    apps: Option<Vec<(String, String)>>,
    picking: Option<(String, String)>,
    mode: Option<(usize, usize, usize)>,
}
struct LayerForm {
    recorded: bool,
    parent: Option<String>,
    editing: Option<usize>,
    name: String,
    trigger: String,
    deleting: bool,
}

fn group_name(trigger: &str) -> String {
    match trigger {
        "base" => "单键".into(),
        "spc" => "空格".into(),
        "menu" => "Menu".into(),
        _ => key_title(trigger),
    }
}
fn parent(p: &crate::profile::Profile, i: usize) -> usize {
    let trigger = p.trigger(i);
    trigger
        .split_once('+')
        .and_then(|(key, _)| p.find(key))
        .unwrap_or(i)
}
fn groups(p: &crate::profile::Profile) -> Vec<(usize, String)> {
    [BASE, 0, 1]
        .into_iter()
        .chain(3..p.count())
        .filter(|&i| parent(p, i) == i)
        .map(|i| (i, group_name(p.trigger(i))))
        .collect()
}
fn variants(p: &crate::profile::Profile, group: usize) -> Vec<(usize, String)> {
    let key = p.trigger(group);
    let mut list = vec![(group, group_name(key))];
    for (combo, label) in combinations(key) {
        if let Some(i) = p.find(&combo) {
            list.push((i, format!("+ {label}")));
        }
    }
    list
}

fn key_title(key: &str) -> String {
    if let Some(title) = combo_title(key) {
        return title.into();
    }
    match key {
        "grv" => "反引号".into(),
        "base" => "单键".into(),
        _ => key_name(key),
    }
}
fn script_command(path: &std::path::Path) -> anyhow::Result<String> {
    let text = path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("文件路径不是 UTF-8"))?;
    anyhow::ensure!(!text.contains(['\n', '\r']), "路径不能包含换行");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let prefix = if path.metadata()?.permissions().mode() & 0o111 != 0 {
            ""
        } else {
            match path.extension().and_then(|s| s.to_str()) {
                Some("sh") => "sh ",
                Some("bash") => "bash ",
                _ => anyhow::bail!("该文件不可执行，请手动填写解释器和路径"),
            }
        };
        Ok(format!("{prefix}'{}'", text.replace('\'', "'\"'\"'")))
    }
    #[cfg(windows)]
    {
        anyhow::ensure!(
            !text.contains(['%', '!', '"']),
            "路径含有命令行特殊字符，请手动填写"
        );
        let prefix = if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ps1"))
        {
            "powershell.exe -NoProfile -File "
        } else {
            ""
        };
        Ok(format!("{prefix}\"{text}\""))
    }
}

impl Studio {
    pub(super) fn script_dialog(&mut self, ui: &mut Ui<'_>) {
        #[cfg(windows)]
        if let Some(result) = ui.file_dialog_outcome("program") {
            if let Some((trigger, key)) = self.edit.picking.take()
                && let cpui::FileDialogOutcome::Chosen([path]) = result
                && let Some(i) = self.draft.profile.find(&trigger)
            {
                let target = crate::applications::Target {
                    desktop: path.display().to_string(),
                    mode: crate::applications::Mode::Cycle,
                    ..Default::default()
                };
                let result = Local::App(target.clone())
                    .validate()
                    .map(|()| self.draft.bind_app(i, &key, target));
                self.report(result, "已选择程序，保存后生效");
            }
            return;
        }
        let Some(result) = ui.file_dialog_outcome("script") else {
            return;
        };
        let Some((trigger, key)) = self.edit.picking.take() else {
            return;
        };
        match result {
            cpui::FileDialogOutcome::Chosen([file]) => {
                let result = script_command(file).and_then(|cmd| {
                    let i = self
                        .draft
                        .profile
                        .find(&trigger)
                        .ok_or_else(|| anyhow::anyhow!("原键层已删除"))?;
                    self.draft.bind(i, &key, "", Some(&cmd));
                    Ok(())
                });
                self.report(result, "已填入命令，请检查后保存");
            }
            cpui::FileDialogOutcome::Unavailable => {
                self.notice("无法打开文件选择器，可以手动填写命令")
            }
            _ => {}
        }
    }

    pub(super) fn start_capture(&mut self, ui: &mut Ui<'_>) {
        ui.clear_focus();
        self.edit.capture_issue = None;
        self.edit.combinations = false;
        let resume = self.engine.is_some();
        if resume {
            self.stop_services(1);
        }
        self.capture = Some(crate::capture::Capture::new(&self.saved.device, resume));
        ui.request_repaint();
    }

    pub(super) fn cancel_capture(&mut self) {
        if self.capture.is_some() {
            self.stop_capture();
            self.edit.form = None;
        }
    }

    fn stop_capture(&mut self) {
        self.output_panel = None;
        if self.capture.take().is_some_and(|capture| capture.resume) {
            self.resume(1);
        }
    }

    fn preview_trigger(&mut self, id: String) {
        let Some(form) = &mut self.edit.form else {
            return;
        };
        let p = &self.draft.profile;
        if let Some(i) = p.find(&id)
            && Some(i) != form.editing
        {
            self.edit.capture_issue = Some((
                format!("{} 已用于「{}」", group_name(&id), p.name(i)),
                Some(i),
            ));
            return;
        }
        let parent = id.split_once('+').map(|(k, _)| k.to_string());
        if let Some(k) = &parent
            && !crate::profile::modifier(k)
            && p.find(k).is_none_or(|i| Some(i) == form.editing)
        {
            self.edit.capture_issue = Some((
                format!("{} 需要先创建「{}」单键层", key_title(&id), group_name(k)),
                None,
            ));
            return;
        }
        if form.editing.is_none()
            && (form.name.is_empty() || form.name == group_name(&form.trigger))
        {
            form.name = group_name(&id);
        }
        form.recorded = true;
        form.trigger = id;
        form.parent = parent;
        form.deleting = false;
    }

    pub(super) fn capture_ui(&mut self, ui: &mut Ui<'_>) {
        use crate::capture::LIMIT;
        let output = self.output_panel;
        let cap = self.capture.as_mut().unwrap();
        let elapsed = cap.started.elapsed();
        if !ui.window_focused() || ui.take_key(cpui::Key::Escape) || elapsed >= LIMIT {
            self.stop_capture();
            if output.is_some() {
                if elapsed >= LIMIT {
                    self.notice("录入超时，原按键未更改");
                }
            } else if elapsed >= LIMIT {
                self.edit.capture_issue = Some(("录入已超时，未更改触发键".into(), None));
            } else {
                self.edit.form = None;
            }
            ui.request_repaint();
            return;
        }
        let result = if output.is_some() {
            cap.poll_keys(ui.input()).and_then(|keys| {
                keys.map(|keys| crate::capture::device_output(&keys))
                    .transpose()
            })
        } else {
            cap.poll(ui.input(), &self.layout.kanata.keys)
        };
        match result {
            Ok(None) => {}
            result => {
                self.stop_capture();
                match (output, result) {
                    (Some(Output::Keyboard), Ok(Some(text))) => {
                        let key = &self.layout.kanata.keys[self.selected];
                        self.draft
                            .bind(self.layer, key, &format!("shortcut:{text}"), None);
                        self.edit.mode = None;
                        self.edit.custom = None;
                        self.edit.details = false;
                    }
                    (Some(Output::Device(index)), Ok(Some(text))) => {
                        self.panel[index].record_output(&mut self.draft.profile.controls, &text);
                    }
                    (Some(_), Err(e)) => self.report(Err(e), ""),
                    (None, Ok(Some(id))) => self.preview_trigger(id),
                    (None, Err(e)) => self.edit.capture_issue = Some((e.to_string(), None)),
                    (_, Ok(None)) => unreachable!(),
                }
                ui.request_repaint();
                return;
            }
        }
        ui.clear_focus();
        for key in [cpui::Key::Space, cpui::Key::Tab, cpui::Key::Enter] {
            ui.take_key(key);
        }
        ui.request_repaint_after(std::time::Duration::from_millis(12));
        let label = cap.preview();
        let accent = ui.theme().accent;
        let muted = ui.theme().muted;
        let mut manual = false;
        let mut cancel = false;
        ui.column().fill().justify_center().items_center().gap(16).children(|ui| {
            ui.card().w(600).p(28).gap(20).children(|ui| {
                ui.row().w_fill().items_center().gap(10).children(|ui| {
                    ui.icon(IconName::Keyboard).size(22).text_color(accent);
                    ui.heading(if output.is_some() {"按下要输出的键盘按键"} else {"按下要用的触发键"});
                    ui.spacer();
                    ui.text(format_args!("{} 秒", LIMIT.as_secs()-elapsed.as_secs())).muted();
                });
                ui.row().w_fill().h(92).justify_center().items_center().rounded(12).bg(muted).children(|ui| {
                    ui.text(if label.is_empty() { "等待按键…" } else { &label }).text_size(24).font_semibold();
                });
                ui.text(if matches!(output,Some(Output::Keyboard)) {"按下一个键或组合键，例如 Enter 或 Ctrl + Shift + P。松开后填入草稿，保存后生效。"} else if output.is_some() { "按下 Enter、Delete、Home 等单键，或同时按下组合键。录入后可设置点按或持续按住。" } else if cap.window_only() {
                    "当前只有窗口按键可用。按一个键，或先按住修饰键再按触发键。系统快捷键可手动选择。"
                } else {
                    "单键直接按下再松开。组合层先按住触发键，再按修饰键，例如空格 + Alt。松开后预览。"
                }).w_fill();
                ui.text(if cap.resume { "键盘映射已暂停，结束录入后自动恢复。" } else { "仅在当前窗口录入。切走窗口会取消。" }).muted().w_fill();
                ui.row().w_fill().items_center().gap(12).children(|ui| {
                    cancel = ui.button("取消录入").ghost().clicked();
                    ui.text("Esc").text_sm().muted();
                    ui.spacer();
                    if output.is_none() {manual = ui.button("手动选择").outline().clicked();}
                });
            });
        });
        if manual || cancel {
            self.stop_capture();
            if cancel {
                self.edit.form = None;
            } else if let Some(form) = &mut self.edit.form {
                form.recorded = false;
            }
            ui.request_repaint();
        }
    }

    pub(super) fn open_form(&mut self, editing: Option<usize>) {
        self.edit.capture_issue = None;
        let p = &self.draft.profile;
        let trigger = editing
            .map(|i| p.trigger(i))
            .or_else(|| {
                self.layout
                    .kanata
                    .keys
                    .iter()
                    .map(String::as_str)
                    .find(|k| editable(k) && p.find(k).is_none())
            })
            .unwrap_or("")
            .into();
        self.edit.form = Some(LayerForm {
            recorded: false,
            editing,
            parent: editing.and_then(|i| {
                if p.trigger(i) == "caps+spc" && (self.edit.from_space || self.layer == 0) {
                    Some("spc".into())
                } else {
                    p.trigger(i).split_once('+').map(|(k, _)| k.to_owned())
                }
            }),
            trigger,
            name: editing.map(|i| p.name(i).to_owned()).unwrap_or_default(),
            deleting: false,
        });
    }
    fn layer_form(&mut self, ui: &mut Ui<'_>) {
        let Some(mut form) = self.edit.form.take() else {
            return;
        };
        if let Some((issue, existing)) = self.edit.capture_issue.take() {
            let mut keep = true;
            ui.card().w_fill().gap(16).p(22).children(|ui| {
                ui.heading(&issue);
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    if ui.button("取消").ghost().clicked() {
                        keep = false;
                    }
                    ui.spacer();
                    if let Some(i) = existing
                        && ui.button("查看已有层").outline().clicked()
                    {
                        self.layer = i;
                        self.edit = Default::default();
                        keep = false;
                    }
                    if ui.button("手动选择").outline().clicked() {
                        form.recorded = false;
                        self.edit.form = Some(form);
                        keep = false;
                    } else if ui.button("重新录入").primary().clicked() {
                        self.edit.form = Some(form);
                        self.start_capture(ui);
                        keep = false;
                    } else if keep {
                        self.edit.form = Some(form);
                        self.edit.capture_issue = Some((issue, existing));
                    }
                });
            });
            return;
        }
        let mut record = false;
        let mut keep = true;
        ui.card().w_fill().gap(16).p(22).children(|ui| {
            let p = &self.draft.profile;
            ui.heading(if form.editing.is_some() {
                "编辑键层"
            } else {
                "新增键层"
            });
            let mut combo = form.parent.is_some();
            ui.row().items_center().gap(12).children(|ui| {
                if form.recorded {
                    ui.text("已识别").muted();
                    ui.heading(group_name(&form.trigger));
                    if ui.button("手动选择").ghost().clicked() {
                        form.recorded = false;
                    }
                } else {
                    ui.text("触发方式").muted();
                    ui.tabs(&mut combo, &[(false, "单键层"), (true, "组合层")]);
                }
                record = ui
                    .button(if form.recorded {
                        "重新录入"
                    } else {
                        "按键录入"
                    })
                    .icon(IconName::Keyboard)
                    .outline()
                    .clicked();
            });
            let mut unavailable = false;
            ui.row().w_fill().items_center().gap(12).children(|ui| {
                let auto_name = form.editing.is_none()
                    && (form.name.is_empty() || form.name == group_name(&form.trigger));
                let previous = form.trigger.clone();
                if !form.recorded && combo {
                    let mut parents: Vec<_> = groups(p)
                        .into_iter()
                        .filter(|(i, _)| {
                            Some(*i) != form.editing && !combinations(p.trigger(*i)).is_empty()
                        })
                        .map(|(i, label)| (p.trigger(i).to_owned(), label))
                        .collect();
                    if p.find("super").is_none() {
                        parents.push(("super".into(), "Super".into()));
                    }
                    let parent = form.parent.get_or_insert_with(|| {
                        let key = p.trigger(parent(p, self.layer));
                        if parents.iter().any(|(k, _)| k == key) {
                            key.to_owned()
                        } else {
                            "spc".into()
                        }
                    });
                    ui.text("触发键");
                    ui.select(parent, &parents).w(144);
                    let options: Vec<_> = combinations(parent)
                        .into_iter()
                        .map(|(k, title)| {
                            let in_use = p.find(&k).is_some_and(|i| Some(i) != form.editing);
                            (
                                k,
                                if in_use {
                                    format!("{title}（已使用）")
                                } else {
                                    title.to_owned()
                                },
                            )
                        })
                        .collect();
                    if !options.iter().any(|(k, _)| *k == form.trigger) {
                        form.trigger = options
                            .iter()
                            .find(|(k, _)| p.find(k).is_none() || p.find(k) == form.editing)
                            .or(options.first())
                            .map(|o| o.0.clone())
                            .unwrap_or_default();
                    }
                    ui.text("+");
                    ui.select(&mut form.trigger, &options).w(164);
                    unavailable = p
                        .find(&form.trigger)
                        .is_some_and(|i| Some(i) != form.editing);
                } else if !form.recorded {
                    form.parent = None;
                    let keys: Vec<_> = self
                        .layout
                        .kanata
                        .keys
                        .iter()
                        .map(String::as_str)
                        .filter(|k| editable(k))
                        .chain(["alt", "super"])
                        .filter(|k| p.find(k).is_none() || p.find(k) == form.editing)
                        .map(|k| (k.to_owned(), key_title(k)))
                        .collect();
                    if !keys.iter().any(|(k, _)| *k == form.trigger) {
                        form.trigger = keys.first().map(|v| v.0.clone()).unwrap_or_default();
                    }
                    ui.text("触发键");
                    ui.combobox(&mut form.trigger, &keys).w(172);
                }
                if auto_name && previous != form.trigger {
                    form.name = if combo {
                        combo_title(&form.trigger).unwrap_or_default().into()
                    } else {
                        String::new()
                    };
                }
                ui.text("层名");
                ui.text_input(&mut form.name)
                    .w_fill()
                    .placeholder("例如  应用启动");
            });
            let error = if unavailable {
                Some("组合已存在，请返回组合层查看或编辑。".into())
            } else if !form.name.trim().is_empty() {
                p.check_layer(&form.trigger, &form.name, form.editing)
                    .err()
                    .map(|e| e.to_string())
            } else {
                None
            };
            if let Some(reason) = &error {
                let danger = ui.theme().danger;
                ui.text(reason).text_color(danger).w_fill();
            } else {
                ui.text(if combo {
                    "先按住触发键，再按住组合键。右侧修饰键已有动作时，使用左侧切层。"
                } else {
                    "轻按保留原键，按住再按其他键触发映射。可在基础层修改轻按动作。"
                })
                .w_fill()
                .muted();
            }
            let can_grave =
                (!form.recorded || form.trigger == "grv") && !combo && p.find("grv").is_none();
            let danger = ui.theme().danger;
            if form.deleting {
                ui.text("删除后，整层映射和对应的本机命令都会移除。保存前可撤销。")
                    .w_fill()
                    .text_color(danger);
            }
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                if let Some(i) = form.editing {
                    if ui
                        .button(if form.deleting {
                            "确认删除"
                        } else {
                            "删除此层"
                        })
                        .danger()
                        .clicked()
                    {
                        if form.deleting {
                            let result = self.draft.remove_layer(i);
                            keep = result.is_err();
                            self.layer = 0;
                            self.report(result, "已移除键层，保存后生效");
                        } else {
                            form.deleting = true;
                        }
                    }
                } else if can_grave && ui.button("使用反引号指针模板").outline().clicked()
                {
                    let result = self.draft.profile.grave().map(|i| self.layer = i);
                    keep = result.is_err();
                    self.report(result, "已添加指针层，可继续绑定应用和命令");
                }
                ui.spacer();
                if ui.button("取消").ghost().clicked() {
                    keep = false;
                }
                if !form.deleting
                    && ui
                        .button(if form.editing.is_some() {
                            "完成"
                        } else {
                            "创建键层"
                        })
                        .primary()
                        .disabled(
                            error.is_some()
                                || form.name.trim().is_empty()
                                || form.trigger.is_empty(),
                        )
                        .clicked()
                {
                    let result = match form.editing {
                        Some(i) => self.draft.edit_layer(i, &form.trigger, &form.name),
                        None => self
                            .draft
                            .profile
                            .add(&form.trigger, &form.name)
                            .map(|i| self.layer = i),
                    };
                    keep = result.is_err();
                    if !keep {
                        self.edit.from_space = form.parent.as_deref() == Some("spc");
                        self.edit.search.clear();
                        if let Some(i) = form.editing {
                            self.layer = i;
                        }
                    }
                    self.report(result, "键层已更新，保存后生效");
                }
            });
        });
        if keep {
            self.edit.form = Some(form);
            if record {
                self.start_capture(ui);
            }
        } else {
            ui.request_repaint();
        }
    }
    pub(super) fn open_combo(&mut self, group: usize, trigger: &str) {
        let p = &self.draft.profile;
        self.edit = Editor {
            from_space: group == 0,
            ..Default::default()
        };
        if let Some(i) = p.find(trigger) {
            self.layer = i;
        } else {
            self.edit.form = Some(LayerForm {
                recorded: false,
                parent: Some(p.trigger(group).to_owned()),
                editing: None,
                trigger: trigger.into(),
                name: combo_title(trigger).unwrap_or_default().into(),
                deleting: false,
            });
        }
        self.message.clear();
    }

    fn manage_combos(&mut self, ui: &mut Ui<'_>, group: usize) {
        let key = self.draft.profile.trigger(group).to_owned();
        ui.card().w_fill().p(20).gap(14).children(|ui| {
            ui.row().w_fill().items_center().children(|ui| {
                ui.heading(format_args!("{} 的组合层", group_name(&key)));
                ui.spacer();
                if ui.button("返回键盘").ghost().clicked() {
                    self.edit.combinations = false;
                }
            });
            ui.text(format_args!(
                "先按住{}，再按住组合键进入对应层。松开组合键即可返回。",
                group_name(&key)
            ))
            .muted()
            .w_fill();
            for (trigger, modifier) in combinations(&key) {
                ui.row().w_fill().gap(14).items_center().children(|ui| {
                    ui.text(format_args!("{}  +  {modifier}", group_name(&key)))
                        .font_semibold()
                        .w(172);
                    let p = &self.draft.profile;
                    if let Some(i) = p.find(&trigger) {
                        let side = if p.reserved_right(group, modifier).is_some() {
                            format!("  ·  仅左 {modifier}")
                        } else {
                            String::new()
                        };
                        ui.text(format_args!(
                            "{}  ·  {} 项{side}",
                            p.name(i),
                            p.map(i).len()
                        ))
                        .muted()
                        .w_fill()
                        .truncate();
                        if ui.button("编辑层").ghost().clicked() {
                            self.edit.combinations = false;
                            self.open_form(Some(i));
                        }
                        if ui.button("查看按键").outline().clicked() {
                            self.open_combo(group, &trigger);
                        }
                    } else {
                        if let Some((base, k)) = p.combo_conflict(&trigger, None) {
                            ui.text(format_args!(
                                "{} 的 {} 已绑定",
                                group_name(base),
                                key_title(k)
                            ))
                            .muted();
                            ui.spacer();
                            if ui.button("查看冲突").outline().clicked() {
                                self.layer = p.find(base).unwrap();
                                self.selected = self
                                    .layout
                                    .kanata
                                    .keys
                                    .iter()
                                    .position(|key| key == k)
                                    .unwrap();
                                self.edit = Editor::default();
                            }
                            return;
                        }
                        if p.reserved_right(group, modifier).is_some() {
                            ui.text(format_args!("右 {modifier} 已绑定，使用左 {modifier} 切层"))
                                .muted();
                        }
                        ui.spacer();
                        if ui
                            .button(format_args!("添加 {modifier}"))
                            .icon(IconName::Plus)
                            .outline()
                            .clicked()
                        {
                            self.open_combo(group, &trigger);
                        }
                    }
                });
            }
        });
    }

    pub(super) fn search_bindings(&mut self, ui: &mut Ui<'_>) {
        if ui
            .text_input(&mut self.edit.search)
            .icon(IconName::Search)
            .clearable()
            .placeholder("搜索全部映射")
            .w(192)
            .changed()
        {
            self.edit.form = None;
            self.edit.combinations = false;
        }
    }
    pub(super) fn layer_sidebar(&mut self, ui: &mut Ui<'_>) {
        use crate::sidebar::{self, Action, Entry, Options};
        let p = &self.draft.profile;
        if self.layer >= p.count() {
            self.layer = 0;
            self.edit = Editor::default();
        }
        let mut entries = Vec::new();
        for (i, _) in groups(p) {
            for (id, label) in variants(p, i) {
                // The two-way Space + Caps trigger should occupy only one slot.
                if i == 1 && p.trigger(id) == "caps+spc" {
                    continue;
                }
                entries.push(Entry {
                    id,
                    name: p.name(id).to_owned(),
                    trigger: if id == BASE {
                        String::new()
                    } else if id != i {
                        label
                    } else if p.trigger(i) == "caps" {
                        "Caps".into()
                    } else {
                        group_name(p.trigger(i))
                    },
                    nested: id != i,
                });
            }
        }
        let group = if p.trigger(self.layer) == "caps+spc" {
            0
        } else {
            parent(p, self.layer)
        };
        let options = Options {
            edit: self.layer > BASE,
            combos: !combinations(p.trigger(group)).is_empty(),
            ..Default::default()
        };
        match sidebar::show(ui, &entries, self.layer, options) {
            Some(Action::Select(i)) => {
                self.layer = i;
                self.edit = Editor::default();
                self.message.clear();
            }
            Some(Action::Combos) => {
                self.edit.combinations = !self.edit.combinations;
                self.edit.form = None;
                self.edit.search.clear();
            }
            Some(Action::Edit) => self.open_form(Some(self.layer)),
            Some(Action::Add) => {
                self.open_form(None);
                self.start_capture(ui);
            }
            _ => {}
        }
    }
    pub(super) fn editor(&mut self, ui: &mut Ui<'_>) {
        let p = &self.draft.profile;
        let group = if p.trigger(self.layer) == "caps+spc" {
            0
        } else {
            parent(p, self.layer)
        };
        if self.capture.is_some() {
            return;
        }
        if self.edit.form.is_some() {
            self.edit.combinations = false;
            self.layer_form(ui);
            return;
        }
        if self.edit.combinations {
            self.manage_combos(ui, group);
            return;
        }
        let p = &self.draft.profile;
        let trigger = p.trigger(self.layer);
        if !self.edit.search.trim().is_empty() {
            self.results(ui);
            return;
        }
        let icons = p
            .map(self.layer)
            .iter()
            .filter_map(|(key, action)| {
                let id = crate::windows::reference(action)?;
                let app = &self.draft.favorites.get(id)?.target;
                Some((key.as_str(), self.windows.image(&app.icon_key())?.clone()))
            })
            .collect();
        board(ui, &self.layout.kanata, &mut self.selected, &icons, |key| {
            if held_key(trigger, key) {
                return Some("按住");
            }
            if p.transition(self.layer, key).is_some() {
                return Some("切层");
            }
            let action = p.get(self.layer, key);
            if !action.is_empty() {
                return Some(if action == "local" {
                    match self.draft.commands.get(&format!("{trigger}:{key}")) {
                        Some(Local::App(app)) => crate::windows::label(app),
                        Some(Local::Script(cmd)) => {
                            match cmd.strip_prefix("/usr/bin/tapfold desktop action ") {
                                Some("left") => "左移",
                                Some("right") => "右移",
                                Some("up") => "上移",
                                Some("down") => "下移",
                                Some("above") => "置顶",
                                Some("fit") => "缩放",
                                Some("next-monitor") => "换屏",
                                Some("notify-open") => "通知",
                                Some("notify-dismiss") => "关通知",
                                Some(_) => "定位",
                                None => "命令",
                            }
                        }
                        None => "待设置",
                    }
                } else {
                    action
                        .strip_prefix("shortcut:")
                        .unwrap_or_else(|| self.draft.action_name(action))
                });
            }
            if self.layer == BASE && p.find(key).is_some() {
                return Some("长按层");
            }
            None
        });
        self.inspector(ui);
    }
    fn results(&mut self, ui: &mut Ui<'_>) {
        let needle = self.edit.search.trim().to_lowercase();
        let p = &self.draft.profile;
        let mut pick = None;
        let mut count = 0;
        for i in 0..p.count() {
            let trigger = p.trigger(i);
            for (j, key) in self.layout.kanata.keys.iter().enumerate() {
                let action = p.get(i, key);
                if action.is_empty() {
                    continue;
                }
                let detail = action
                    .strip_prefix("shortcut:")
                    .unwrap_or_else(|| self.draft.action_name(action));
                let extra = crate::windows::reference(action)
                    .and_then(|id| self.draft.favorites.get(id))
                    .map_or("", |f| &f.target.desktop);
                let combo = if i == BASE {
                    key_name(key)
                } else {
                    format!("{} + {}", key_title(trigger), key_name(key))
                };
                if !format!("{} {combo} {detail} {extra} {action}", p.name(i))
                    .to_lowercase()
                    .contains(&needle)
                {
                    continue;
                }
                count += 1;
                ui.key((i, j), |ui| {
                    ui.row().w_fill().items_center().gap(14).children(|ui| {
                        ui.text(p.name(i)).w(110).muted().truncate();
                        ui.text(combo).w(172).font_semibold().truncate();
                        ui.text(detail).w_fill().truncate();
                        if ui
                            .button("定位")
                            .outline()
                            .icon_end(IconName::ArrowRight)
                            .clicked()
                        {
                            pick = Some((i, j));
                        }
                    });
                });
            }
        }
        if count == 0 {
            ui.text("没有符合条件的映射，试试按键、应用名或动作名称。")
                .muted();
        }
        if let Some((i, j)) = pick {
            self.layer = i;
            self.selected = j;
            self.edit.search.clear();
            self.edit.from_space = false;
            ui.request_repaint();
        }
    }
    fn window_target(&mut self, ui: &mut Ui<'_>, i: usize, key: &str, action: &str) {
        use crate::windows::{self, ADD};
        if let Some(id) = windows::reference(action)
            && let Some(f) = self.draft.favorites.get(id)
            && let Some(icon) = self.windows.image(&f.target.icon_key())
        {
            ui.image(icon).size(27, 27);
        }
        let mut choices = vec![
            (String::new(), "搜索应用、收藏或窗口标题".to_string()),
            (ADD.into(), "收藏前台窗口".into()),
        ];
        choices.extend(
            self.draft
                .choices()
                .into_iter()
                .map(|(action, name)| (action, format!("收藏  ·  {name}"))),
        );
        choices.extend(self.windows.running_choices());
        #[cfg(target_os = "linux")]
        {
            let apps = self
                .edit
                .apps
                .get_or_insert_with(crate::applications::gnome::apps);
            choices.extend(
                apps.iter()
                    .filter(|(id, _)| !id.is_empty())
                    .map(|(id, name)| (format!("desktop:{id}"), format!("已安装  ·  {name}"))),
            );
            choices.push(("custom".into(), "自定义窗口匹配".into()));
        }
        let mut value = if self.edit.custom.is_some() {
            "custom".to_string()
        } else if windows::action(action) {
            action.to_owned()
        } else {
            String::new()
        };
        if ui.combobox(&mut value, &choices).w_fill().changed() && !value.is_empty() {
            self.edit.details = false;
            self.edit.custom = None;
            if windows::action(&value) {
                self.draft.bind(i, key, &value, None);
            } else if let Some(id) = value.strip_prefix("running:") {
                let result = self.windows.choose(&mut self.draft, i, key, id);
                if let Err(e) = result {
                    self.report(Err(e), "");
                }
            } else if let Some(id) = value.strip_prefix("desktop:") {
                self.draft.bind_app(
                    i,
                    key,
                    crate::applications::Target {
                        desktop: id.into(),
                        mode: crate::applications::Mode::Cycle,
                        ..Default::default()
                    },
                );
            } else if value == "custom" {
                self.edit.details = true;
                self.edit.custom = Some(Default::default());
            }
        }
        if ui.button("刷新").small().ghost().clicked() {
            self.windows.refresh();
            #[cfg(target_os = "linux")]
            {
                self.edit.apps = None;
            }
        }
        if let Some(id) = windows::reference(action)
            && let Some(f) = self.draft.favorites.get_mut(id)
        {
            let mut mode = f.target.behavior();
            super::window_panel::behavior(ui, &mut mode, !f.target.window.is_empty());
            if let Some(mode) = mode {
                f.target.set_behavior(mode);
            }
        }
        if windows::reference(action).is_some()
            && ui
                .button(if self.edit.details {
                    "收起"
                } else {
                    "高级设置"
                })
                .outline()
                .clicked()
        {
            self.edit.details = !self.edit.details;
        }
        #[cfg(windows)]
        if ui.button("选程序").outline().clicked() {
            self.edit.picking = Some((self.draft.profile.trigger(i).into(), key.to_owned()));
            ui.show_file_dialog("program", cpui::FileDialog::open_file());
        }
    }

    fn window_details(&mut self, ui: &mut Ui<'_>, i: usize, key: &str) {
        let old = crate::windows::reference(self.draft.profile.get(i, key))
            .and_then(|id| self.draft.favorites.get(id));
        let Some(mut app) = self
            .edit
            .custom
            .clone()
            .or_else(|| old.map(|f| f.target.clone()))
        else {
            ui.text("请在窗口管理页关联本机应用。").muted();
            return;
        };
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            #[cfg(target_os = "linux")]
            {
                if self.edit.custom.is_some() {
                    let mut choice = Some(app.mode);
                    super::window_panel::behavior(ui, &mut choice, false);
                    if let Some(mode) = choice {
                        app.mode = mode;
                    }
                }
                ui.text_input(&mut app.class)
                    .w_fill()
                    .placeholder("窗口类名");
            }
            ui.text_input(&mut app.title)
                .w_fill()
                .placeholder("标题包含（可选，仅本机）");
        });
        #[cfg(target_os = "linux")]
        ui.text_input(&mut app.command)
            .w_fill()
            .placeholder("自定义启动命令（可选，仅本机）");
        if self.edit.custom.is_some() {
            if ui
                .button("使用此匹配")
                .outline()
                .disabled(Local::App(app.clone()).validate().is_err())
                .clicked()
            {
                self.draft.bind_app(i, key, app);
                self.edit.custom = None;
            } else {
                self.edit.custom = Some(app);
            }
            return;
        }
        ui.text("修改会改用应用匹配，影响引用同一收藏的所有按键。")
            .muted()
            .text_sm();
        if old.is_some_and(|f| app != f.target) {
            app.window.clear();
            self.draft.edit_app(i, key, app);
        }
    }
    fn inspector(&mut self, ui: &mut Ui<'_>) {
        let selected = self.layout.kanata.keys[self.selected].clone();
        let key = &selected;
        let i = self.layer;
        let p = &self.draft.profile;
        let trigger = p.trigger(i).to_owned();
        let title = if i == BASE {
            key_name(key)
        } else {
            format!("{}  +  {}", key_title(&trigger), key_name(key))
        };
        let action = p.get(i, key).to_string();
        let slot = format!("{trigger}:{key}");
        let accent = ui.theme().accent;
        if let Some((modifier, _, _)) = MODIFIERS
            .iter()
            .find(|(_, _, sides)| sides.contains(&key.as_str()))
        {
            let combo = format!("{trigger}+{modifier}");
            if let Some(title) = combo_title(&combo) {
                let exists = p.find(&combo).is_some();
                let mut open = false;
                ui.card().w_fill().p(16).gap(10).children(|ui| {
                    ui.row().w_fill().items_center().gap(14).children(|ui| {
                        ui.heading(title);
                        ui.text(if !action.is_empty() {
                            "此键保留原动作，左侧修饰键可用于切层"
                        } else if exists {
                            "按住进入组合层"
                        } else {
                            "可设置成组合层触发键"
                        })
                        .muted();
                        ui.spacer();
                        open = ui
                            .button(if exists {
                                "查看组合层"
                            } else {
                                "创建组合层"
                            })
                            .outline()
                            .clicked();
                    });
                });
                if open {
                    self.open_combo(i, &combo);
                    return;
                }
                if !bindable(key) {
                    return;
                }
            }
        }
        let blocked = held_key(trigger.as_ref(), key)
            || !bindable(key)
            || (p.transition(i, key).is_some()
                && !matches!(key.as_str(), "rctl" | "rmet" | "ralt"));
        let mut hint = if !blocked && p.transition(i, key).is_some() {
            "绑定右侧修饰键后，仅左侧用于切层。清除动作可恢复双侧切层。"
        } else if i == BASE && key == "caps" {
            if action.is_empty() {
                "轻按切换大小写，长按进入窗口层。"
            } else {
                "清除后轻按恢复大小写切换，长按仍进入窗口层。"
            }
        } else if i == BASE && p.find(key).is_some() {
            "清除后轻按恢复原键，长按层不变。"
        } else {
            ""
        };
        ui.card().w_fill().gap(12).p(16).children(|ui| {
            ui.row().w_fill().items_center().gap(12).children(|ui| {
                ui.icon(IconName::Keyboard).size(20).text_color(accent);
                if blocked {
                    ui.heading(key_name(key));
                    hint = if *key == trigger {
                        "这是当前层的触发键。切换到基础层可编辑轻按动作。"
                    } else {
                        "这是系统保留键，请选择其他按键。"
                    };
                    return;
                }
                ui.heading(&title);
                ui.spacer();
                if ui.button("录入按键").icon(IconName::Keyboard).outline().clicked() {
                    self.output_panel=Some(Output::Keyboard);
                    self.start_capture(ui);
                }
                if !self.edit.mode.is_some_and(|(l,k,_)|l==i && k==self.selected){self.edit.details=false;self.edit.custom=None;}
                let mut mode = match self.edit.mode {
                    Some((l, k, m)) if l == i && k == self.selected => m,
                    _ if crate::windows::action(&action)=>3,
                    _ if action == "local" => 2,
                    _ if action.starts_with("shortcut:") && !keyboard_outputs().iter().any(|(k,_)|k==&action) => 1,
                    _ => 0,
                };
                ui.select(
                    &mut mode,
                    &[(0, "按键与动作"), (1, "快捷键"), (2, "本机命令"),(3,"窗口管理")],
                )
                .w(122);
                if mode!=3 { self.edit.custom=None; self.edit.details=false; }
                self.edit.mode = Some((i, self.selected, mode));
                if ui
                    .button("清除")
                    .ghost()
                    .disabled(action.is_empty())
                    .clicked()
                {
                    self.draft.bind(i, key, "", None);
                    self.edit.mode = None;
                }
            });
            if !blocked && let Some((_,_,mode))=self.edit.mode {
                ui.row().w_fill().items_center().gap(12).children(|ui|{
                match mode {
                    0 => {
                        let choices = keyboard_outputs();
                        let mut value = if choices.iter().any(|(v,_)|v==&action) {action.clone()} else {
                            choices.iter().find(|(v,_)|v.starts_with("shortcut:") && crate::profile::output(v).is_ok_and(|out|out==action)).map(|(v,_)|v.clone()).unwrap_or_default()
                        };
                        if ui.combobox(&mut value, choices).w_fill().changed() {
                            self.draft.bind(i,key,&value,None);
                        }
                        for name in ["Enter","Delete","Home"] {
                            if ui.button(name).small().outline().clicked() {
                                self.draft.bind(i,key,&format!("shortcut:{name}"),None);
                            }
                        }
                    }
                    1 => {
                        let mut text = action.strip_prefix("shortcut:").unwrap_or("").to_owned();
                        if ui
                            .text_input(&mut text)
                            .w_fill()
                            .placeholder("Ctrl+Shift+P")
                            .changed()
                        {
                            self.draft.bind(i, key, &format!("shortcut:{text}"), None);
                        }
                        if !text.is_empty() && crate::controls::validate_chord(&text).is_err() {
                            hint = "请按键录入，或用 + 连接按键，例如 Ctrl+Shift+P。";
                        }
                    }
                    3=>{
                        self.window_target(ui,i,key,&action);
                        if crate::windows::reference(&action).is_some_and(|id|!self.draft.favorites.contains_key(id)) {
                            hint="待关联。选择本机应用或运行中的窗口后，引用这项收藏的所有键位一起生效。";
                        }
                    }
                    _ => {
                        let mut cmd = match self.draft.commands.get(&slot){Some(Local::Script(cmd))=>cmd.clone(), _=>String::new()};
                        if ui
                            .text_input(&mut cmd)
                            .w_fill()
                            .placeholder(if cfg!(windows) {
                                r#"例如  C:\Tools\launch.cmd"#
                            } else {
                                "例如  sh ~/bin/launch.sh"
                            })
                            .changed()
                        {
                            self.draft.bind(i, key, "", Some(&cmd));
                        }
                        if ui.button("选文件").outline().icon(IconName::FolderOpen).clicked(){
                            self.edit.picking=Some((trigger.clone(),key.clone()));
                            ui.show_file_dialog("script",cpui::FileDialog::open_file());
                        }
                        hint = if action=="local" && !self.draft.commands.contains_key(&slot) {"此键尚未设置本机命令，暂不触发。可选文件或填写可信命令，命令内容不会上传。"}else if cfg!(windows) {
                            "使用 cmd.exe 执行。只填写可信命令，命令内容不会上传。"
                        } else {
                            "使用 /bin/sh 执行。只填写可信命令，命令内容不会上传。"
                        };
                    }
                }

                });
            }
            if self.edit.mode==Some((i,self.selected,3)) && !blocked && self.edit.details {
                self.window_details(ui,i,key);
            }
            if !hint.is_empty() {ui.text(hint).text_sm().muted().w_fill();}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    #[test]
    fn layer_picker_previews_then_cancels_without_writing() -> anyhow::Result<()> {
        use crate::capture::{Capture, LIMIT};
        use cpui::{App, Context, Key, Offscreen, Shortcut, Theme};
        let temp = tempfile::tempdir()?;
        let mut studio = Studio::load(temp.path().into())?;
        studio.onboarding = None;
        let mut ctx = Context::new(Theme::light());
        let mut target = Offscreen::new(1040., 740., 1.)?;
        let mut pick = |studio: &mut Studio, shortcut, focused, timeout| {
            studio.open_form(None);
            let mut cap = Capture::new("auto", false);
            if timeout {
                cap.started -= LIMIT;
            }
            studio.capture = Some(cap);
            ctx.set_window_focused(focused);
            ctx.input.push_shortcut(shortcut);
            ctx.frame(&mut target, studio);
            assert!(studio.capture.is_none());
            assert!(!studio.dirty());
        };
        pick(&mut studio, Shortcut::new(Key::Space).alt(), true, false);
        let form = studio.edit.form.as_ref().unwrap();
        assert!(form.recorded);
        assert_eq!(form.trigger, "spc+alt");
        assert_eq!(form.parent.as_deref(), Some("spc"));
        pick(&mut studio, Shortcut::new(Key::F8), true, false);
        assert_eq!(studio.edit.form.as_ref().unwrap().trigger, "f8");
        pick(&mut studio, Shortcut::new(Key::Space), true, false);
        assert_eq!(studio.edit.capture_issue.as_ref().unwrap().1, Some(0));
        pick(&mut studio, Shortcut::new(Key::Escape), true, false);
        assert!(studio.edit.form.is_none());
        pick(&mut studio, Shortcut::new(Key::F8), true, true);
        assert!(studio.edit.capture_issue.is_some());
        pick(&mut studio, Shortcut::new(Key::F8), false, false);
        assert!(studio.edit.form.is_none());
        assert!(crate::profile::State::load(temp.path())?.is_none());
        assert!(studio.close_requested(cpui::Window::MAIN));
        Ok(())
    }

    #[test]
    fn combine_variants_under_physical_triggers() {
        let mut p = crate::profile::Profile::preset(true);
        p.add("menu", "通讯").unwrap();
        for (key, name) in p.combinations().collect::<Vec<_>>() {
            if p.find(key).is_none() {
                p.add(key, name).unwrap();
            }
        }
        assert!(p.find("spc+alt").is_some());
        assert!(p.find("menu+ctrl").is_some());
        assert_eq!(groups(&p).len(), 9);
        let shared = p.find("caps+spc").unwrap();
        for i in [0, 1] {
            assert!(variants(&p, i).iter().any(|(v, _)| *v == shared));
        }
        for i in 0..p.count() {
            assert!(variants(&p, parent(&p, i)).iter().any(|(v, _)| *v == i));
        }
    }
}
