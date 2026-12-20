//! Base components in the 1git style. Every screen builds from these, so the
//! look stays consistent: keycap chips, mnemonic labels, section labels,
//! buttons, list rows, the floating glass bar, tooltips, badges and icons.
//!
//! All colors and sizes come from `shell::theme`; no hex values here.

use gpui::{
    AnyView, App, Div, ElementId, FontWeight, IntoElement, ParentElement, Render, SharedString,
    Stateful, Styled, Svg, Window, div, prelude::*, px, rgb, rgba, svg,
};
use shell::theme::{Theme, scale};

use crate::assets::Icon;

/// An outline icon tinted with `color` (`0xRRGGBB`).
pub fn icon(icon: Icon, size: f32, color: u32) -> Svg {
    svg()
        .path(icon.path())
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

/// A text size or line height drawn for the default interface size, scaled
/// by the user's interface size (Settings, T-156).
pub fn fs(v: f32) -> gpui::Pixels {
    px((v * crate::settings::ui_scale()).round())
}

fn prefers_reduced_motion() -> bool {
    use std::sync::OnceLock;
    static SYSTEM: OnceLock<bool> = OnceLock::new();
    *SYSTEM.get_or_init(|| {
        // Tests must not depend on the machine's accessibility setting
        // (the CI runner has "Reduce motion" on).
        !cfg!(test)
            && cfg!(target_os = "macos")
            && shell::platform::command("defaults")
                .args(["read", "com.apple.universalaccess", "reduceMotion"])
                .output()
                .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
    })
}
static SPINNER_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The waiting animation: a braille spinner frame, the same everywhere. It
/// turns with the clock, so every spinner on screen is in step. Drawing one
/// marks the frame, and the view asks for the next (`take_spinner_seen`).
pub fn spinner() -> &'static str {
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    // A spinner says "busy", it is not decoration: it turns even with
    // Animations off, unless the reviewer asked for reduced motion.
    if prefers_reduced_motion() {
        return "…";
    }
    SPINNER_SEEN.store(true, std::sync::atomic::Ordering::Relaxed);
    let ms = EPOCH
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as usize;
    FRAMES[ms / 90 % FRAMES.len()]
}

/// Whether a spinner was drawn since the last call.
pub fn take_spinner_seen() -> bool {
    SPINNER_SEEN.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// A small key chip: `esc`, `⌘B`, `L`. 1git style: sm text, 4px radius,
/// strong hairline border, `sunken2` fill, faint text.
pub fn keycap(t: &Theme, label: impl Into<SharedString>) -> Div {
    if !crate::settings::show_shortcuts() {
        return div().hidden();
    }
    // muted, not faint: a key hint is read at a glance (T-136)
    keycap_in(t, label, t.colors.muted)
}

/// A keycap whose letter is drawn in `color`.
pub fn keycap_in(t: &Theme, label: impl Into<SharedString>, color: u32) -> Div {
    div()
        .flex_none()
        .h(px(KEYCAP_HEIGHT))
        .font_family("OpenMono")
        .min_w(px(KEYCAP_HEIGHT))
        .px(px(scale::spacing(1.)))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(crate::settings::rr(scale::RADIUS_SM)))
        .border_1()
        .border_color(rgba(t.colors.hairline_strong))
        .bg(rgb(t.colors.sunken2))
        .text_size(fs(scale::text("sm").0))
        .line_height(px(KEYCAP_HEIGHT - 2.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(color))
        .child(SharedString::from(shell::platform::key_text(&label.into())))
}

/// Height of a keycap chip.
pub const KEYCAP_HEIGHT: f32 = 18.;

/// A label whose first letter is its shortcut, drawn as a keycap:
/// `[C]onversation`, `[V]erdict`, `[Q]ueue`. With `show_key == false` the
/// label is plain text (used where the key does not apply right now).
pub fn mnemonic(t: &Theme, label: &str, show_key: bool) -> Div {
    let (key, rest) = split_mnemonic(label);
    let row = div().flex().items_center().gap(px(scale::spacing(1.)));
    if !show_key || !crate::settings::show_shortcuts() || key.is_empty() {
        return row.child(label.to_string());
    }
    row.child(keycap(t, key)).child(rest)
}

/// `("C", "onversation")` for `"Conversation"`; the key is upper-cased.
pub fn split_mnemonic(label: &str) -> (String, String) {
    let mut chars = label.chars();
    match chars.next() {
        Some(c) => (c.to_uppercase().to_string(), chars.as_str().to_string()),
        None => (String::new(), String::new()),
    }
}

/// A keycap followed by a short description: `[↵] review`.
pub fn hint(t: &Theme, key: &str, label: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(scale::spacing(1.5)))
        .text_size(fs(scale::text("md").0))
        .text_color(rgb(t.colors.muted))
        .child(keycap(t, key.to_string()).group_hover("shortcut", |s| {
            s.bg(rgba(t.colors.glass_hover))
                .text_color(rgb(t.colors.ink))
        }))
        .child(label.to_string())
}

