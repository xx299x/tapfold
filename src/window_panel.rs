use super::Studio;
use crate::{
    applications::Mode,
    capture::{Capture, LIMIT},
    profile::{State, bindable, held_key},
    windows::{self, ADD, Favorite, Window, shortcut},
};
use anyhow::{Result, ensure};
use cpui::{IconName, Ui};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(super) fn popup() -> cpui::Window {
    cpui::Window::named("favorite")
}
fn options() -> cpui::Options {
    crate::desktop::options()
        .min_size(490, 400)
        .size(560, 555)
        .always_on_top(true)
}
// Button labels are not clipped by CPUI. Keep the shortcut column bounded
// even for unusually long chords and device bindings.
fn shortcut_summary(slots: &[String]) -> String {
    let Some(first) = slots.first() else {
        return "设置快捷键".into();
    };
    let key = first.replace(" + ", "+");
    let summary = if slots.len() == 1 {
        key
    } else {
        format!("{key} 等 {} 个", slots.len())
    };
    if summary
        .chars()
        .map(|c| if c.is_ascii() { 1 } else { 2 })
        .sum::<usize>()
        <= 16
    {
        summary
    } else {
        format!("共 {} 个快捷键", slots.len())
    }
}
fn behavior_label(mode: Option<Mode>) -> &'static str {
    match mode {
        None => "指定窗口",
        Some(Mode::Cycle) => "轮换窗口",
        Some(Mode::Focus) => "仅唤起",
        Some(Mode::Toggle) => "再按最小化",
    }
}

pub(super) fn behavior(ui: &mut Ui<'_>, mode: &mut Option<Mode>, pin: bool) {
    let choices = [
        Some(Mode::Cycle),
        Some(Mode::Focus),
        Some(Mode::Toggle),
        None,
    ]
    .map(|m| (m, behavior_label(m)));
    ui.select(mode, &choices[..if pin { 4 } else { 3 }]).w(138);
}

fn behavior_hint(mode: Option<Mode>) -> &'static str {
    match mode {
        None => "优先唤起选定的窗口。它关闭后，切换到同一应用的其他窗口。",
        Some(Mode::Cycle) => "先回到最近使用的窗口。再按依次轮换，只有一个窗口时保持前台。",
        Some(Mode::Focus) => "回到最近使用的窗口。应用已在前台时保持当前窗口。",
        Some(Mode::Toggle) => "先唤起应用。再次按下时，最小化当前窗口。",
    }
}

