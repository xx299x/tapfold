use cpui::{IconName, Ui};

pub struct Entry<T> {
    pub id: T,
    pub name: String,
    pub trigger: String,
    pub nested: bool,
}

pub enum Action<T> {
    Select(T),
    Add,
    Edit,
    Combos,
    Starter,
}

#[derive(Default)]
pub struct Options {
    pub edit: bool,
    pub combos: bool,
    pub starter: bool,
    pub full: bool,
}

pub fn width(ui: &Ui<'_>) -> i32 {
    if ui.window_size().0 < 990. { 178 } else { 222 }
}

pub fn pane_width(ui: &Ui<'_>) -> f32 {
    ui.window_size().0 - width(ui) as f32 - 56.
}

pub fn show<T: Copy + Eq>(
    ui: &mut Ui<'_>,
    entries: &[Entry<T>],
    mut selected: T,
    options: Options,
) -> Option<Action<T>> {
    let mut action = None;
    let width = width(ui);
    let theme = ui.theme();
    ui.column()
        .w(width)
        .h_fill()
        .p(10)
        .gap(10)
        .rounded(14)
        .bg(theme.surface)
        .border(1, theme.border)
        .children(|ui| {
            ui.row().w_fill().items_center().pl(8).children(|ui| {
                ui.text("键层").font_semibold();
                ui.spacer();
                if ui
                    .button("新增键层")
                    .icon(IconName::Plus)
                    .small()
                    .ghost()
                    .disabled(options.full)
                    .clicked()
                {
                    action = Some(Action::Add);
                }
            });
            ui.separator();
            ui.scroll().fill().gap(3).children(|ui| {
                for entry in entries {
                    ui.row()
                        .w_fill()
                        .pl(if entry.nested { 16 } else { 0 })
                        .children(|ui| {
                            let color = if selected == entry.id {
                                theme.accent
                            } else {
                                theme.surface
                            };
                            ui.column()
                                .w(3)
                                .h_fill()
                                .rounded(2)
                                .bg(color)
                                .children(|_| {});
                            let item = ui
                                .sidebar_item(&mut selected, entry.id, &entry.name)
                                .badge(&entry.trigger)
                                .tooltip(format_args!("{}  {}", entry.name, entry.trigger));
                            let r = item.response();
                            if r.changed() || r.clicked() {
                                action = Some(Action::Select(entry.id));
                            }
                        });
                }
            });
            if options.edit || options.combos || options.starter {
                ui.separator();
                ui.row().w_fill().gap(6).children(|ui| {
                    if options.combos && ui.button("组合层").outline().w_fill().clicked() {
                        action = Some(Action::Combos);
                    }
                    if options.edit && ui.button("编辑层").outline().w_fill().clicked() {
                        action = Some(Action::Edit);
                    }
                    if options.starter && ui.button("载入常用方案").outline().w_fill().clicked()
                    {
                        action = Some(Action::Starter);
                    }
                });
            }
        });
    action
}
