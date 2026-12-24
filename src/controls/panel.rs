use super::{
    Button, Button::*, Controls, Devices, MOUSE, Mode, PAD, engine::Worker, platform, set_mapping,
};
use anyhow::Result;
use cpui::{IconName, Ui};
use std::time::Duration;

const MODES: &[(Mode, &str)] = &[
    (Mode::Off, "关闭"),
    (Mode::Pointer, "移动指针"),
    (Mode::Scroll, "滚动页面"),
];
const TRIGGERS: &[(bool, &str)] = &[(false, "持续按住"), (true, "点按一次")];

pub struct Panel {
    pub(crate) tab: usize,
    mouse: bool,
    selected: Button,
    layers: super::layers::Layers,
    devices: Vec<(String, String)>,
    workers: Vec<Worker>,
    #[cfg(target_os = "linux")]
    grant: Option<std::thread::JoinHandle<Result<()>>>,
}

fn resolve(list: &[(String, String)], id: &str, mouse: bool) -> Vec<String> {
    list.iter()
        .filter(|(key, _)| id.is_empty() || key == id)
        .take(if mouse { usize::MAX } else { 1 })
        .map(|(key, _)| key.clone())
        .collect()
}

impl Panel {
    pub fn new(mouse: bool) -> Self {
        Self {
            tab: 0,
            selected: if mouse { Side } else { RT },
            layers: Default::default(),
            mouse,
            devices: platform::list(mouse),
            workers: vec![],
            #[cfg(target_os = "linux")]
            grant: None,
        }
    }
    pub fn refresh(&mut self) {
        self.devices = platform::list(self.mouse);
    }
    pub fn running(&self) -> bool {
        !self.workers.is_empty()
    }
    pub fn stop(&mut self) {
        self.workers.clear();
    }
    pub fn start(&mut self, devices: &Devices, c: &Controls) -> Result<()> {
        self.refresh();
        let id = if self.mouse {
            &devices.mouse
        } else {
            &devices.pad
        };
        let ids = resolve(&self.devices, id, self.mouse);
        anyhow::ensure!(
            !ids.is_empty(),
            "没有可用的{}，请检查连接或切换到自动识别",
            if self.mouse { "鼠标" } else { "手柄" }
        );
        let mut workers = Vec::new();
        for id in ids {
            let mut dev = Devices::default();
            if self.mouse {
                dev.mouse = id;
            } else {
                dev.pad = id;
            }
            workers.push(Worker::start(dev, c.clone())?);
        }
        self.workers = workers;
        Ok(())
    }
    pub fn finished(&mut self) -> Option<Result<()>> {
        let result = self.workers.iter_mut().find_map(Worker::finished)?;
        self.stop();
        Some(result)
    }
    pub fn tick(&mut self, ui: &mut Ui<'_>) -> Option<(Result<()>, &'static str)> {
        if self.running() {
            ui.request_repaint_after(Duration::from_millis(90));
            if let Some(result) = self.finished() {
                return Some((result, "设备映射已停止"));
            }
        }
        #[cfg(target_os = "linux")]
        if let Some(handle) = &self.grant {
            ui.request_repaint_after(Duration::from_millis(250));
            if handle.is_finished() {
                let result = self
                    .grant
                    .take()
                    .unwrap()
                    .join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("设备授权异常退出")));
                return Some((result, "已完成本机授权，可以启用映射"));
            }
        }
        None
    }

    pub fn sidebar(&mut self, ui: &mut Ui<'_>, c: &mut Controls) {
        self.layers.sidebar(ui, c, &mut self.selected);
    }
    pub fn record_output(&self, c: &mut Controls, text: &str) {
        let prefix = self.layers.prefix;
        let tap = c
            .bindings
            .iter()
            .find(|b| b.button == self.selected && b.prefix == prefix)
            .is_none_or(|b| b.tap || super::validate_chord(&b.output).is_err());
        set_mapping(c, self.selected, prefix, text, tap);
    }
    pub fn show(
        &mut self,
        ui: &mut Ui<'_>,
        devices: &mut Devices,
        c: &mut Controls,
        windows: &[(String, String)],
    ) -> bool {
        let mut record = false;
        let mouse = self.mouse;
        let id = if mouse {
            &mut devices.mouse
        } else {
            &mut devices.pad
        };
        let n = self.devices.len();
        let mut choices = vec![(
            String::new(),
            if mouse {
                format!("自动识别 · 全部 {n} 个鼠标接口")
            } else {
                format!("自动识别 · 已连接 {n} 个手柄")
            },
        )];
        choices.extend(self.devices.iter().cloned());
        let missing = !id.is_empty() && !self.devices.iter().any(|(key, _)| key == id);
        if missing {
            choices.push((id.clone(), "指定设备已断开".into()));
        }
        ui.row().w_fill().items_center().gap(10).children(|ui| {
            ui.text("设备").muted();
            ui.select(id, &choices).w_fill();
            if ui
                .button("重新检测")
                .icon(IconName::Refresh)
                .icon_only()
                .tooltip("重新检测设备")
                .ghost()
                .clicked()
            {
                self.refresh();
            }
            #[cfg(target_os = "linux")]
            if ui
                .button("授权访问")
                .outline()
                .disabled(n == 0 || missing || self.grant.is_some())
                .tooltip("允许本机账号读写所选设备和虚拟输入设备")
                .clicked()
            {
                let ids = resolve(&self.devices, id, mouse);
                self.grant = Some(std::thread::spawn(move || platform::grant(&ids, mouse)));
            }
            if !mouse {
                ui.tabs(&mut self.tab, &[(0, "按键"), (1, "摇杆")]);
            }
        });
        if n == 0 || missing {
            ui.text("未连接设备，仍可编辑方案。连接后会自动检测。")
                .muted();
        } else if !mouse && id.is_empty() {
            let names = self
                .devices
                .iter()
                .map(|(_, name)| name.split(" · ").next().unwrap_or(name))
                .collect::<Vec<_>>();
            ui.text(if !mouse && n > 1 {
                format!("优先使用 {}，可在上方指定其他手柄", names[0])
            } else {
                names.join("   /   ")
            })
            .muted()
            .text_sm()
            .w_fill();
        }
        let mut axes = [0.; 4];
        let mut held = vec![];
        if self.running() {
            for worker in &self.workers {
                let s = worker.status.lock().unwrap();
                axes = s.axes;
                held.extend(s.buttons.iter().copied());
            }
            ui.row().gap(14).items_center().children(|ui| {
                ui.badge("实时输入").primary();
                ui.text(if held.is_empty() {
                    "等待按键".to_owned()
                } else {
                    held.iter()
                        .map(|b| b.name())
                        .collect::<Vec<_>>()
                        .join(" + ")
                });
                if !mouse {
                    let [lx, ly, rx, ry] = axes;
                    ui.text(format_args!(
                        "左 ({lx:+.2}, {ly:+.2})    右 ({rx:+.2}, {ry:+.2})"
                    ))
                    .mono()
                    .muted();
                }
            });
        }
        if self.layers.form(ui, c, mouse) {
            return false;
        }
        if !mouse && self.tab == 1 {
            sticks(ui, c, self.layers.prefix);
            graphs(ui, c, axes);
        } else {
            record = bindings(
                ui,
                c,
                &mut self.selected,
                self.layers.prefix,
                &held,
                axes,
                windows,
            );
        }
        if let Err(err) = c.validate() {
            let danger = ui.theme().danger;
            ui.text(err).text_color(danger);
        }
        record
    }
}