/// Use the same neutral fill for selections and metadata in either appearance.
pub fn control_fill(t: &Theme) -> u32 {
    with_alpha(t.colors.ink, 0x18)
}

/// Match the first line of the step title, even at larger interface sizes.
pub fn step_number() -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .min_w(fs(24.))
        .h(fs(22.))
        .text_size(fs(14.))
        .line_height(fs(22.))
        .font_weight(FontWeight::MEDIUM)
}

pub fn suggested_steps(t: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_color(rgb(t.colors.ink))
        .text_size(fs(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon(Icon::List, 17., t.colors.muted))
        .child("Suggested steps")
}

/// Quiet section headings keep their original capitalization.
pub fn section_label(t: &Theme, text: &str) -> Div {
    div()
        .text_size(fs(scale::text("sm").0))
        .line_height(px(scale::text("sm").1))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(t.colors.faint))
        .child(text.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// High-contrast fill, the screen's one main action ("Start the review", "Approve").
    Primary,
    /// Flat grey fill ("Comment now", "Request changes").
    Secondary,
    /// No fill until hovered ("Cancel", "Discard").
    Ghost,
    /// Grey fill with the deletion colour for its text: a verdict that blocks
    /// the merge ("Request changes").
    Danger,
    /// `Secondary` on a card that is itself grey (an agent note): filled as
    /// `Secondary` is on hover, the label and the key hint a little brighter,
    /// so they don't sink into the card.
    Card,
}

/// A 28px button: optional leading icon, label, optional trailing keycap.
pub fn button(
    t: &Theme,
    id: impl Into<ElementId>,
    kind: ButtonKind,
    leading: Option<Icon>,
    label: &str,
    key: Option<&str>,
) -> Stateful<Div> {
    let key = key.filter(|_| crate::settings::show_shortcuts());
    let (frame, fg) = button_frame(t, id, kind, leading);
    frame
        .flex_none()
        .child(label.to_string())
        .when_some(key, |d, k| d.child(button_key(t, kind, k, fg)))
}

/// A [`button`] for a row that stays on one line as the window narrows
/// (UI review 2026-12-16): past its first two words, which stay together,
/// the label gives way to an ellipsis.
pub fn fitted_button(
    cx: &App,
    t: &Theme,
    id: impl Into<ElementId>,
    kind: ButtonKind,
    leading: Option<Icon>,
    label: &str,
    key: Option<&str>,
) -> Stateful<Div> {
    let key = key.filter(|_| crate::settings::show_shortcuts());
    let (head, rest) = match label.match_indices(' ').nth(1) {
        Some((at, _)) => label.split_at(at),
        None => (label, ""),
    };
    let size = fs(scale::text("md").0);
    let gap = scale::spacing(1.5);
    let ellipsis = text_width(cx, "…", size, FontWeight::MEDIUM);
    // The narrowest it gets: padding, icon, the first two words and an
    // ellipsis, the key, and the border of a filled one.
    let min = 2. * scale::CONTROL_PADDING
        + leading.map_or(0., |_| scale::ICON_SM + gap)
        + text_width(cx, head, size, FontWeight::MEDIUM)
        + if rest.is_empty() { 0. } else { ellipsis }
        + key.map_or(0., |k| gap + keycap_width(cx, k))
        + 2.;
    let (frame, fg) = button_frame(t, id, kind, leading);
    frame
        .flex_shrink(1.)
        .min_w(px(min.ceil()))
        .overflow_hidden()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .child(head.to_string()),
                )
                .when(!rest.is_empty(), |d| {
                    d.child(
                        div()
                            .min_w(px(ellipsis))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(rest.to_string()),
                    )
                }),
        )
        .when_some(key, |d, k| d.child(button_key(t, kind, k, fg)))
}

