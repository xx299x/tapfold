use super::Studio;
use crate::applications::Local;
use crate::{
    desktop::{board, key_name},
    profile::{
        ACTIONS, BASE, MODIFIERS, bindable, combinations, combo_title, editable, held_key, label,
    },
};
use cpui::{IconName, Ui};

#[derive(Default)]
pub(super) struct Editor {
    from_space: bool,
    pub(super) combinations: bool,
    search: String,
    details: bool,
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

    fn start_capture(&mut self, ui: &mut Ui<'_>) {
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
            && k != "super"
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
        let cap = self.capture.as_mut().unwrap();
        let elapsed = cap.started.elapsed();
        if !ui.window_focused() || ui.take_key(cpui::Key::Escape) || elapsed >= LIMIT {
            self.stop_capture();
            if elapsed >= LIMIT {
                self.edit.capture_issue = Some(("录入已超时，未更改触发键".into(), None));
            } else {
                self.edit.form = None;
            }
            ui.request_repaint();
            return;
        }
        match cap.poll(ui.input(), &self.layout.kanata.keys) {
            Ok(None) => {}
            result => {
                self.stop_capture();
                match result {
                    Ok(Some(id)) => self.preview_trigger(id),
                    Err(e) => self.edit.capture_issue = Some((e.to_string(), None)),
                    Ok(None) => unreachable!(),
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
                    ui.heading("按下要用的触发键");
                    ui.spacer();
                    ui.text(format_args!("{} 秒", LIMIT.as_secs()-elapsed.as_secs())).muted();
                });
                ui.row().w_fill().h(92).justify_center().items_center().rounded(12).bg(muted).children(|ui| {
                    ui.text(if label.is_empty() { "等待按键…" } else { &label }).text_size(24).font_semibold();
                });
                ui.text(if cap.window_only() {
                    "当前只有窗口按键可用。按一个键，或先按住修饰键再按触发键。系统快捷键可手动选择。"
                } else {
                    "单键直接按下再松开。组合层先按住触发键，再按修饰键，例如空格 + Alt。松开后预览。"
                }).w_fill();
                ui.text(if cap.resume { "键盘映射已暂停，结束录入后自动恢复。" } else { "仅在当前窗口录入。切走窗口会取消。" }).muted().w_fill();
                ui.row().w_fill().items_center().gap(12).children(|ui| {
                    cancel = ui.button("取消录入").ghost().clicked();
                    ui.text("Esc").text_sm().muted();
                    ui.spacer();
                    manual = ui.button("手动选择").outline().clicked();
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
        #[cfg(target_os = "linux")]
        if !self.draft.commands.is_empty() {
            self.edit
                .apps
                .get_or_insert_with(crate::applications::gnome::apps);
        }
        if !self.edit.search.trim().is_empty() {
            self.results(ui);
            return;
        }
        board(ui, &self.layout.kanata, &mut self.selected, |key| {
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
                        Some(Local::App(app)) => {
                            #[cfg(target_os = "linux")]
                            if !app.desktop.is_empty()
                                && let Some((_, name)) = self
                                    .edit
                                    .apps
                                    .as_ref()
                                    .and_then(|v| v.iter().find(|(id, _)| id == &app.desktop))
                            {
                                return Some(name.as_str());
                            }
                            if app.class.is_empty() {
                                "应用"
                            } else {
                                &app.class
                            }
                        }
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
                        .unwrap_or_else(|| label(action))
                });
            }
            if self.layer == BASE && p.find(key).is_some() {
                return Some(if key == "caps" { "Esc" } else { "长按层" });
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
                let mut detail = action
                    .strip_prefix("shortcut:")
                    .unwrap_or_else(|| label(action));
                let mut extra = "";
                if let Some(Local::App(app)) = self.draft.commands.get(&format!("{trigger}:{key}"))
                {
                    extra = &app.desktop;
                    detail = if app.class.is_empty() {
                        extra
                    } else {
                        &app.class
                    };
                    #[cfg(target_os = "linux")]
                    if !extra.is_empty()
                        && let Some((_, name)) = self
                            .edit
                            .apps
                            .as_ref()
                            .and_then(|v| v.iter().find(|(id, _)| id == extra))
                    {
                        detail = name;
                    }
                }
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
    fn inspector(&mut self, ui: &mut Ui<'_>) {
        let key = &self.layout.kanata.keys[self.selected];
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
        } else if i == BASE && p.find(key).is_some() {
            "修改轻按动作不会改变长按层。清除后 Caps Lock 轻按输出 Esc，其他键恢复原键。"
        } else {
            "点击键帽进行编辑。长按触发键时执行所选动作。"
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
                if !self.edit.mode.is_some_and(|(l,k,_)|l==i && k==self.selected){self.edit.details=false;}
                let mut mode = match self.edit.mode {
                    Some((l, k, m)) if l == i && k == self.selected => m,
                    #[cfg(target_os="linux")] _ if matches!(self.draft.commands.get(&slot),Some(Local::App(_)))=>3,
                    _ if action == "local" => 2,
                    _ if action.starts_with("shortcut:") => 1,
                    _ => 0,
                };
                ui.select(
                    &mut mode,
                    &[(0, "常用动作"), (1, "快捷键"), (2, "本机命令"),#[cfg(target_os="linux")] (3,"应用")],
                )
                .w(122);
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
                        let mut value = if ACTIONS.iter().any(|(v, _)| *v == action) {
                            action.as_str()
                        } else {
                            ""
                        };
                        if ui.combobox(&mut value, ACTIONS).w(230).changed() {
                            self.draft.bind(i, key, value, None);
                        }
                        ui.spacer();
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
                        hint = "用 + 连接按键，如 Ctrl+Shift+P 或 Ctrl+Win。松开时自动释放。";
                    }
                    #[cfg(target_os="linux")]
                    3=>{
                        use crate::applications::{gnome,Mode};
                        let mut app=match self.draft.commands.get(&slot){
                            Some(Local::App(t))=>t.clone(),_=>Default::default()
                        };
                        let options=self.edit.apps.get_or_insert_with(gnome::apps);
                        let old=app.clone();
                        if ui.combobox(&mut app.desktop,options).w_fill().changed() {
                            self.edit.details=app.desktop.is_empty();
                            app.class.clear();app.title.clear();app.command.clear();
                        }
                        ui.select(&mut app.mode,&[(Mode::Toggle,"再按最小化"),(Mode::Cycle,"轮换窗口"),(Mode::Focus,"仅切换")]).w(130);
                        if ui.button(if self.edit.details {"收起"} else {"匹配设置"}).ghost().clicked(){self.edit.details = !self.edit.details;}
                        if old!=app {self.draft.bind_app(i,key,app);}
                        hint="已打开时切换窗口，未打开时启动应用。可在「设置」查看窗口管理状态。";
                        ui.spacer();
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
            #[cfg(target_os="linux")]
            if self.edit.mode==Some((i,self.selected,3)) && !blocked && self.edit.details {
                let mut app=match self.draft.commands.get(&slot){Some(Local::App(t))=>t.clone(),_=>Default::default()};
                let old=app.clone();
                ui.row().w_fill().gap(8).items_center().children(|ui|{
                    ui.text_input(&mut app.class).w(166).placeholder("窗口类名");
                    ui.text_input(&mut app.title).w(145).placeholder("标题包含（可选）");
                    ui.text_input(&mut app.command).w_fill().placeholder("自定义启动命令（可选）");
                });
                if old!=app{self.draft.bind_app(i,key,app);}
            }
            ui.text(hint).text_sm().muted().w_fill();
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
            p.add(key, name).unwrap();
        }
        assert!(p.find("spc+alt").is_some());
        assert!(p.find("menu+ctrl").is_some());
        assert_eq!(groups(&p).len(), 7);
        let shared = p.find("caps+spc").unwrap();
        for i in [0, 1] {
            assert!(variants(&p, i).iter().any(|(v, _)| *v == shared));
        }
        for i in 0..p.count() {
            assert!(variants(&p, parent(&p, i)).iter().any(|(v, _)| *v == i));
        }
    }
}
