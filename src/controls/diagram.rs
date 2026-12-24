use super::{Button, Button::*};
use cpui::{FillRule, Font, Path, Rect, StrokeStyle, Ui};

// Geometry is shared by hit testing, selection and live input feedback.
const PAD_KEYS: &[(Button, f32, f32, f32, f32)] = &[
    (LT, 81., 15., 52., 25.),
    (RT, 263., 15., 52., 25.),
    (LB, 81., 44., 70., 24.),
    (RB, 263., 44., 70., 24.),
    (L3, 76., 99., 46., 46.),
    (R3, 222., 159., 46., 46.),
    (Back, 145., 91., 44., 24.),
    (Start, 199., 91., 44., 24.),
    (Up, 120., 132., 24., 24.),
    (Down, 120., 184., 24., 24.),
    (Left, 94., 158., 24., 24.),
    (Right, 146., 158., 24., 24.),
    (Y, 271., 72., 26., 26.),
    (X, 242., 101., 26., 26.),
    (B, 300., 101., 26., 26.),
    (A, 271., 130., 26., 26.),
];
// Device button center, and the origin of its clickable label.
const MOUSE_LABELS: &[(Button, f32, f32, f32, f32)] = &[
    (Middle, 350., 62., 491., 49.),
    (Extra, 279., 89., 51., 33.),
    (Side, 278., 131., 51., 144.),
];

fn mouse_hit(x: f32, y: f32) -> Option<Button> {
    MOUSE_LABELS
        .iter()
        .find(|(_, bx, by, lx, ly)| {
            ((x - bx).abs() < 16. && (y - by).abs() < 20.)
                || (0.0..=158.).contains(&(x - lx)) && (0.0..=58.).contains(&(y - ly))
        })
        .map(|k| k.0)
}