/// The key chip of a [`button`].
fn button_key(t: &Theme, kind: ButtonKind, key: &str, fg: u32) -> Div {
    match kind {
        ButtonKind::Primary => keycap_in(t, key.to_string(), fg)
            .bg(gpui::transparent_black())
            .border_color(gpui::transparent_black()),
        ButtonKind::Card => keycap_in(t, key.to_string(), fg),
        _ => keycap(t, key.to_string()),
    }
}

/// A [`keycap`]'s width for `key`.
pub(crate) fn keycap_width(cx: &App, key: &str) -> f32 {
    let text = shell::platform::key_text(key);
    let ts = cx.text_system();
    let font = ts.resolve_font(&gpui::font("OpenMono"));
    let w: f32 = text
        .chars()
        .filter_map(|ch| ts.advance(font, fs(scale::text("sm").0), ch).ok())
        .map(|a| f32::from(a.width))
        .sum();
    (w + 2. * scale::spacing(1.) + 2.).max(KEYCAP_HEIGHT)
}

/// The interface font at `weight`, as text is drawn.
fn ui_font(weight: FontWeight) -> gpui::Font {
    let family = crate::settings::ui_font().unwrap_or_else(|| ".SystemUIFont".into());
    gpui::Font {
        weight,
        ..gpui::font(family)
    }
}

/// How wide `text` is drawn in the interface font.
pub fn text_width(cx: &App, text: &str, size: gpui::Pixels, weight: FontWeight) -> f32 {
    let ts = cx.text_system();
    let id = ts.resolve_font(&ui_font(weight));
    text.chars()
        .filter_map(|c| ts.advance(id, size, c).ok())
        .map(|a| f32::from(a.width))
        .sum()
}

/// The line height that puts text of `size` on the baseline of `lead` text
/// drawn `lead_lh` tall, when both boxes share a top edge. GPUI has no
/// baseline alignment: aligned at the bottom, smaller text sat lower than a
/// title beside it (UI review 2026-12-16).
pub fn baseline_line_height(
    cx: &App,
    size: gpui::Pixels,
    weight: FontWeight,
    lead: (gpui::Pixels, FontWeight, gpui::Pixels),
) -> gpui::Pixels {
    let ts = cx.text_system();
    let (lead_size, lead_weight, lead_lh) = lead;
    let base = ts.baseline_offset(
        ts.resolve_font(&gpui::Font {
            weight: lead_weight,
            ..gpui::font("OpenMono")
        }),
        lead_size,
        lead_lh,
    );
    let id = ts.resolve_font(&ui_font(weight));
    // baseline = (lh - ascent - descent) / 2 + ascent, solved for lh.
    base * 2. - ts.ascent(id, size) + ts.descent(id, size)
}

pub fn primary_hover(t: &Theme) -> u32 {
    shell::theme::mix(t.colors.ink, t.colors.surface, 0.12)
}

