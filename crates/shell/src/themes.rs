//! Full themes (T-145). A theme is a handful of source colours (background,
//! text, accent, three status colours and twelve syntax colours) plus the fonts
//! it comes with; [`build`] derives the rest of the UI palette from them and
//! nudges any text colour that would fall short of the contrast the app needs.
use crate::theme::{Appearance, Colors, DiffColors, Theme, contrast, mix};

/// Syntax colours by family: comment, keyword, string, number, type,
/// function, property, tag, attribute, operator, plain, invalid.
pub type Syn = [u32; 12];

#[derive(Debug, Clone, Copy)]
pub struct ThemeDef {
    pub id: &'static str,
    pub name: &'static str,
    pub appearance: Appearance,
    pub bg: u32,
    pub fg: u32,
    pub accent: u32,
    pub success: u32,
    pub deletion: u32,
    pub warn: u32,
    pub syn: Syn,
    /// The code font the theme comes with (the user's own choice wins).
    pub code_font: Option<&'static str>,
    /// The interface font it comes with; `None` = the system font.
    pub ui_font: Option<&'static str>,
}

const VICTOR: &str = "VictorMono Nerd Font";

macro_rules! def {
    ($id:literal, $name:literal, $app:ident, bg $bg:literal, fg $fg:literal, accent $ac:literal,
     ok $ok:literal, bad $bad:literal, warn $warn:literal, syn [$($s:literal),* $(,)?],
     code $code:expr, ui $ui:expr) => {
        ThemeDef {
            id: $id,
            name: $name,
            appearance: Appearance::$app,
            bg: $bg,
            fg: $fg,
            accent: $ac,
            success: $ok,
            deletion: $bad,
            warn: $warn,
            syn: [$($s),*],
            code_font: $code,
            ui_font: $ui,
        }
    };
}

pub const THEMES: &[ThemeDef] = &[
    def!("dracula", "Dracula", Dark, bg 0x282a36, fg 0xf8f8f2, accent 0xbd93f9,
        ok 0x50fa7b, bad 0xff5555, warn 0xf1fa8c,
        syn [0x7d8bb8, 0xff79c6, 0xf1fa8c, 0xbd93f9, 0x8be9fd, 0x50fa7b, 0x66d9ef, 0xff79c6, 0x50fa7b, 0xff79c6, 0xf8f8f2, 0xff5555],
        code Some(VICTOR), ui None),
    def!("github-light", "GitHub Light", Light, bg 0xffffff, fg 0x1f2328, accent 0x0969da,
        ok 0x1a7f37, bad 0xcf222e, warn 0x9a6700,
        syn [0x6e7781, 0xcf222e, 0x0a3069, 0x0550ae, 0x953800, 0x8250df, 0x0550ae, 0x116329, 0x0550ae, 0xcf222e, 0x1f2328, 0x82071e],
        code None, ui None),
];

/// The theme called `id`.
pub fn find(id: &str) -> Option<&'static ThemeDef> {
    THEMES.iter().find(|t| t.id == id)
}

/// Move `fg` toward `target` until it reaches `min` contrast on every `bgs`.
fn ensure(mut fg: u32, bgs: &[u32], min: f32, target: u32) -> u32 {
    for _ in 0..40 {
        if bgs.iter().all(|&bg| contrast(fg, bg) >= min) {
            break;
        }
        fg = mix(fg, target, 0.06);
    }
    fg
}

fn rgba(rgb: u32, alpha: u32) -> u32 {
    (rgb << 8) | alpha
}