pub(super) fn mouse(
    ui: &mut Ui<'_>,
    selected: &mut Button,
    trigger: Option<Button>,
    held: &[Button],
    label: impl Fn(Button) -> String,
) {
    use cpui::{ColorStop, GradientShape};
    let pointer = ui.pointer();
    let t = ui.theme();
    let mut hover = None;
    let response = ui.canvas(700, 244).track_pointer().paint(|p| {
        if p.response().hovered()
            && let Some((x, y)) = pointer
        {
            let r = p.response().rect();
            hover = mouse_hit(x - r.x, y - r.y);
        }
        let edge = t.border_strong.mix(t.muted_foreground, 0.35);
        let mut shell = Path::new();
        shell
            .move_to(350., 10.)
            .cubic_to(398., 10., 416., 42., 419., 85.)
            .cubic_to(421., 110., 426., 140., 424., 166.)
            .cubic_to(422., 215., 391., 232., 350., 232.)
            .cubic_to(305., 232., 277., 209., 277., 166.)
            .cubic_to(277., 133., 280., 112., 281., 85.)
            .cubic_to(283., 42., 302., 10., 350., 10.)
            .close();
        let stops = [
            ColorStop::new(t.surface.mix(t.foreground, 0.09), 0.),
            ColorStop::new(t.surface, 0.52),
            ColorStop::new(t.surface.mix(t.background, 0.48), 1.),
        ];
        p.fill_path_gradient(
            &shell,
            FillRule::NonZero,
            GradientShape::Linear(140.),
            &stops,
            Rect::new(277., 10., 147., 222.),
        );
        p.stroke_path(&shell, StrokeStyle::new(1.3), edge);
        p.line((350., 11.), (350., 103.), 1.3, edge);
        let mut seam = Path::new();
        seam.move_to(281., 93.).quad_to(350., 115., 419., 93.);
        p.stroke_path(&seam, StrokeStyle::new(1.3), edge);
        p.rounded(Rect::new(337., 36., 26., 53.), 13., t.background);
        p.rounded(Rect::new(345., 122., 10., 4.), 2., t.accent);
        for y in [173., 180., 187.] {
            p.line((341., y), (359., y), 1.6, t.border_strong);
        }
        for &(button, x, y, lx, ly) in MOUSE_LABELS {
            let active = button == *selected;
            let highlighted = active || hover == Some(button) || held.contains(&button);
            let ink = if highlighted {
                t.accent
            } else {
                t.muted_foreground
            };
            let line = if highlighted { t.accent } else { edge };
            let (w, h) = if button == Middle {
                (16., 40.)
            } else {
                (10., 32.)
            };
            p.rounded(
                Rect::new(x - w / 2. - 2., y - h / 2. - 2., w + 4., h + 4.),
                w / 2. + 2.,
                t.background,
            );
            p.rounded(Rect::new(x - w / 2., y - h / 2., w, h), w / 2., ink);
            if button == Middle {
                for dy in [-10., -5., 0., 5., 10.] {
                    p.line((x - 5., y + dy), (x + 5., y + dy), 1., t.surface);
                }
            }
            let (from, to) = if button == Middle {
                (x + 13., lx)
            } else {
                (x - 7., lx + 158.)
            };
            let mut leader = Path::new();
            let mid = (from + to) / 2.;
            leader
                .move_to(from, y)
                .line_to(mid, y)
                .line_to((mid + to) / 2., ly + 29.)
                .line_to(to, ly + 29.);
            p.stroke_path(&leader, StrokeStyle::new(1.3), line);
            p.rounded(Rect::new(from - 2.5, y - 2.5, 5., 5.), 2.5, line);
            let surface = if highlighted {
                t.surface.mix(t.accent, 0.07)
            } else {
                t.surface
            };
            p.rounded(
                Rect::new(lx, ly, 158., 58.),
                12.,
                if highlighted { line } else { t.border },
            );
            p.rounded(Rect::new(lx + 1., ly + 1., 156., 56.), 11., surface);
            p.text(
                Font::ui(14.).bold(),
                (lx + 15., ly + 8.),
                button.name(),
                if highlighted { ink } else { t.foreground },
            );
            if active {
                p.rounded(Rect::new(lx + 135., ly + 15., 7., 7.), 3.5, t.accent);
            }
            let mut text = label(button);
            let font = Font::ui(12.);
            if p.measure(font, &text) > 128. {
                while p.measure(font, &text) > 114. {
                    text.pop();
                }
                text.push('…');
            }
            p.text(font, (lx + 15., ly + 31.), text, t.muted_foreground);
        }
    });
    if let Some(key) = hover {
        ui.tooltip(&response, format_args!("{}  ·  {}", key.name(), label(key)));
        if trigger != Some(key) {
            ui.set_cursor(cpui::CursorIcon::Pointer);
            if response.clicked() {
                *selected = key;
                ui.request_repaint();
            }
        }
    }
}