/// A button's body without its label: the fill, border, hover, the leading
/// icon; and the colour of its text.
fn button_frame(
    t: &Theme,
    id: impl Into<ElementId>,
    kind: ButtonKind,
    leading: Option<Icon>,
) -> (Stateful<Div>, u32) {
    let c = &t.colors;
    let (bg, hover, fg, border) = match kind {
        ButtonKind::Primary => (
            Some(rgb(c.ink)),
            rgb(primary_hover(t)),
            c.surface,
            Some(rgb(c.ink)),
        ),
        ButtonKind::Secondary => (Some(rgb(c.sunken2)), rgba(c.glass_hover), c.ink, None),
        ButtonKind::Ghost => (None, rgba(c.glass_hover), c.muted, None),
        ButtonKind::Danger => (Some(rgb(c.sunken2)), rgba(c.glass_hover), c.deletion, None),
        // Filled as a hovered `Secondary` is, so it shows on a grey card.
        ButtonKind::Card => (
            Some(rgba(c.glass_hover)),
            rgba(c.glass_hover),
            crisp(t, c.ink),
            None,
        ),
    };
    let frame = div()
        .id(id)
        .h(px(scale::CONTROL_MD))
        .px(px(scale::CONTROL_PADDING))
        .flex()
        .items_center()
        .gap(px(scale::spacing(1.5)))
        .rounded(px(crate::settings::rr(8.)))
        .text_size(fs(scale::text("md").0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(fg))
        .cursor_pointer()
        .when_some(bg, |d, bg| d.bg(bg))
        .border_1()
        .border_color(border.unwrap_or_else(|| rgba(0)))
        .focusable()
        .focus_visible(|s| s.border_color(rgb(c.muted)))
        .hover(move |s| s.bg(hover))
        .when_some(leading, |d, i| d.child(icon(i, scale::ICON_SM, fg)));
    (frame, fg)
}

/// `color` pushed 40% towards the extreme (white or black) that stands out
/// most from a grey fill: the same hue, a little more contrast.
fn crisp(t: &Theme, color: u32) -> u32 {
    let fill = t.colors.sunken2;
    let extreme =
        if shell::theme::contrast(0xffffff, fill) >= shell::theme::contrast(0x000000, fill) {
            0xffffff
        } else {
            0x000000
        };
    shell::theme::mix(color, extreme, 0.4)
}

/// A bare outline icon button (refresh, search, sliders).
pub fn icon_button(t: &Theme, id: impl Into<ElementId>, i: Icon, active: bool) -> Stateful<Div> {
    let color = if active { t.colors.ink } else { t.colors.muted };
    div()
        .id(id)
        .flex_none()
        .size(px(scale::CONTROL_MD))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(crate::settings::rr(8.)))
        .cursor_pointer()
        .border_1()
        .border_color(gpui::transparent_black())
        .focusable()
        .focus_visible(|s| s.border_color(rgb(t.colors.muted)))
        .when(active, |d| d.bg(rgba(t.colors.glass_hover)))
        .hover(|s| s.bg(rgba(t.colors.glass_hover)))
        .child(icon(i, scale::ICON_MD, color))
}

/// A full-width list row; the selected row gets a rounded `sunken2` fill.
pub fn list_row(t: &Theme, id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    list_row_with(t, id, selected, true)
}

/// `list_row`, with the hover fill optional: a caller that fades it in
/// itself (the queue, T-137) turns the instant one off.
pub fn list_row_with(
    t: &Theme,
    id: impl Into<ElementId>,
    selected: bool,
    hover: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .min_h(px(scale::ITEM_HEIGHT))
        .px(px(scale::CONTROL_PADDING))
        .py(px(scale::spacing(1.5)))
        .flex()
        .items_center()
        .gap(px(scale::spacing(2.5)))
        .rounded(px(crate::settings::rr(10.)))
        .cursor_pointer()
        .when(selected, |d| d.bg(rgb(t.colors.sunken2)))
        .when(!selected && hover, |d| {
            d.hover(|s| s.bg(rgba(t.colors.glass_subtle)))
        })
}

/// Floating translucent pill for overlays: "Start the review", the visual-mode
/// pill, key-hint footers. Callers position it (e.g. `absolute().bottom_4()`).
pub fn glass_bar(t: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(scale::spacing(3.)))
        .px(px(scale::spacing(3.)))
        .py(px(scale::spacing(2.)))
        .rounded(px(crate::settings::pill()))
        .bg(rgba(t.colors.glass_strong))
        .border_1()
        .border_color(rgba(t.colors.glass_border))
        .shadow_lg()
}

/// Amber count pill used for tab badges and agent-note counts: `3`, `99+`.
pub fn badge(t: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .h(px(18.))
        .px(px(scale::spacing(1.5)))
        .flex()
        .items_center()
        .rounded(px(crate::settings::rr(8.)))
        .bg(rgb(t.colors.note_bg))
        .text_size(fs(scale::text("sm").0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(t.colors.note_fg))
        .child(text.into())
}

/// A round letter avatar as in the videos: a solid colored circle with a
/// white initial (`F` for fff, `D` for demo).
pub fn avatar(_t: &Theme, label: &str, size: f32, color: u32) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::linear_gradient(
            135.,
            gpui::linear_color_stop(rgb(color), 0.),
            gpui::linear_color_stop(rgba(with_alpha(color, 0xb0)), 1.),
        ))
        .text_size(px((size * 0.5).round()))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0xffffff))
        .child(split_mnemonic(label).0)
}