#[test]
fn auto_selects_all_mice_one_gamepad_and_respects_pins() {
    let list = vec![
        ("left".into(), String::new()),
        ("right".into(), String::new()),
    ];
    assert_eq!(resolve(&list, "", true), ["left", "right"]);
    assert_eq!(resolve(&list, "", false), ["left"]);
    assert_eq!(resolve(&list, "right", true), ["right"]);
    assert!(resolve(&list, "missing", true).is_empty());
}

fn output_label(value: &str) -> &str {
    match value {
        "Fine" => "精细模式",
        "window-add" => "收藏窗口",
        v if crate::windows::reference(v).is_some() => "唤起窗口",
        "MouseLeft" => "鼠标左键",
        "MouseRight" => "鼠标右键",
        _ => value,
    }
}

fn bindings(
    ui: &mut Ui<'_>,
    c: &mut Controls,
    selected: &mut Button,
    prefix: Option<Button>,
    held: &[Button],
    axes: [f32; 4],
    windows: &[(String, String)],
) -> bool {
    let mut record = false;
    let mouse = selected.mouse();
    let buttons = if mouse { MOUSE } else { PAD };
    let compact = crate::sidebar::pane_width(ui) < 780.;
    let t = ui.theme();
    ui.row()
        .w_fill()
        .items_center()
        .gap(24)
        .p(16)
        .rounded(16)
        .bg(t.muted)
        .children(|ui| {
            if mouse {
                ui.spacer();
                let scale = ((crate::sidebar::pane_width(ui) - 90.) / 700.).min(1.);
                ui.column()
                    .size(700. * scale, 244. * scale)
                    .scale(scale)
                    .children(|ui| {
                        super::diagram::mouse(ui, selected, prefix, held, |button| {
                            if prefix == Some(button) {
                                return "按住切层".into();
                            }
                            if let Some(b) = c
                                .bindings
                                .iter()
                                .find(|b| b.button == button && b.prefix == prefix)
                            {
                                return output_label(&b.output).into();
                            }
                            if prefix.is_some() {
                                "沿用基础层".into()
                            } else if c.layer_keys(true).contains(&button) {
                                "按住切层".into()
                            } else {
                                "系统默认".into()
                            }
                        });
                    });
                ui.spacer();
                return;
            }
            if compact {
                ui.spacer();
                super::diagram::diagram(ui, selected, prefix, held, axes);
                ui.spacer();
                return;
            }
            super::diagram::diagram(ui, selected, prefix, held, axes);
            ui.column().w_fill().gap(9).children(|ui| {
                for row in buttons.chunks(4) {
                    ui.row().w_fill().gap(8).children(|ui| {
                        for &(button, title) in row {
                            let active = *selected == button;
                            let trigger = prefix == Some(button);
                            let action = c
                                .bindings
                                .iter()
                                .find(|b| b.button == button && b.prefix == prefix);
                            let label = if trigger {
                                "按住切层"
                            } else if let Some(b) = action {
                                output_label(&b.output)
                            } else if prefix.is_some() {
                                "沿用基础层"
                            } else {
                                "未设置"
                            };
                            let color = if active {
                                t.accent_foreground
                            } else if action.is_some() {
                                t.accent
                            } else {
                                t.muted_foreground
                            };
                            let item = ui.column().justify_center();
                            let (_, r) = item
                                .w_fill()
                                .h(51)
                                .items_center()
                                .gap(5)
                                .rounded(10)
                                .bg(if active { t.accent } else { t.surface })
                                .hover(|s| s.border(1, t.accent))
                                .children_with_response(|ui| {
                                    ui.text(title).font_semibold().text_color(if active {
                                        color
                                    } else {
                                        t.foreground
                                    });

                                    ui.text(label).text_sm().text_color(color).truncate();
                                });
                            if r.hovered() {
                                ui.set_cursor(cpui::CursorIcon::Pointer);
                            }
                            if r.clicked() && !trigger {
                                *selected = button;
                            }
                        }
                    });
                }
            });
        });
    ui.card().w_fill().gap(14).p(18).children(|ui| {
        ui.row().w_fill().items_center().gap(12).children(|ui| {
            if mouse || compact {
                let choices = buttons
                    .iter()
                    .copied()
                    .filter(|(b, _)| Some(*b) != prefix)
                    .collect::<Vec<_>>();
                ui.select(selected, &choices).w(120);
            } else if let Some(pre) = prefix {
                ui.heading(format_args!("{} + {}", pre.name(), selected.name()));
            } else {
                ui.heading(selected.name());
            }
            ui.text(if prefix.is_some() {
                "松开触发键返回基础层"
            } else {
                "基础层"
            })
            .text_sm()
            .muted();
            ui.spacer();
            record = ui
                .button("录入按键")
                .icon(IconName::Keyboard)
                .outline()
                .small()
                .clicked();
            if !mouse && ui.button("摇杆精细模式").outline().small().clicked() {
                set_mapping(c, *selected, prefix, "Fine", false);
            }
        });
        let index = c
            .bindings
            .iter()
            .position(|b| b.button == *selected && b.prefix == prefix);
        let mut output = index
            .map(|i| c.bindings[i].output.clone())
            .unwrap_or_default();
        let mut tap = index.is_none_or(|i| c.bindings[i].tap);
        let mut changed = false;
        ui.row().w_fill().items_center().gap(10).children(|ui| {
            ui.text("输出").muted();
            let mut ty = match output.as_str() {
                "MouseLeft" => "MouseLeft",
                "MouseRight" => "MouseRight",
                "Fine" => "Fine",
                "window-add" => "window-add",
                v if crate::windows::reference(v).is_some() => "window",
                _ => "",
            };
            let mut kinds = vec![
                ("", "键盘按键"),
                ("MouseLeft", "鼠标左键"),
                ("MouseRight", "鼠标右键"),
            ];
            kinds.push(("window-add", "收藏前台窗口"));
            if !windows.is_empty() {
                kinds.push(("window", "唤起窗口"));
            }
            if !mouse {
                kinds.push(("Fine", "精细模式"));
            }
            if ui.select(&mut ty, &kinds).w(125).changed() {
                output = if ty.is_empty() {
                    "Ctrl+C".into()
                } else {
                    ty.into()
                };
                if ty == "window" {
                    output = windows[0].0.clone();
                }
                tap = ty.is_empty() || crate::windows::action(&output);
                changed = true;
            }
            if ty == "window" {
                changed |= ui.combobox(&mut output, windows).w_fill().changed();
            } else if ty.is_empty() {
                changed |= ui
                    .text_input(&mut output)
                    .w_fill()
                    .placeholder("Enter 或 Ctrl+Shift+P")
                    .changed();
            } else {
                ui.spacer();
            }
            changed |= ui
                .select(&mut tap, TRIGGERS)
                .w(132)
                .disabled(ty == "Fine" || crate::windows::action(&output))
                .changed();
            if ui
                .button("清除")
                .ghost()
                .disabled(index.is_none())
                .clicked()
            {
                output.clear();
                changed = true;
            }
        });
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let mut single = "";
            if ui
                .select(
                    &mut single,
                    &[
                        ("", "选择单键"),
                        ("Enter", "回车 Enter"),
                        ("Delete", "删除 Delete"),
                        ("Home", "Home"),
                        ("End", "End"),
                        ("Backspace", "退格"),
                        ("Tab", "Tab"),
                        ("Space", "空格"),
                        ("Esc", "Esc"),
                        ("Insert", "Insert"),
                        ("PageUp", "Page Up"),
                        ("PageDown", "Page Down"),
                        ("Up", "↑ 上"),
                        ("Down", "↓ 下"),
                        ("Left", "← 左"),
                        ("Right", "→ 右"),
                    ],
                )
                .w(116)
                .changed()
                && !single.is_empty()
            {
                output = single.into();
                tap = true;
                changed = true;
            }
            for (name, key, once) in [
                ("按住 Ctrl + Win", "Ctrl+Win", false),
                ("复制", "Ctrl+C", true),
                ("粘贴", "Ctrl+V", true),
                ("撤销", "Ctrl+Z", true),
                ("切换窗口", "Alt+Tab", true),
            ] {
                if compact && matches!(key, "Ctrl+Z" | "Alt+Tab") {
                    continue;
                }
                if ui.button(name).small().outline().clicked() {
                    output = key.into();
                    tap = once;
                    changed = true;
                }
            }
        });
        if changed {
            set_mapping(c, *selected, prefix, &output, tap);
        }
    });
    ui.text(if mouse {
        "已映射的中键和侧键会替换原始点击。左右键与滚轮保留系统操作。"
    } else {
        "点击手柄上的按键编辑动作。长按输出在松开时释放。"
    })
    .text_sm()
    .muted()
    .w_fill();
    record
}
fn sticks(ui: &mut Ui<'_>, c: &mut Controls, prefix: Option<Button>) {
    let modes = if let Some(key) = prefix {
        let mut on = c.layers.get(&key).is_some_and(|l| l.sticks.is_some());
        if ui.switch(&mut on, "为这一层单独设置摇杆用途").changed() {
            c.layers
                .entry(key)
                .or_insert_with(|| super::DeviceLayer {
                    name: "组合层".into(),
                    sticks: None,
                })
                .sticks = on.then_some(c.sticks);
        }
        if !on {
            ui.text("沿用基础层的摇杆设置").muted();
            return;
        }
        c.layers.get_mut(&key).unwrap().sticks.as_mut().unwrap()
    } else {
        &mut c.sticks
    };

    ui.row().gap(16).items_center().children(|ui| {
        ui.heading("左摇杆");
        ui.select(&mut modes[0], MODES).w(155);
        ui.heading("右摇杆");
        ui.select(&mut modes[1], MODES).w(155);
        if prefix.is_none() {
            ui.checkbox(&mut c.invert_y, "反转纵轴");
        }
    });
    if prefix.is_some() {
        ui.text("响应曲线、速度和纵轴设置与基础层共用。").muted();
        return;
    }
    for (title, value, range, unit) in [
        ("中心死区", &mut c.dead_zone, 5..=45, "%"),
        ("指针速度", &mut c.speed, 100..=2500, "单位/秒"),
        ("响应曲线", &mut c.curve, 100..=300, "%"),
        ("滚动速度", &mut c.scroll, 1..=40, "格/秒"),
        ("精细模式速度", &mut c.precision, 5..=80, "%"),
    ] {
        ui.row().gap(16).items_center().w_fill().children(|ui| {
            ui.text(title).w(118);
            ui.slider(value, range).w_fill();
            ui.text(format_args!("{value} {unit}")).mono().w(140);
        });
    }
    ui.text("死区用于消除漂移。响应曲线 100% 为线性，数值越大，小幅推杆越慢。将一个手柄按键绑定为 Fine 并选择持续按住，即可临时降速。").w_fill().muted();
}

