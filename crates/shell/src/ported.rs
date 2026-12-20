//! Editor palettes adapted for the review surfaces and diff backgrounds.
//! Sources (VS Code Marketplace): Omarchy by just-a-man (MIT), Cursor Dark by evanlong (no licence
//! stated), Cute Cupcake by jenna-studio (MIT). None of them sets a font; the
//! `code_font` / `ui_font` of each are our picks (T-154); since T-200 only
//! OpenMono ships with the app (T-214), so a theme's font applies when installed.

use crate::theme::{Appearance, Colors, DiffColors, Theme, mix};

/// Syntax colours by family: comment, keyword, string, number, type,
/// function, property, tag, attribute, operator, plain, invalid.
pub type Syn = [u32; 12];

/// One ported theme: the colours the app needs, picked from the original.
#[derive(Debug, Clone, Copy)]
pub struct Ported {
    pub id: &'static str,
    pub name: &'static str,
    pub appearance: Appearance,
    /// Editor background: cards and code.
    pub editor: u32,
    /// Side bar background: the sidebar panel.
    pub side: u32,
    /// Behind the cards: the window.
    pub window: u32,
    pub line_hl: u32,
    pub hover: u32,
    pub selected: u32,
    pub border: u32,
    pub group_border: u32,
    /// Tooltips and widgets.
    pub widget: u32,
    /// Outline of a focused element.
    pub focus: u32,
    /// Fill of buttons, and the text on it.
    pub button: u32,
    pub button_fg: u32,
    /// The accent as text and outlines (the button colour when it reads).
    pub brand: u32,
    pub ink: u32,
    pub muted: u32,
    pub faint: u32,
    pub ok: u32,
    pub bad: u32,
    pub warn: u32,
    pub add_rail: u32,
    pub del_rail: u32,
    pub add_bg: u32,
    pub del_bg: u32,
    pub add_word: u32,
    pub del_word: u32,
    pub syn: Syn,
    /// Fonts that suit the theme (the user's own choice wins afterwards).
    pub code_font: &'static str,
    pub ui_font: Option<&'static str>,
}

/// The theme used when none (or an unknown one) is chosen.
pub const DEFAULT_ID: &str = "cursor-dark";

pub const PORTED: &[Ported] = &[
    Ported {
        id: "cursor-dark",
        name: "Cursor Dark",
        appearance: Appearance::Dark,
        editor: 0x181818,
        side: 0x141414,
        window: 0x141414,
        line_hl: 0x262626,
        hover: 0x262626,
        selected: 0x313131,
        border: 0x282828,
        group_border: 0x282828,
        widget: 0x141414,
        focus: 0x383838,
        button: 0x81a1c1,
        button_fg: 0x191c22,
        brand: 0x81a1c1,
        ink: 0xf0f0f0,
        muted: 0x9a9a9a,
        faint: 0x666666,
        ok: 0x3fa266,
        bad: 0xfc6b83,
        warn: 0xf1b467,
        add_rail: 0x3fa266,
        del_rail: 0xe34671,
        add_bg: 0x203428,
        del_bg: 0x381322,
        add_word: 0x24412f,
        del_word: 0x5c3138,
        syn: [
            0x9a9a9a, 0x82d2ce, 0xe394dc, 0xebc88d, 0x87c3ff, 0xefb080, 0xd6d6dd, 0xaaa0fa,
            0xaaa0fa, 0xd6d6dd, 0xf0f0f0, 0xe34671,
        ],
        code_font: "GeistMono Nerd Font",
        ui_font: None,
    },
    Ported {
        id: "omarchy",
        name: "Omarchy",
        appearance: Appearance::Dark,
        editor: 0x2e3440,
        side: 0x2e3440,
        window: 0x2e3440,
        line_hl: 0x3b4252,
        hover: 0x3b4252,
        selected: 0x3b4955,
        border: 0x3b4252,
        group_border: 0x3b4252,
        widget: 0x2e3440,
        focus: 0x88c0d0,
        button: 0x88c0d0,
        button_fg: 0x2e3440,
        brand: 0x88c0d0,
        ink: 0xe5e9f0,
        muted: 0xbcc5d5,
        faint: 0x929fb5,
        ok: 0xa3be8c,
        bad: 0xff94a0,
        warn: 0xebcb8b,
        add_rail: 0xa3be8c,
        del_rail: 0xdf8892,
        add_bg: 0x35483e,
        del_bg: 0x49373d,
        add_word: 0x495d4d,
        del_word: 0x59404a,
        syn: [
            0xaebad0, 0xadccee, 0xa3be8c, 0xb48ead, 0x8fbcbb, 0x88c0d0, 0x8fbcbb, 0x81a1c1,
            0x8fbcbb, 0x81a1c1, 0xe5e9f0, 0xff94a0,
        ],
        code_font: "MonaspiceNe Nerd Font",
        ui_font: Some("MonaspiceNe Nerd Font"),
    },
    Ported {
        id: "cute-cupcake",
        name: "Cute Cupcake",
        appearance: Appearance::Light,
        editor: 0xfffcf4,
        side: 0xf3eef9,
        window: 0xf8f4ec,
        line_hl: 0xf2ecf6,
        hover: 0xebe4f1,
        selected: 0xe7d9ee,
        border: 0xddd4e2,
        group_border: 0xcbbfd3,
        widget: 0xfffcf4,
        focus: 0xa26293,
        button: 0x9b376f,
        button_fg: 0xffffff,
        brand: 0x933466,
        ink: 0x382e41,
        muted: 0x645570,
        faint: 0x796b80,
        ok: 0x196943,
        bad: 0xa42549,
        warn: 0x875410,
        add_rail: 0x44875b,
        del_rail: 0xbe5371,
        add_bg: 0xe2f3e5,
        del_bg: 0xfbe5eb,
        add_word: 0xbfe5cb,
        del_word: 0xf5c1cf,
        syn: [
            0x675870, 0x702894, 0x655005, 0x085d3a, 0x0b585a, 0x205492, 0x115358, 0x92205e,
            0x165738, 0x92205e, 0x382e41, 0xa42549,
        ],
        code_font: "VictorMono Nerd Font",
        ui_font: Some("Avenir Next"),
    },
];