/// The agent's logo by its command name: Claude's or omp's mark, else a
/// robot outline.
pub fn agent_icon(t: &Theme, agent: &str, size: f32) -> gpui::AnyElement {
    let name = agent.to_ascii_lowercase();
    if name.contains("codex") {
        return svg()
            .path("logos/codex.svg")
            .flex_none()
            .size(px(size))
            .text_color(rgb(t.colors.ink))
            .into_any_element();
    }
    let logo = if name.contains("claude") {
        Some("logos/claude.svg")
    } else if name == "omp" || name.contains("oh-my-pi") {
        // Its white bar is drawn dark on a light palette.
        Some(if t.appearance == shell::theme::Appearance::Light {
            "logos/omp-light.svg"
        } else {
            "logos/omp.svg"
        })
    } else {
        None
    };
    match logo {
        Some(path) => gpui::img(path)
            .flex_none()
            .size(px(size))
            .into_any_element(),
        None => icon(crate::assets::Icon::Bot, size, t.colors.ink).into_any_element(),
    }
}

/// A thin horizontal progress bar, `done` in success green.
pub fn progress_bar(t: &Theme, fraction: f32) -> Div {
    let fraction = fraction.clamp(0., 1.);
    div()
        .w_full()
        .h(px(4.))
        .rounded(px(crate::settings::pill()))
        .bg(rgba(t.colors.hairline_strong))
        .child(
            div()
                .h_full()
                .w(gpui::relative(fraction))
                .rounded(px(crate::settings::pill()))
                .bg(rgb(t.colors.success)),
        )
}

/// A hairline divider (1px, horizontal).
pub fn hairline(t: &Theme) -> Div {
    div().w_full().h(px(1.)).bg(rgba(t.colors.hairline))
}

/// Tooltip content view, for `.tooltip(tooltip(t, "Review queue"))`.
pub struct Tooltip {
    text: SharedString,
    key: Option<SharedString>,
    theme: Theme,
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        div()
            .flex()
            .items_center()
            .gap(px(scale::spacing(1.5)))
            .px(px(scale::spacing(2.)))
            .py(px(scale::spacing(1.)))
            .rounded(px(crate::settings::rr(8.)))
            .bg(rgba(t.colors.tooltip_bg))
            .border_1()
            .border_color(rgba(t.colors.hairline_strong))
            // A long value (a title, a path) wraps instead of running off
            // the screen (T-126).
            .max_w(px(520.))
            .text_size(fs(scale::text("sm").0))
            .text_color(rgb(t.colors.ink))
            .child(self.text.clone())
            .when_some(self.key.clone(), |d, k| d.child(keycap(t, k)))
    }
}

/// Builder for `Stateful<Div>::tooltip`: a label and an optional shortcut.
pub fn tooltip(
    t: &Theme,
    text: &str,
    key: Option<&str>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let theme = t.clone();
    let text = SharedString::from(text.to_string());
    let key = key.map(|k| SharedString::from(k.to_string()));
    move |_, cx| {
        cx.new(|_| Tooltip {
            text: text.clone(),
            key: key.clone(),
            theme: theme.clone(),
        })
        .into()
    }
}

/// `0xRRGGBB` + alpha byte → `0xRRGGBBAA`.
pub fn with_alpha(color: u32, alpha: u8) -> u32 {
    (color << 8) | alpha as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mnemonic_splits_first_letter_upper_cased() {
        assert_eq!(
            split_mnemonic("Conversation"),
            ("C".to_string(), "onversation".to_string())
        );
        assert_eq!(
            split_mnemonic("queue"),
            ("Q".to_string(), "ueue".to_string())
        );
        assert_eq!(split_mnemonic(""), (String::new(), String::new()));
        assert_eq!(split_mnemonic("ł"), ("Ł".to_string(), String::new()));
    }

    #[test]
    fn alpha_is_appended() {
        assert_eq!(with_alpha(0x69ba86, 0x24), 0x69ba8624);
    }
}