/// The whole UI theme of `d`.
pub fn build(d: &ThemeDef) -> Theme {
    let dark = d.appearance == Appearance::Dark;
    let (black, white) = (0x000000, 0xffffff);
    let toward = if dark { white } else { black };
    let bg = d.bg;
    let sunken = if dark {
        mix(bg, black, 0.28)
    } else {
        mix(bg, black, 0.04)
    };
    let sunken2 = mix(bg, d.fg, if dark { 0.10 } else { 0.08 });
    let code_bg = if dark {
        mix(bg, black, 0.12)
    } else {
        mix(bg, black, 0.025)
    };
    let surfaces = [bg, sunken, code_bg];

    let ink = ensure(d.fg, &surfaces, 7.5, toward);
    let muted = ensure(mix(ink, bg, 0.28), &surfaces, 4.8, toward);
    let faint = ensure(mix(ink, bg, 0.52), &[bg], 3.2, toward);
    let accent = d.accent;
    let mut brand = ensure(accent, &surfaces, 4.8, toward);
    for _ in 0..40 {
        if contrast(brand, mix(bg, brand, 0.12)) >= 4.7 {
            break;
        }
        brand = mix(brand, toward, 0.06);
    }
    let brand_fg = if contrast(black, accent) >= contrast(white, accent) {
        0x0b0c0e
    } else {
        0xffffff
    };
    let status = |c: u32| {
        // Readable as text on the surfaces and on its own 12 % tint.
        let mut c = ensure(c, &surfaces, 3.4, toward);
        for _ in 0..40 {
            if contrast(c, mix(bg, c, 0.12)) >= 4.6 {
                break;
            }
            c = mix(c, toward, 0.06);
        }
        c
    };
    let (success, deletion, warn) = (status(d.success), status(d.deletion), status(d.warn));
    let edge = if dark { d.fg } else { black };
    let glass = white;
    let colors = Colors {
        brand,
        brand_fg,
        ink,
        muted,
        faint,
        surface: bg,
        sunken,
        sunken2,
        code_bg,
        hairline: rgba(edge, if dark { 0x14 } else { 0x0f }),
        hairline_strong: rgba(edge, if dark { 0x1f } else { 0x1a }),
        glass_subtle: rgba(
            if dark { d.fg } else { glass },
            if dark { 0x0d } else { 0x47 },
        ),
        glass_surface: rgba(bg, 0x8c),
        glass_hover: rgba(
            if dark { d.fg } else { glass },
            if dark { 0x1a } else { 0xbf },
        ),
        glass_strong: rgba(bg, if dark { 0xe6 } else { 0xc7 }),
        glass_border: rgba(
            if dark { d.fg } else { glass },
            if dark { 0x1f } else { 0x8c },
        ),
        accent,
        accent_hover: mix(accent, toward, 0.2),
        accent_pressed: mix(accent, black, 0.2),
        accent_border: mix(accent, bg, 0.35),
        success,
        deletion,
        note_fg: warn,
        note_bg: mix(bg, warn, if dark { 0.2 } else { 0.18 }),
        tooltip_bg: rgba(bg, 0xf0),
        frame: if dark { sunken } else { mix(bg, black, 0.08) },
        card: rgba(bg, 0xf0),
        panel: if dark {
            rgba(sunken, 0x80)
        } else {
            rgba(bg, 0xb3)
        },
        aurora: if dark {
            [
                mix(sunken, accent, 0.05),
                mix(sunken, bg, 0.5),
                mix(sunken, accent, 0.24),
            ]
        } else {
            [
                mix(bg, accent, 0.12),
                mix(bg, accent, 0.06),
                mix(bg, d.success, 0.10),
            ]
        },
        glass_base: if dark {
            mix(bg, black, 0.5)
        } else {
            mix(bg, white, 0.35)
        },
    };
    let green = status(if dark { 0x78c995 } else { 0x257343 });
    let add_bg = mix(bg, green, if dark { 0.18 } else { 0.16 });
    let del_bg = mix(bg, deletion, if dark { 0.18 } else { 0.16 });
    let diff = DiffColors {
        text: ensure(ink, &[add_bg, del_bg, code_bg], 7.3, toward),
        muted,
        faint: mix(ink, bg, 0.62),
        border: mix(bg, d.fg, if dark { 0.14 } else { 0.18 }),
        add_bg,
        del_bg,
        add_word_bg: mix(bg, green, if dark { 0.34 } else { 0.32 }),
        del_word_bg: mix(bg, deletion, if dark { 0.34 } else { 0.32 }),
        add_rail: green,
        del_rail: deletion,
        hunk_bg: code_bg,
    };
    let mut syn = d.syn;
    for (i, c) in syn.iter_mut().enumerate() {
        // Comments recede; everything else stays readable on the code.
        let min = if i == 0 { 2.8 } else { 3.6 };
        *c = ensure(*c, &[code_bg, diff.add_bg, diff.del_bg], min, toward);
    }
    Theme {
        appearance: d.appearance,
        colors,
        diff,
        repo_color: None,
        syn: Some(syn),
    }
}