#[derive(Default)]
pub(super) struct Panel {
    search: String,
    list: Vec<Window>,
    scanned: Option<Instant>,
    error: String,
    picker: Option<String>,
    choice: String,
    removing: Option<String>,
    form: Option<Form>,
    icons: HashMap<String, Option<cpui::Bitmap>>,
}
impl Panel {
    pub fn recording(&self) -> bool {
        self.form.as_ref().is_some_and(|f| f.record.is_some())
    }
    pub fn editing(&self) -> bool {
        self.form.is_some()
    }
    pub(super) fn running_choices(&mut self) -> Vec<(String, String)> {
        if self.scanned.is_none() {
            self.refresh();
        }
        self.list
            .iter()
            .map(|w| {
                (
                    format!("running:{}", w.id),
                    format!("运行中  ·  {}   {}", windows::label(&w.target()), w.title),
                )
            })
            .collect()
    }
    pub(super) fn choose(&self, s: &mut State, i: usize, key: &str, id: &str) -> Result<()> {
        let w = self
            .list
            .iter()
            .find(|w| w.id == id)
            .ok_or_else(|| anyhow::anyhow!("窗口已关闭，请刷新列表"))?;
        if s.link_pending(i, key, &w.target()) {
            return Ok(());
        }
        let id = s.collect(w, true)?;
        s.bind(i, key, &format!("window:{id}"), None);
        Ok(())
    }
    pub(super) fn refresh(&mut self) {
        self.scanned = Some(Instant::now());
        self.error.clear();
        self.list = match windows::windows(false) {
            Ok(list) => list,
            Err(e) => {
                self.error = e.to_string();
                Vec::new()
            }
        };
    }
    pub(super) fn image(&mut self, desktop: &str) -> Option<&cpui::Bitmap> {
        if desktop.is_empty() {
            return None;
        }
        self.icons
            .entry(desktop.into())
            .or_insert_with(|| windows::icon(desktop))
            .as_ref()
    }
    fn icon(&mut self, ui: &mut Ui<'_>, desktop: &str, name: &str) {
        if let Some(bitmap) = self.image(desktop) {
            ui.image(bitmap).size(32, 32);
        } else {
            let t = ui.theme();
            ui.column()
                .w(34)
                .h(34)
                .rounded(9)
                .bg(t.muted)
                .items_center()
                .justify_center()
                .children(|ui| {
                    ui.text(name.chars().next().unwrap_or('?'))
                        .font_bold()
                        .text_color(t.accent);
                });
        }
    }
}
#[derive(Default)]
struct Form {
    collector: bool,
    id: Option<String>,
    source: Option<Window>,
    name: String,
    share: bool,
    mode: Option<Mode>,
    title: String,
    separate: bool,
    shortcut: Option<(String, String)>,
    record: Option<Capture>,
    manual: bool,
    replace: bool,
    error: String,
}
impl Form {
    fn open(s: &State, source: Option<Window>, id: Option<String>) -> Self {
        let target = id.as_ref().and_then(|id| s.favorites.get(id));
        let share = id
            .as_ref()
            .and_then(|id| s.profile.windows.get(id))
            .is_some_and(|n| !n.is_empty());
        let name = if let Some(id) = &id
            && (share || target.is_some() || s.pending_apps.contains_key(id))
        {
            s.favorite_name(id).into()
        } else {
            source
                .as_ref()
                .map(|w| windows::default_name(&w.target()))
                .unwrap_or_default()
        };
        let mode = target.map_or(Some(Mode::Cycle), |f| f.target.behavior());
        let title = target.map_or_else(String::new, |f| f.target.title.clone());
        Self {
            name,
            share,
            id,
            source,
            mode,
            title,
            ..Default::default()
        }
    }
    fn apply(&self, s: &State) -> Result<State> {
        let mut next = s.clone();
        let value = if self.collector {
            ADD.to_string()
        } else {
            let id = match (&self.id, &self.source) {
                (Some(id), _) if !self.separate => id.clone(),
                (_, Some(w)) => next.collect(w, self.separate)?,
                _ => anyhow::bail!("请选择一个窗口"),
            };
            if let Some(w) = &self.source {
                let target = w.target();
                next.pending_apps.remove(&id);
                next.favorites.insert(
                    id.clone(),
                    Favorite {
                        target,
                        name: self.name.clone(),
                    },
                );
            }
            if let Some(f) = next.favorites.get_mut(&id)
                && let Some(mode) = self.mode
            {
                f.target.set_behavior(mode);
                f.target.title = self.title.trim().into();
            }
            next.rename_favorite(&id, &self.name, self.share)?;
            format!("window:{id}")
        };
        if let Some((t, k)) = &self.shortcut {
            next = windows::plan(&next, t, k, &value, self.replace)?;
        } else {
            ensure!(!self.collector, "请录入收藏快捷键");
        }
        next.validate()?;
        Ok(next)
    }
}
impl Studio {
    pub(super) fn prompt_window(
        &mut self,
        app: &mut cpui::AppControl<'_>,
        id: &str,
        token: Option<&str>,
    ) {
        if self.windows.editing() {
            app.focus_window_with_token(popup(), token);
            return;
        }
        if self.onboarding.is_some() || self.updates.installing() {
            return;
        }
        self.cancel_capture();
        self.windows.refresh();
        let Some(source) = self.windows.list.iter().find(|w| w.id == id).cloned() else {
            self.notice("前台窗口已关闭或没有可用的启动方式");
            self.page = 5;
            super::tray::show(app, token);
            return;
        };
        let existing = self.draft.existing(&source);
        self.windows.form = Some(Form::open(&self.draft, Some(source), existing));
        app.open_window(popup(), options());
        app.focus_window_with_token(popup(), token);
    }
    fn stop_record(&mut self, form: &mut Form) {
        if form.record.take().is_some_and(|r| r.resume) {
            self.resume(1);
        }
    }
    pub(super) fn dismiss_dialog(&mut self) {
        if let Some(mut form) = self.windows.form.take() {
            self.stop_record(&mut form);
        }
    }
    pub(super) fn poll_dialog(&mut self, app: &mut cpui::AppControl<'_>) {
        if self.windows.editing()
            && app.is_window_minimized(popup())
            && let Some(mut form) = self.windows.form.take()
        {
            self.stop_record(&mut form);
            self.windows.form = Some(form);
        }
    }
    fn record_shortcut(&mut self, ui: &mut Ui<'_>, f: &mut Form) {
        let r = f.record.as_mut().unwrap();
        let cancel =
            ui.take_key(cpui::Key::Escape) || !ui.window_focused() || r.started.elapsed() >= LIMIT;
        if cancel {
            self.stop_record(f);
            return;
        }
        match r.poll_keys(ui.input()).and_then(|v| {
            v.map(|keys| crate::capture::shortcut(&keys, &self.layout.kanata.keys))
                .transpose()
        }) {
            Ok(None) => {}
            result => {
                self.stop_record(f);
                match result {
                    Ok(pair) => {
                        f.shortcut = pair;
                        f.replace = false;
                        f.error.clear();
                    }
                    Err(e) => f.error = e.to_string(),
                }
                ui.request_repaint();
                return;
            }
        }
        let mut stop = false;
        ui.column()
            .fill()
            .p(30)
            .gap(22)
            .justify_center()
            .items_center()
            .children(|ui| {
                ui.heading("按下唤起快捷键");
                let preview = r.preview();
                ui.text(if preview.is_empty() {
                    "等待按键…"
                } else {
                    &preview
                })
                .text_size(24)
                .font_semibold();
                ui.text(if r.window_only() {
                    "当前仅能录入单键或系统组合键。长按层可手动选择。"
                } else {
                    "例如按住 Space，再按 1，全部松开后预览。"
                })
                .muted()
                .w_fill();
                if r.resume {
                    ui.text("键盘映射已暂停，录入结束后恢复。").muted();
                }
                stop = ui.button("取消录入").outline().clicked();
            });
        if stop {
            self.stop_record(f);
        }
        ui.request_repaint_after(Duration::from_millis(12));
    }
    pub(super) fn window_dialog(&mut self, ui: &mut Ui<'_>) {
        let Some(mut f) = self.windows.form.take() else {
            ui.close_window();
            return;
        };
        if f.record.is_some() {
            self.record_shortcut(ui, &mut f);
            self.windows.form = Some(f);
            return;
        }
        let mut cancel = ui.take_key(cpui::Key::Escape);
        let mut apply = false;
        let dirty = self.dirty();
        let t = ui.theme();
        let selected =
            f.id.as_ref()
                .and_then(|id| self.draft.favorites.get(id))
                .cloned();
        let existing = selected.as_ref();
        ui.scroll().fill().p(24).gap(14).children(|ui| {
            ui.title(if f.collector {
                "设置收藏快捷键"
            } else if f.id.is_none() {
                "将当前窗口添加到收藏？"
            } else if f.source.is_some() {
                "关联当前窗口"
            } else {
                "编辑收藏"
            });
            if !f.collector {
                let desktop = f
                    .source
                    .as_ref()
                    .map(|w| w.desktop.as_str())
                    .or_else(|| existing.map(|x| x.target.desktop.as_str()))
                    .unwrap_or_default();
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    self.windows.icon(ui, desktop, &f.name);
                    ui.text_input(&mut f.name).w_fill().placeholder("收藏名称");
                });
                if let Some(w) = &f.source {
                    ui.text(&w.title).w_fill().truncate().muted();
                }
                if let Some(id) = &f.id {
                    let keys = self.draft.profile.shortcuts(&format!("window:{id}"));
                    ui.text(if keys.is_empty() {
                        "已收藏，尚未分配快捷键".into()
                    } else {
                        format!("已有快捷键   {}", keys.join("、"))
                    })
                    .text_sm()
                    .w_fill()
                    .muted();
                    if let Some(w) = &f.source
                        && existing.is_some_and(|x| {
                            x.target.desktop == w.desktop && x.target.window != w.id
                        })
                        && ui
                            .checkbox(&mut f.separate, "为这个窗口单独创建收藏")
                            .changed()
                    {
                        f.mode = if f.separate {
                            None
                        } else {
                            existing.and_then(|f| f.target.behavior())
                        };
                    }
                }
                let can_pin =
                    f.source.is_some() || existing.is_some_and(|x| !x.target.window.is_empty());
                if f.source.is_some() || existing.is_some() {
                    ui.row().items_center().gap(12).w_fill().children(|ui| {
                        ui.text("唤起方式").font_semibold();
                        behavior(ui, &mut f.mode, can_pin);
                        if f.mode.is_some() {
                            ui.text_input(&mut f.title)
                                .placeholder("标题包含（可选，仅本机）")
                                .w_fill();
                        }
                    });
                    ui.text(behavior_hint(f.mode)).text_sm().muted().w_fill();
                }
                ui.checkbox(&mut f.share, "仅上传方案时也包含这个收藏的名称")
                    .tooltip("换电脑后，请在「窗口管理」中关联本机应用");
                ui.text("「上传方案和收藏」包含全部名称和应用路径。Windows 和 Linux 收藏分开。")
                    .text_sm()
                    .muted()
                    .w_fill();
                ui.separator();
            }
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.text(if f.collector {
                    "收藏键"
                } else {
                    "唤起键"
                })
                .font_semibold();
                let label = f
                    .shortcut
                    .as_ref()
                    .map(|(t, k)| shortcut(t, k))
                    .unwrap_or_else(|| "点击录入快捷键".into());
                if ui.button(label).outline().w_fill().clicked() {
                    ui.clear_focus();
                    let resume = self.engine.is_some();
                    if resume {
                        self.stop_services(1);
                    }
                    f.record = Some(Capture::new(&self.saved.device, resume));
                    f.manual = false;
                    ui.request_repaint();
                }
                if ui.button("手动选择").small().ghost().clicked() {
                    f.manual = !f.manual;
                    if f.manual {
                        f.shortcut.get_or_insert((
                            "spc".into(),
                            if f.collector { "f1" } else { "1" }.into(),
                        ));
                    }
                }
                if f.shortcut.is_some() && ui.button("取消分配").small().ghost().clicked() {
                    f.shortcut = None;
                    f.manual = false;
                    f.replace = false;
                }
            });
            let p = &self.draft.profile;
            if let Some((trigger, key)) = &mut f.shortcut {
                if f.manual {
                    let mut layers = (0..p.count())
                        .map(|i| {
                            (
                                p.trigger(i).to_owned(),
                                format!("{}  {}", p.name(i), p.trigger(i)),
                            )
                        })
                        .collect::<Vec<_>>();
                    layers.extend(
                        p.combinations()
                            .filter(|(k, _)| p.find(k).is_none())
                            .map(|(k, v)| (k.clone(), format!("新建 {v}"))),
                    );
                    ui.row().w_fill().gap(10).children(|ui| {
                        if ui.combobox(trigger, &layers).w_fill().changed() {
                            f.replace = false;
                        }
                        let keys = self
                            .layout
                            .kanata
                            .keys
                            .iter()
                            .filter(|k| bindable(k) && !held_key(trigger, k))
                            .map(|k| (k.clone(), crate::desktop::key_name(k)))
                            .collect::<Vec<_>>();
                        if ui.combobox(key, &keys).w(145).changed() {
                            f.replace = false;
                        }
                    });
                }
                if let Some(i) = p.find(trigger) {
                    let old = p.get(i, key);
                    if !(old.is_empty()
                        || f.collector && old == ADD
                        || !f.separate
                            && f.id
                                .as_deref()
                                .is_some_and(|id| windows::reference(old) == Some(id)))
                    {
                        ui.checkbox(
                            &mut f.replace,
                            format!("替换原动作「{}」", self.draft.action_name(old)),
                        );
                    }
                } else {
                    ui.text(format!("确认后将创建所需键层   {trigger}"))
                        .text_color(t.accent);
                }
            } else if !f.collector {
                ui.text("可以先收藏，稍后再分配快捷键。").muted();
            }
            if dirty {
                ui.text("已有未保存的修改，本次操作将加入草稿。")
                    .text_color(t.accent)
                    .w_fill();
            }
            if !f.error.is_empty() {
                ui.text(&f.error).text_color(t.danger).w_fill();
            }
            ui.row().w_fill().items_center().gap(12).children(|ui| {
                cancel |= ui.button("取消").ghost().clicked();
                ui.spacer();
                apply = ui
                    .button(if dirty {
                        "加入草稿"
                    } else if !f.collector && f.id.is_none() {
                        "确认收藏"
                    } else {
                        "保存并应用"
                    })
                    .primary()
                    .disabled(self.sync.task.is_some())
                    .clicked();
            });
        });
        if apply {
            let result = f.apply(&self.draft).and_then(|next| {
                let old = std::mem::replace(&mut self.draft, next);
                if !dirty && let Err(e) = self.save() {
                    if self.saved == old {
                        self.draft = old;
                    }
                    return Err(e);
                }
                self.edit = Default::default();
                Ok(())
            });
            match result {
                Ok(()) => {
                    self.notice(if dirty {
                        "已加入草稿"
                    } else {
                        "已保存窗口设置"
                    });
                    cancel = true;
                }
                Err(e) => {
                    f.error = format!("{e:#}");
                }
            }
        }
        if cancel {
            self.stop_record(&mut f);
            ui.close_window();
        } else {
            self.windows.form = Some(f);
        }
    }

    pub(super) fn window_manager(&mut self, ui: &mut Ui<'_>) {
        if self
            .windows
            .scanned
            .is_none_or(|t| t.elapsed() > Duration::from_secs(6))
            && !self.windows.editing()
            && self.windows.picker.is_none()
        {
            self.windows.refresh();
        }
        let mut open = None;
        let t = ui.theme();
        ui.row().w_fill().gap(12).items_center().children(|ui| {
            ui.title("窗口管理");
            ui.badge(format!("{} 个收藏", self.draft.profile.windows.len()));
            ui.spacer();
            ui.text_input(&mut self.windows.search)
                .icon(IconName::Search)
                .clearable()
                .placeholder("搜索收藏或快捷键")
                .w(198);
            if ui
                .button("添加窗口")
                .icon(IconName::Plus)
                .primary()
                .clicked()
            {
                self.windows.refresh();
                self.windows.choice.clear();
                self.windows.picker = Some(String::new());
            }
        });
        let collectors = self.draft.profile.shortcuts(ADD);
        ui.card().w_fill().p(16).gap(8).children(|ui|{
            ui.row().w_fill().items_center().gap(16).children(|ui|{
                ui.text("收藏前台窗口").font_semibold();
                if collectors.is_empty(){
                    ui.text(if self.draft.profile.get(0,"f1").is_empty(){"尚未配置，可选 Space + F1"}else{"Space + F1 已占用，可录入其他按键"}).muted();
                }else{ui.text(collectors.join("、")).text_color(t.accent).font_semibold().w_fill().truncate();}
                ui.spacer();
                if ui.button(if collectors.is_empty(){"设置快捷键"}else{"添加快捷键"}).outline().small().clicked(){open=Some(Form{collector:true,..Default::default()});}
            });
            ui.text("在目标窗口按收藏键，确认后即可分配唤起键。唤起时先切换到已有窗口，应用未打开时才启动。").muted().text_sm().w_fill();
        });
        if !self.windows.error.is_empty() {
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.text(&self.windows.error).muted().w_fill();
                #[cfg(target_os = "linux")]
                if ui.button("组件设置").outline().clicked() {
                    self.page = 1;
                    self.gnome_status = None;
                }
                if ui.button("刷新").ghost().clicked() {
                    self.windows.refresh();
                }
            });
        }
        if let Some(link) = self.windows.picker.clone() {
            ui.card().w_fill().p(14).gap(8).children(|ui| {
                ui.row().w_fill().items_center().gap(10).children(|ui| {
                    let mut items = vec![(String::new(), "选择已打开的窗口".to_owned())];
                    items.extend(self.windows.list.iter().map(|w| {
                        (
                            w.id.clone(),
                            format!("{}   ·   {}", windows::label(&w.target()), w.title),
                        )
                    }));
                    ui.combobox(&mut self.windows.choice, &items).w_fill();
                    if ui.button("刷新").ghost().clicked() {
                        self.windows.refresh();
                    }
                    if ui.button("取消").ghost().clicked() {
                        self.windows.picker = None;
                    }
                    let selected = self
                        .windows
                        .list
                        .iter()
                        .find(|w| w.id == self.windows.choice);
                    if ui
                        .button("下一步")
                        .primary()
                        .disabled(selected.is_none())
                        .clicked()
                        && let Some(w) = selected
                    {
                        let id = if link.is_empty() {
                            self.draft.existing(w)
                        } else {
                            Some(link.clone())
                        };
                        open = Some(Form::open(&self.draft, Some(w.clone()), id));
                        self.windows.picker = None;
                    }
                });
            });
        }
        let mut remove = None;
        let mut unlink = None;
        let mut test = None;
        let mut count = 0;
        let needle = self.windows.search.to_lowercase();
        ui.card().w_fill().p(16).gap(12).children(|ui| {
            let columns = |ui: &mut Ui<'_>| {
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    ui.text("应用与窗口").w_fill().muted();
                    ui.text("唤起快捷键").w(190).muted();
                    ui.text("状态").w(90).muted();
                    ui.text("操作").w(212).muted();
                });
            };
            columns(ui);
            for (action, name) in self.draft.choices() {
                let id = windows::reference(&action).unwrap();
                let slots = self.draft.profile.shortcuts(&action);
                let keys = slots.join("、");
                if !format!("{name} {keys}").to_lowercase().contains(&needle) {
                    continue;
                }
                count += 1;
                let item = self.draft.favorites.get(id);
                let desktop = item.map_or("", |f| f.target.desktop.as_str());
                let running = self.windows.list.iter().any(|w| w.desktop == desktop);
                let status = if item.is_none() {
                    "待关联"
                } else if running {
                    "运行中"
                } else if !self.windows.error.is_empty() || desktop.is_empty() {
                    "未知"
                } else {
                    "未打开"
                };
                ui.key(id, |ui| {
                    ui.separator();
                    ui.row().w_fill().gap(12).items_center().children(|ui| {
                        self.windows.icon(
                            ui,
                            &item.map_or_else(String::new, |f| f.target.icon_key()),
                            &name,
                        );
                        ui.column().w_fill().gap(2).children(|ui| {
                            ui.text(&name)
                                .font_semibold()
                                .w_fill()
                                .truncate()
                                .tooltip(&name);
                            if let Some(f) = item {
                                let mode = f.target.behavior();
                                if ui
                                    .button(behavior_label(mode))
                                    .small()
                                    .ghost()
                                    .tooltip(behavior_hint(mode))
                                    .clicked()
                                {
                                    open = Some(Form::open(&self.draft, None, Some(id.into())));
                                }
                            }
                        });
                        if ui
                            .button(shortcut_summary(&slots))
                            .ghost()
                            .w(190)
                            .tooltip(slots.join("\n"))
                            .clicked()
                        {
                            open = Some(Form::open(&self.draft, None, Some(id.into())));
                        }
                        ui.text(status).w(90).text_color(if running {
                            t.accent
                        } else {
                            t.muted_foreground
                        });
                        ui.row().w(212).gap(6).items_center().children(|ui| {
                            if ui
                                .button("唤起")
                                .small()
                                .outline()
                                .disabled(item.is_none())
                                .clicked()
                            {
                                test = Some(action.clone());
                            }
                            if ui.button("关联").small().ghost().clicked() {
                                self.windows.picker = Some(id.into());
                                self.windows.choice.clear();
                            }
                            if ui.button("管理").small().ghost().clicked() {
                                self.windows.removing =
                                    if self.windows.removing.as_deref() == Some(id) {
                                        None
                                    } else {
                                        Some(id.to_owned())
                                    };
                            }
                        });
                    });
                    if self.windows.removing.as_deref() == Some(id) {
                        ui.row().w_fill().items_center().gap(10).children(|ui| {
                            if ui.button("编辑收藏").small().outline().clicked() {
                                open = Some(Form::open(&self.draft, None, Some(id.into())));
                            }
                            ui.spacer();
                            ui.text(format!("删除会同时解除 {} 个快捷键", slots.len()))
                                .muted();
                            if ui.button("确认删除").small().outline().clicked() {
                                remove = Some(id.to_owned());
                            }
                        });
                        for (i, k) in self.draft.profile.keyboard_slots(&action) {
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                ui.text(shortcut(self.draft.profile.trigger(i), &k)).muted();
                                if ui.button("解除快捷键").small().ghost().clicked() {
                                    unlink = Some((i, k));
                                }
                            });
                        }
                    }
                });
            }
            if count == 0 {
                ui.text(if needle.is_empty() {
                    "还没有收藏。打开常用应用后，点击「添加窗口」或在应用里按收藏键。"
                } else {
                    "未找到匹配的收藏"
                })
                .muted()
                .w_fill();
            }
        });
        if let Some(form) = open {
            self.windows.form = Some(form);
            ui.open_window(popup(), options());
        }
        if let Some(id) = remove {
            let result = self.draft.delete_favorite(&id);
            self.windows.removing = None;
            self.report(result, "已从草稿移除收藏及快捷键，保存后生效");
        }
        if let Some((i, key)) = unlink {
            self.draft.bind(i, &key, "", None);
            self.notice("已解除快捷键，保存后生效");
        }
        if let Some(action) = test {
            let result = windows::execute(&self.draft, &action);
            self.report(result, "已请求唤起窗口");
        }
    }
    #[cfg(test)]
    pub(super) fn sample_windows(&mut self, i: usize) -> Result<()> {
        self.windows.scanned = Some(Instant::now());
        if i == 23 {
            self.edit = Default::default();
            self.page = 0;
            self.layer = 0;
            self.selected = 14;
            #[cfg(target_os = "linux")]
            {
                self.gnome_status = Some(crate::applications::gnome::Status {
                    connected: true,
                    installed: true,
                    rotation: true,
                    ..Default::default()
                });
            }
        }
        for (idx, name) in ["Tapfold", "Editor", "Calendar"].iter().enumerate() {
            let w = Window {
                id: format!("abc:{idx}"),
                desktop: if cfg!(windows) {
                    format!(r"C:\Demo\{name}.exe")
                } else if cfg!(target_os = "macos") {
                    format!("/Applications/{name}.app")
                } else {
                    format!("{name}.desktop")
                },
                title: "项目计划".into(),
            };
            if idx == 0 {
                self.windows
                    .icons
                    .insert(w.desktop.clone(), Some(crate::desktop::icon(false).clone()));
            }
            let id = self.draft.collect(&w, false)?;
            if idx != 2 {
                self.draft
                    .favorites
                    .get_mut(&id)
                    .unwrap()
                    .target
                    .set_behavior(if idx == 0 { Mode::Cycle } else { Mode::Toggle });
                self.draft
                    .bind(0, &(idx + 1).to_string(), &format!("window:{id}"), None);
            }
            if idx == 1 && i == 21 {
                for (trigger, key) in [("spc+shift", "f12"), ("super", "3"), ("super+shift", "f12")]
                {
                    let layer = self.draft.profile.find(trigger).unwrap();
                    self.draft.bind(layer, key, &format!("window:{id}"), None);
                }
            }
            if idx == 0 {
                self.windows.list = vec![w];
            }
            if i == 22 && idx == 1 {
                self.windows.removing = Some(id);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_column_stays_bounded() {
        let slots = [
            "Space + 3",
            "Space + Shift + F12",
            "Super + 3",
            "Super + Shift + F12",
        ]
        .map(String::from);
        assert_eq!(shortcut_summary(&slots), "Space+3 等 4 个");
        assert_eq!(shortcut_summary(&slots[..1]), "Space+3");
        assert_eq!(shortcut_summary(&[]), "设置快捷键");
        assert_eq!(
            shortcut_summary(&["Ctrl + Shift + Alt + PageDown".into()]),
            "共 1 个快捷键"
        );
    }
    fn window(seq: u8) -> Window {
        Window {
            desktop: if cfg!(windows) {
                r"C:\Demo\Browser.exe"
            } else if cfg!(target_os = "macos") {
                "/Applications/Browser.app"
            } else {
                "org.example.Browser.desktop"
            }
            .into(),
            title: "Unsaved private document".into(),
            id: format!("abcd:{seq}"),
        }
    }

    #[test]
    fn collection_does_not_write_until_confirmed_and_tracks_multiple_windows() -> Result<()> {
        let state = State::default();
        assert_eq!(state.profile.get(0, "f1"), ADD);
        let mut f = Form::open(&state, Some(window(1)), None);
        f.mode = None;
        f.shortcut = Some(("spc".into(), "e".into()));
        assert!(f.apply(&state).is_err());
        assert!(state.profile.windows.is_empty());
        assert_eq!(state.profile.get(0, "e"), "up");
        f.shortcut = None;
        let first = f.apply(&state)?;
        let id = first.existing(&window(1)).unwrap();
        let action = format!("window:{id}");
        assert!(first.profile.shortcuts(&action).is_empty());
        let mut edit = Form::open(&first, Some(window(2)), Some(id.clone()));
        edit.shortcut = Some(("spc".into(), "1".into()));
        let updated = edit.apply(&first)?;
        assert_eq!(updated.profile.windows.len(), 1);
        assert_eq!(updated.favorites[&id].target.window, "abcd:2");
        assert_eq!(updated.profile.get(0, "1"), action);
        assert!(updated.profile.find("spc+alt").is_none());
        edit.separate = true;
        let two = edit.apply(&first)?;
        assert_eq!(two.profile.windows.len(), 2);
        assert_eq!(two.favorites[&id].target.window, "abcd:1");
        assert!(!serde_json::to_string(&two)?.contains("Unsaved private"));
        assert!(!serde_json::to_string(&two.profile)?.contains("Browser"));
        let dir = tempfile::tempdir()?;
        crate::backend::check(dir.path(), &two)?;
        Ok(())
    }

    #[test]
    fn changing_behavior_unpins_the_window_and_keeps_its_keys() -> Result<()> {
        let state = State::default();
        let mut form = Form::open(&state, Some(window(1)), None);
        assert_eq!(form.mode, Some(Mode::Cycle));
        form.mode = None;
        form.shortcut = Some(("spc".into(), "1".into()));
        let pinned = form.apply(&state)?;
        let id = pinned.existing(&window(1)).unwrap();
        let mut edit = Form::open(&pinned, None, Some(id.clone()));
        assert_eq!(edit.mode, None);
        edit.mode = Some(Mode::Cycle);
        edit.title = "Private project".into();
        let updated = edit.apply(&pinned)?;
        let t = &updated.favorites[&id].target;
        assert_eq!(t.behavior(), Some(Mode::Cycle));
        assert_eq!(t.title, "Private project");
        assert_eq!(updated.profile, pinned.profile);
        let wire = serde_json::to_string(&crate::catalog::Catalog::export(&updated))?;
        assert!(!wire.contains("Private project"));
        assert!(wire.contains("cycle"));
        Ok(())
    }

    #[test]
    fn sharing_a_name_does_not_change_shortcuts_or_expose_the_window() -> Result<()> {
        let state = State::default();
        let mut f = Form::open(&state, Some(window(1)), None);
        f.name = "Reading".into();
        f.shortcut = Some(("spc".into(), "1".into()));
        let local = f.apply(&state)?;
        let id = local.existing(&window(1)).unwrap();
        assert_eq!(local.profile.windows[&id], "");
        assert_eq!(local.profile.get(0, "1"), format!("window:{id}"));
        let mut edit = Form::open(&local, None, Some(id.clone()));
        assert!(!edit.share);
        edit.share = true;
        let shared = edit.apply(&local)?;
        let mut expected = local.profile.clone();
        expected.windows.insert(id.clone(), "Reading".into());
        assert_eq!(shared.profile, expected);
        let payload = serde_json::to_string(&shared.profile)?;
        for private in ["Browser", "Unsaved private", "abcd:1"] {
            assert!(!payload.contains(private));
        }
        edit.share = false;
        assert!(edit.apply(&shared)? == local);
        Ok(())
    }

    #[test]
    fn record_and_create_layers_atomically() -> Result<()> {
        let state = State::default();
        let keys = crate::config::Config::example().kanata.keys;
        let mut f = Form::open(&state, Some(window(1)), None);
        let dir = tempfile::tempdir()?;
        for (input, layer, key) in [
            (&["spc", "1"][..], "spc", "1"),
            (&["spc", "lalt", "2"], "spc+alt", "2"),
            (&["lctl", "lsft", "p"], "ctrl+shift", "p"),
            (&["f8"], "base", "f8"),
            (&["menu", "lctl", "3"], "menu+ctrl", "3"),
        ] {
            let chord = input.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            f.shortcut = Some(crate::capture::shortcut(&chord, &keys)?);
            let next = f.apply(&state)?;
            let i = next.profile.find(layer).unwrap();
            assert!(windows::reference(next.profile.get(i, key)).is_some());
            crate::backend::check(dir.path(), &next)?;
        }
        Ok(())
    }
}
