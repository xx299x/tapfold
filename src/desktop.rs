use crate::studio::{
    Studio,
    tray::{ID, RESTART},
};
use cpui::{Color, CursorIcon, Locale, Options, Theme, Ui};
use cpui_desktop::{Acquired, SingleInstance};
use std::sync::{OnceLock, atomic::Ordering};

pub(crate) fn icon(paused: bool) -> &'static cpui::Bitmap {
    static ART: OnceLock<cpui::Bitmap> = OnceLock::new();
    static PAUSED: OnceLock<cpui::Bitmap> = OnceLock::new();
    let (slot, data): (_, &[u8]) = if paused {
        (&PAUSED, include_bytes!("../assets/paused.png"))
    } else {
        (&ART, include_bytes!("../assets/tapfold.png"))
    };
    slot.get_or_init(|| cpui::Bitmap::from_png(data).expect("bundled icon"))
}

pub(crate) fn options() -> Options {
    Options::new("Tapfold")
        .app_id("tapfold")
        .icon(icon(false).clone())
        .size(1180, 760)
        .min_size(840, 520)
        .locale(Locale::zh_cn())
        .themes(light(), dark())
}

pub fn run() -> anyhow::Result<()> {
    let instance = match SingleInstance::acquire(ID)? {
        Acquired::Held(instance) => instance,
        Acquired::Forwarded => return Ok(()),
    };
    let mut studio = Studio::load(crate::profile::root()?)?;
    studio.system.instance = Some(instance);
    let restart = studio.system.restart.clone();
    let mask = std::env::var("TAPFOLD_RESTART")
        .ok()
        .and_then(|s| s.parse::<u8>().ok());
    let login = std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--autostart");
    let visible = studio.begin(mask, login);
    // A DEB upgrade replaces the executable while this process is still alive.
    let executable = std::env::current_exe()?;
    cpui::run(options().visible(visible), studio)?;
    let flags = restart.load(Ordering::Acquire);
    if flags & RESTART != 0 {
        let mut command = std::process::Command::new(executable);
        command.env("TAPFOLD_RESTART", (flags & !RESTART).to_string());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            return Err(command.exec().into());
        }
        #[cfg(windows)]
        command.spawn()?;
    }
    Ok(())
}

pub(crate) fn light() -> Theme {
    Theme {
        background: Color::hex(0xf7f9f9),
        foreground: Color::hex(0x17282d),
        muted: Color::hex(0xe9efef),
        muted_foreground: Color::hex(0x576971),
        border: Color::hex(0xdbe4e5),
        radius: 9.,
        ..Theme::light().with_accent(Color::hex(0x006e66))
    }
}

pub(crate) fn dark() -> Theme {
    Theme {
        background: Color::hex(0x14171c),
        foreground: Color::hex(0xeaf0f1),
        surface: Color::hex(0x262b33),
        muted: Color::hex(0x1d2128),
        muted_foreground: Color::hex(0x9eb0b9),
        border: Color::hex(0x333a44),
        radius: 9.,
        ..Theme::dark().with_accent(Color::hex(0x76dcc7))
    }
}

fn weight(key: &str) -> f32 {
    match key {
        "bspc" => 2.,
        "tab" | "\\" => 1.5,
        "caps" => 1.75,
        "ret" | "lsft" => 2.25,
        "rsft" => 2.75,
        "spc" => 6.25,
        "lctl" | "lmet" | "lalt" | "ralt" | "rmet" | "menu" | "rctl" => 1.25,
        _ => 1.,
    }
}

pub(crate) fn key_name(key: &str) -> String {
    match key {
        "spc" => "Space",
        "grv" => "`",
        "caps" => "Caps Lock",
        "bspc" => "Backspace",
        "lsft" | "rsft" => "Shift",
        "lctl" | "rctl" => "Ctrl",
        "lalt" | "ralt" => "Alt",
        "lmet" | "rmet" if cfg!(target_os = "macos") => "Cmd",
        "lmet" | "rmet" => "Meta",
        "ret" => "Enter",
        "scrlck" => "ScrLk",
        "left" => "←",
        "rght" => "→",
        "up" => "↑",
        "down" => "↓",
        _ => return key.to_ascii_uppercase(),
    }
    .into()
}

fn keycap(
    ui: &mut Ui<'_>,
    key: &str,
    label: Option<&str>,
    icon: Option<&cpui::Bitmap>,
    width: f32,
    selected: bool,
) -> bool {
    let ui_height = ui.window_size().1;
    let narrow = crate::sidebar::pane_width(ui) < 760.;
    let t = ui.theme();
    let (bg, fg) = if selected {
        (t.accent, t.accent_foreground)
    } else if label.is_some() {
        (
            t.surface.mix(t.accent, 0.046),
            t.accent.mix(t.foreground, 0.18),
        )
    } else {
        (t.surface, t.muted_foreground)
    };
    let (_, response) = ui
        .column()
        .size(width, if ui_height < 710. { 41 } else { 51 })
        .items_center()
        .justify_center()
        .gap(2)
        .bg(bg)
        .rounded(9)
        .border(1, if selected { t.accent } else { t.border })
        .hover(|s| s.border(2, t.accent))
        .children_with_response(|ui| {
            let name = match key {
                "caps" if narrow => "Caps".into(),
                "prtsc" => "PrtSc".into(),
                "pause" => "Pause".into(),
                "home" => "Home".into(),
                "pgdn" => "PgDn".into(),
                "pgup" => "PgUp".into(),
                _ => key_name(key),
            };
            ui.text(name)
                .text_size(if narrow { 11. } else { 13. })
                .font_semibold()
                .text_color(if selected { fg } else { t.foreground })
                .truncate();
            if let Some(icon) = icon {
                let size = if ui_height < 710. { 18 } else { 24 };
                ui.image(icon).size(size, size);
            } else if let Some(label) = label {
                let short = match label {
                    "收藏前台窗口" => "收藏",
                    "Visual Studio Code" => "VS Code",
                    "Double Commander" => "Double Cmd",
                    "Microsoft Edge" => "Edge",
                    "Google Chrome" => "Chrome",
                    "GNOME Settings" => "设置",
                    _ => label,
                };
                ui.text(short).text_size(11.5).text_color(fg).truncate();
            }
        });
    if let Some(name) = label {
        ui.tooltip(&response, format_args!("{}   ·   {name}", key_name(key)));
    }
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    response.clicked()
}

pub(crate) fn board<'a>(
    ui: &mut Ui<'_>,
    kb: &crate::config::Keyboard,
    selected: &mut usize,
    icons: &std::collections::HashMap<&str, cpui::Bitmap>,
    label_for: impl Fn(&str) -> Option<&'a str>,
) {
    let t = ui.theme();
    ui.column()
        .w_fill()
        .p(12)
        .gap(5)
        .bg(t.muted)
        .rounded(16)
        .children(|ui| {
            let mut start = 0;
            for &len in &kb.rows {
                let row = &kb.keys[start..start + len];
                ui.row().w_fill().gap(5).children(|ui| {
                    let units: f32 = row.iter().map(|key| weight(key)).sum();
                    let unit = (crate::sidebar::pane_width(ui) - 28. + 5.) / units;
                    for (index, key) in row.iter().enumerate() {
                        let id = start + index;
                        let label = label_for(key);
                        let width = (unit * weight(key) - 5.).max(1.);
                        if keycap(
                            ui,
                            key,
                            label,
                            icons.get(key.as_str()),
                            width,
                            *selected == id,
                        ) {
                            *selected = id;
                            ui.request_repaint();
                        }
                    }
                });
                start += len;
            }
        });
}