fn hit(x: f32, y: f32) -> Option<Button> {
    let keys = PAD_KEYS;
    let pad = 1.;
    keys.iter()
        .filter(|(_, cx, cy, w, h)| {
            (x - cx).abs() <= w / 2. + pad && (y - cy).abs() <= h / 2. + pad
        })
        .min_by(|a, b| {
            (x - a.1)
                .hypot(y - a.2)
                .total_cmp(&(x - b.1).hypot(y - b.2))
        })
        .map(|k| k.0)
}
pub(super) fn diagram(
    ui: &mut Ui<'_>,
    selected: &mut Button,
    trigger: Option<Button>,
    held: &[Button],
    axes: [f32; 4],
) {
    let t = ui.theme();

    let pointer = ui.pointer();
    let mut hover = None;
    let (width, height) = (344, 238);
    let response = ui.canvas(width, height).track_pointer().paint(|p| {
        let r = p.response().rect();
        if p.response().hovered()
            && let Some((x, y)) = pointer
        {
            hover = hit(x - r.x, y - r.y);
        }
        let outline = t.border_strong.mix(t.muted_foreground, 0.32);
        {
            let mut shape = Path::new();
            shape
                .move_to(81., 42.)
                .cubic_to(110., 43., 119., 57., 150., 57.)
                .line_to(194., 57.)
                .cubic_to(225., 57., 234., 43., 263., 42.)
                .cubic_to(314., 40., 329., 116., 338., 198.)
                .cubic_to(342., 242., 310., 243., 285., 211.)
                .line_to(254., 178.)
                .quad_to(244., 170., 232., 173.)
                .line_to(167., 173.)
                .quad_to(150., 173., 147., 190.)
                .quad_to(140., 207., 120., 207.)
                .quad_to(101., 207., 88., 189.)
                .quad_to(77., 184., 59., 211.)
                .cubic_to(34., 243., 2., 242., 6., 198.)
                .cubic_to(15., 116., 30., 40., 81., 42.)
                .close();
            p.fill_path(&shape, FillRule::NonZero, t.surface);
            p.stroke_path(&shape, StrokeStyle::new(1.5), outline);
            p.rounded(Rect::new(158., 65., 28., 4.), 2., t.accent);
            p.rounded(Rect::new(108., 129., 24., 58.), 6., t.muted);
            p.rounded(Rect::new(91., 146., 58., 24.), 6., t.muted);
        }
        for &(button, mut x, mut y, w, h) in PAD_KEYS {
            let active = button == *selected;
            let pressed = held.contains(&button);
            let layer = trigger == Some(button);
            let focus = hover == Some(button);
            let stick = matches!(button, L3 | R3);
            if stick {
                let offset = if button == L3 { 0 } else { 2 };
                p.circle((x, y), 26., 4., t.border);
                x += axes[offset] * 7.;
                y += axes[offset + 1] * 7.;
            }
            let rad = if matches!(button, Left | Right | Up | Down) {
                5.
            } else {
                h / 2.
            };
            let bg = if pressed {
                t.foreground
            } else if active {
                t.accent
            } else {
                t.muted
            };
            let fg = if pressed {
                t.surface
            } else if active {
                t.accent_foreground
            } else {
                t.foreground
            };
            if layer || focus || pressed || !active {
                let color = if layer || focus || pressed {
                    t.accent
                } else {
                    t.border
                };
                let d = if layer || focus { 2. } else { 1. };
                p.rounded(
                    Rect::new(x - w / 2. - d, y - h / 2. - d, w + 2. * d, h + 2. * d),
                    rad + d,
                    color,
                );
            }
            p.rounded(Rect::new(x - w / 2., y - h / 2., w, h), rad, bg);
            {
                let font = Font::ui(if matches!(button, Back | Start) {
                    10.
                } else {
                    12.
                })
                .bold();
                let name = button.name();
                p.text(font, (x - p.measure(font, name) / 2., y - 8.), name, fg);
            }
        }
    });
    if let Some(key) = hover {
        ui.set_cursor(cpui::CursorIcon::Pointer);
        ui.tooltip(&response, key.name());
        if response.clicked() && Some(key) != trigger {
            *selected = key;
            ui.request_repaint();
        }
    }
}
#[test]
fn every_button_has_a_distinct_hit_target() {
    for &(button, x, y, _, _) in PAD_KEYS {
        assert_eq!(hit(x, y), Some(button));
    }
    assert_eq!(PAD_KEYS.len(), super::PAD.len());
    for &(b, x, y, lx, ly) in MOUSE_LABELS {
        assert_eq!(mouse_hit(x, y), Some(b));
        assert_eq!(mouse_hit(lx + 30., ly + 30.), Some(b));
    }
    assert_eq!(hit(0., 0.), None);
}

#[cfg(test)]
mod clicks {
    use super::*;
    use cpui::{App, Context, Offscreen, Theme};
    struct Demo(Button);
    impl App for Demo {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            if self.0.mouse() {
                mouse(ui, &mut self.0, None, &[], |_| "默认".into());
            } else {
                diagram(ui, &mut self.0, None, &[], [0.; 4]);
            }
        }
    }
    #[test]
    fn clicking_a_drawn_key_selects_it() {
        for (start, point, expected) in [
            (Side, (350., 62.), Middle),
            (Middle, (80., 170.), Side),
            (RT, (242., 101.), X),
        ] {
            let mut app = Demo(start);
            let mut target = Offscreen::new(730., 250., 1.).unwrap();
            let mut ctx = Context::new(Theme::light());
            for _ in 0..3 {
                ctx.frame(&mut target, &mut app);
            }
            ctx.input.pointer = Some(point);
            (ctx.input.pressed, ctx.input.down) = (true, true);
            ctx.frame(&mut target, &mut app);
            (ctx.input.released, ctx.input.down) = (true, false);
            ctx.frame(&mut target, &mut app);
            assert_eq!(app.0, expected);
        }
    }
}