fn graphs(ui: &mut Ui<'_>, c: &Controls, axes: [f32; 4]) {
    let t = ui.theme();
    ui.row()
        .w_fill()
        .items_center()
        .justify_evenly()
        .rounded(12)
        .bg_muted()
        .p(12)
        .children(|ui| {
            for (i, label) in ["左摇杆", "右摇杆"].iter().enumerate() {
                ui.column().items_center().gap(6).children(|ui| {
                    ui.canvas(110, 110).paint(|p| {
                        let center = (55., 55.);
                        let r = 48.;
                        p.circle(center, r, 1.5, t.border_strong);
                        p.line((7., 55.), (103., 55.), 1., t.border);
                        p.line((55., 7.), (55., 103.), 1., t.border);
                        p.circle(center, r * c.dead_zone as f32 / 100., 1.5, t.accent);
                        let x = axes[2 * i];
                        let y = axes[2 * i + 1];
                        let k = r / x.hypot(y).max(1.);
                        p.rounded(
                            cpui::Rect::new(50. + x * k, 50. + y * k, 10., 10.),
                            5.0,
                            t.accent,
                        );
                    });
                    ui.text(label).text_sm().muted();
                });
            }
            ui.column().items_center().gap(6).children(|ui| {
                ui.canvas(238, 110).paint(|p| {
                    let mut last = (5., 103.);
                    for y in [7., 55., 103.] {
                        p.line((5., y), (233., y), 1., t.border_strong);
                    }
                    p.line((5., 103.), (233., 7.), 1., t.border_strong);
                    for i in 1..=114 {
                        let x = i as f32 / 114.;
                        let next = (5. + 228. * x, 103. - c.response(x) * 96.);
                        p.line(last, next, 2.5, t.accent);
                        last = next;
                    }
                });
                ui.text("摇杆推幅 → 输出速度").text_sm().muted();
            });
        });
}