pub fn find(id: &str) -> Option<&'static Ported> {
    PORTED.iter().find(|t| t.id == id)
}

pub fn default_theme() -> &'static Ported {
    find(DEFAULT_ID).unwrap_or(&PORTED[0])
}

/// The whole UI theme of `d`.
pub fn build(d: &Ported) -> Theme {
    let dark = d.appearance == Appearance::Dark;
    let opaque = |c: u32| (c << 8) | 0xff;
    let toward = if dark { 0xffffff } else { 0x000000 };
    let colors = Colors {
        brand: d.brand,
        brand_fg: d.button_fg,
        ink: d.ink,
        muted: d.muted,
        faint: d.faint,
        surface: d.editor,
        sunken: d.window,
        sunken2: d.line_hl,
        code_bg: d.editor,
        hairline: opaque(d.border),
        hairline_strong: opaque(d.group_border),
        glass_subtle: opaque(d.line_hl),
        glass_surface: opaque(d.editor),
        glass_hover: opaque(d.selected),
        glass_strong: opaque(d.editor),
        glass_border: opaque(d.group_border),
        accent: d.button,
        accent_hover: mix(d.button, toward, 0.12),
        accent_pressed: mix(d.button, 0x000000, 0.2),
        accent_border: d.focus,
        success: d.ok,
        deletion: d.bad,
        note_fg: d.warn,
        note_bg: mix(d.editor, d.warn, if dark { 0.2 } else { 0.18 }),
        tooltip_bg: opaque(d.widget),
        frame: d.window,
        card: opaque(d.editor),
        panel: opaque(d.side),
        aurora: [d.editor; 3],
        glass_base: d.window,
    };
    let diff = DiffColors {
        text: d.ink,
        muted: d.muted,
        faint: d.faint,
        border: d.border,
        add_bg: d.add_bg,
        del_bg: d.del_bg,
        add_word_bg: d.add_word,
        del_word_bg: d.del_word,
        add_rail: d.add_rail,
        del_rail: d.del_rail,
        hunk_bg: d.editor,
    };
    Theme {
        appearance: d.appearance,
        colors,
        diff,
        repo_color: None,
        syn: Some(d.syn),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ported_theme_names_a_font_and_the_picker_finds_it() {
        for p in PORTED {
            assert!(!p.code_font.is_empty(), "{}", p.id);
            assert_eq!(crate::theme::fonts_of(p.id), (Some(p.code_font), p.ui_font));
        }
    }

    #[test]
    fn cupcake_accent_reads_as_text_on_its_cream() {
        let p = find("cute-cupcake").unwrap();
        let lum = |c: u32| {
            let f = |v: u32| {
                let x = v as f64 / 255.;
                if x <= 0.03928 {
                    x / 12.92
                } else {
                    ((x + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * f(c >> 16 & 255) + 0.7152 * f(c >> 8 & 255) + 0.0722 * f(c & 255)
        };
        let (a, b) = (lum(p.brand), lum(p.editor));
        assert!((b + 0.05) / (a + 0.05) >= 4.5);
    }
}
