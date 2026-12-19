//! File card rendering (T-031, C.3a): one card per file with the step's
//! hunks stacked, gap rows between them, dual gutters, change bars,
//! tree-sitter syntax and changed-token highlights, the cursor line.

use crate::assets::Icon;
use crate::components;
use crate::rows::{self, CardModel, GAP_H, GapPlace, HEADER_H, LINE_H, Reveal, Row};
use crate::session::Session;
use diff::{FileStatus, LineKind};
use gpui::{FontWeight, HighlightStyle, StyledText, div, prelude::*, px, rgb, rgba};
use shell::Theme;
use shell::theme::scale;
use std::collections::HashMap;
use std::ops::Range;

thread_local! {
    /// The diff font and size from the settings, refreshed once per frame
    /// by [`load_fonts`] (rows ask for them many times per frame).
    static CODE_FONT: std::cell::RefCell<(gpui::SharedString, f32)> =
        std::cell::RefCell::new((crate::settings::CODE_FONT.into(), crate::settings::CODE_SIZE as f32));
}

/// Take the code font and size from the settings (start of each frame).
pub fn load_fonts() {
    let font = crate::settings::code_font();
    let size = f32::from(crate::settings::code_size());
    CODE_FONT.with(|f| {
        let mut f = f.borrow_mut();
        if f.0 != font.as_str() {
            f.0 = font.into();
        }
        f.1 = size;
    });
}

/// The monospace font of the diff and code blocks.
pub fn mono() -> gpui::SharedString {
    CODE_FONT.with(|f| f.borrow().0.clone())
}

/// The diff's text size.
pub fn code_px() -> gpui::Pixels {
    px(CODE_FONT.with(|f| f.borrow().1))
}

// The comment composer's buttons (handled by the view, T-080).
gpui::actions!(
    composer,
    [
        AddToReview,
        CommentNow,
        CancelComment,
        ApplySuggestion,
        DismissSuggestion,
        SuggestChange,
        SuggestWithAi
    ]
);
/// Width of one line-number gutter.
const GUTTER_W: f32 = 36.;
/// The slot left of the line numbers that holds the cursor arrow.
/// The slot before the line numbers: the cursor's arrow, or the mark of a
/// hidden note or comment (wider since 2026-12-07: the mark was too small
/// to notice).
const CURSOR_W: f32 = 22.;

/// Characters that fit a unified row in a diff column `width` px wide
/// (T-124). Monospace advance is ~0.6 em.
pub fn unified_cols(width: f32) -> usize {
    // Two gutters, the bar, the marker, the gaps and the padding.
    let text = width - 2. * GUTTER_W - CURSOR_W - 3. - 10. - 5. * 8. - 12.;
    let char_w = f32::from(code_px()) * 0.6;
    if width <= 0. || text <= char_w {
        return 0;
    }
    (text / char_w).floor() as usize
}

/// Characters that fit one side of a split row in a diff column `width`
/// px wide (T-117): the half, less gutter, bar, marker, gaps and padding.
/// Monospace advance is ~0.6 em.
pub fn split_cols(width: f32) -> usize {
    let text = (width - 3.) / 2. - GUTTER_W - CURSOR_W - 3. - 10. - 4. * 8. - 12.;
    let char_w = f32::from(code_px()) * 0.6;
    if width <= 0. || text <= char_w {
        return 0;
    }
    (text / char_w).floor() as usize
}
/// Opacity of revealed context lines (C.3a "rendered dimmer").
const DIM: f32 = 0.55;

/// Draws a note's text as markdown: the source, and whether to show all of it.
pub type NoteBody<'a> = &'a dyn Fn(&str, bool) -> gpui::AnyElement;

/// The keys shown on a note's buttons, as the keymap (and `?`) spell them.
#[derive(Debug, Clone, Default)]
pub struct NoteKeys {
    pub reply: String,
    pub hide: String,
    pub expand: String,
    pub resolve: String,
}

/// What a note card shows: text lines, whether it can grow, whether the
/// buttons have room for key hints.
#[derive(Debug, Clone, Copy)]
struct NoteShape {
    lines: u8,
    long: bool,
    narrow: bool,
}

/// What a click does to an agent note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteAct {
    /// Hide this note; a mark beside its line brings it back.
    Hide,
    Show,
    /// Show the whole text, or fold it back to two lines.
    Expand,
    /// Resolve a comment's thread on GitHub, or open it again (T-225).
    Resolve,
    Reply,
    Ask,
}

/// A note card's button handler: (note index, what to do).
pub type NoteHandler = std::rc::Rc<dyn Fn(usize, NoteAct, &mut gpui::App)>;

/// A GitHub user's picture at a size, as the view draws it.
pub type AvatarFn<'a> = dyn Fn(&str, f32) -> gpui::Div + 'a;

/// A comment card's button handler: (the card's key, what to do).
pub type CommentHandler = std::rc::Rc<dyn Fn(&str, NoteAct, &mut gpui::App)>;

/// What a click on a row of the diff asks for (T-156): the same as the key
/// shown on it. The numbers are step-local hunk indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    /// Fold or expand the change.
    Toggle(usize),
    Review(usize, bool),
    /// Show more lines of a gap: 20 above the hunk below it, or 20 below the
    /// hunk above it.
    GapAbove(usize),
    GapBelow(usize),
}

pub type RowHandler = std::rc::Rc<dyn Fn(RowAction, &mut gpui::App)>;

/// View state of one hunk of the step (indexed by its step index).
pub struct HunkState<'a> {
    /// Index into `Session::hunks`.
    pub k: usize,
    pub approved: bool,
    /// Agent category ("Plumbing"), folded by default.
    pub category: Option<&'a str>,
    /// Shown as its one-line header (approved or categorised, not unfolded).
    pub collapsed: bool,
    /// Selected change.
    pub focus_mix: f32,
    /// Changed since your last review (T-117).
    pub new_since: bool,
}

/// The `/` search as the lines draw it: the query and the match the cursor
/// is on (`Session::hunks` index, line, bytes).
#[derive(Clone)]
pub struct SearchMark<'a> {
    pub query: &'a str,
    pub current: Option<(usize, usize, std::ops::Range<usize>)>,
}

/// The open composer: its fields and what its buttons show.
pub struct ComposerUi<'a> {
    pub field: &'a gpui::Entity<gpui_component::input::TextareaState>,
    pub changed: bool,
    pub proposal: Option<&'a (String, String)>,
    /// Replacement editor, original code and visible line count.
    pub suggest: Option<(
        &'a gpui::Entity<gpui_component::input::TextareaState>,
        String,
        u8,
    )>,
    /// "Suggest with AI" is waiting for the agent.
    pub busy: bool,
    /// An agent is set up: "Suggest with AI" is offered.
    pub ai: bool,
}

#[derive(Clone)]
pub enum Hidden {
    Note(usize, String),
    Comment(String),
}

/// Everything the cards of one step share.
pub struct Ctx<'a> {
    pub compact: bool,
    pub s: &'a Session,
    pub hunks: &'a [HunkState<'a>],
    /// Step-local hunk and line of the cursor; `None` while the step leaves.
    pub cursor: Option<(usize, usize)>,
    /// The cursor stands on a revealed context line: hunk and which (T-168).
    pub cursor_reveal: Option<(usize, Reveal)>,
    /// Visual line mode: the anchor and the cursor (T-032).
    pub selection: Option<(crate::yank::Pos, crate::yank::Pos)>,
    /// The inline comment composer, when open (T-080).
    pub composer: Option<ComposerUi<'a>>,
    /// The `/` search's query and current match, to light up.
    pub search: Option<SearchMark<'a>>,
    /// The agent's name on note cards (`omp`).
    pub agent: &'a str,
    /// A note card's buttons and the hidden-note marks.
    pub on_note: Option<NoteHandler>,
    pub annotation: Option<&'a str>,
    pub hidden: HashMap<(usize, usize), Vec<Hidden>>,
    /// A click on a row's key (approve, comment, show more lines, …).
    pub on_row: Option<RowHandler>,
    /// The unified view's sideways scroll, px (T-124).
    pub hscroll: f32,
    /// Characters a unified row shows; a longer line fades at the right
    /// edge (UI review 2026-12-15, K). 0: unknown, no fade.
    pub code_cols: usize,
    /// A text field has the keys: the note keys (x, ⇧N) don't work then.
    pub typing: bool,
    /// A note's text drawn as markdown: its source and whether it is shown
    /// in full (else folded to two lines of styled text).
    pub note_body: Option<NoteBody<'a>>,
    pub note_keys: NoteKeys,
    /// A comment card's buttons and the hidden-comment marks.
    pub on_comment: Option<CommentHandler>,
    /// A GitHub user's picture (or their letter until it is downloaded).
    pub avatar: Option<&'a AvatarFn<'a>>,
}

/// The colour of a file status badge.
pub fn status_color(t: &Theme, s: FileStatus) -> u32 {
    match s {
        FileStatus::Modified => t.colors.note_fg,
        FileStatus::Added => t.colors.success,
        FileStatus::Deleted => t.colors.deletion,
        FileStatus::Renamed => t.colors.muted,
    }
}

fn badge(s: FileStatus) -> &'static str {
    match s {
        FileStatus::Modified => "M",
        FileStatus::Added => "A",
        FileStatus::Deleted => "D",
        FileStatus::Renamed => "R",
    }
}

/// Blend two RGBA colors (`0xRRGGBBAA`) by `t`.
pub(crate) fn mix_rgba(a: u32, b: u32, t: f32) -> u32 {
    let ch = |c: u32, s: u32| ((c >> s) & 0xff) as f32;
    let m = |s: u32| {
        (ch(a, s) + (ch(b, s) - ch(a, s)) * t)
            .round()
            .clamp(0., 255.) as u32
    };
    (m(24) << 24) | (m(16) << 16) | (m(8) << 8) | m(0)
}

/// What a collapsed hunk's category reads as. Plans made before the
/// rename say "Plumbing"; the user chose "Low risk" (2026-11-27).
pub fn category_label(cat: &str) -> String {
    if cat.eq_ignore_ascii_case("plumbing") {
        "Low risk".into()
    } else {
        cat.to_string()
    }
}

/// The `..  ..` gutters of gap and scope rows.
fn dots_gutter(t: &Theme) -> [gpui::Div; 2] {
    [0, 1].map(|_| {
        div()
            .w(px(GUTTER_W))
            .flex_none()
            .text_right()
            .font_family(mono())
            .text_size(code_px())
            .text_color(rgb(t.diff.faint))
            .child("..")
    })
}

/// Whether a gap's key is `[` (more lines above the hunk below it) rather
/// than `]`: always for the top gap, never for the bottom one, and between
/// two hunks when the one below has the cursor.
fn key_is_above(place: &GapPlace, below: Option<usize>, cursor_hunk: Option<usize>) -> bool {
    match place {
        GapPlace::Top => true,
        GapPlace::Bottom => false,
        GapPlace::Between => below.is_some() && below == cursor_hunk,
    }
}

/// `⌃ [ read file above`, `⇕ ] 172 lines collapsed`, `⌄ ] read file below` (v2-02).
fn gap_row(
    t: &Theme,
    row: &Row,
    cursor_hunk: Option<usize>,
    on_row: Option<&RowHandler>,
) -> gpui::AnyElement {
    let Row::Gap {
        place,
        hidden,
        collapsed,
        below,
        above,
    } = row
    else {
        return div().into_any_element();
    };
    // What a click does: the key shown on the row.
    let click = match (place, key_is_above(place, *below, cursor_hunk)) {
        (_, true) => below.map(RowAction::GapAbove),
        (_, false) => above.map(RowAction::GapBelow),
    };
    let (glyph, key) = match place {
        GapPlace::Top => ("⌃", "["),
        GapPlace::Bottom => ("⌄", "]"),
        // `[` grows the hunk below the gap when it has the cursor.
        GapPlace::Between if key_is_above(place, *below, cursor_hunk) => ("⇕", "["),
        GapPlace::Between => ("⇕", "]"),
    };
    let id = (
        "gap",
        above.unwrap_or(9999) * 10_000 + below.unwrap_or(9999),
    );
    let text = match place {
        GapPlace::Top if !collapsed => "read file above".to_string(),
        GapPlace::Bottom if !collapsed => "read file below".to_string(),
        _ if *hidden == 1 => "1 line collapsed".to_string(),
        _ => format!("{hidden} lines collapsed"),
    };
    let on = on_row.cloned();
    div()
        .id(id)
        .h(px(GAP_H))
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .pr_3()
        .bg(rgb(t.diff.hunk_bg))
        .when(click.is_some() && on.is_some(), |d| {
            d.cursor_pointer()
                .hover(|d| d.bg(rgba(t.colors.glass_hover)))
        })
        .children(dots_gutter(t))
        .child(div().w(px(13.)).flex_none())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(scale::text("md").0))
                .text_color(rgb(t.diff.faint))
                .child(glyph)
                .child(components::keycap(t, key))
                .child(text),
        )
        .on_click(move |_, _, app| {
            if let (Some(on), Some(a)) = (&on, click) {
                on(a, app);
            }
        })
        .into_any_element()
}

/// The enclosing function's signature with "read 20" / "all N lines" (C.3a).
fn scope_row(t: &Theme, row: &diff::ScopeRow) -> gpui::Div {
    div()
        .h(px(GAP_H))
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .pr_3()
        .bg(rgb(t.diff.hunk_bg))
        .font_family(mono())
        .text_size(code_px())
        .children(dots_gutter(t))
        .child(div().w(px(13.)).flex_none())
        .child(div().text_color(rgb(t.diff.faint)).child("⌃"))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_color(rgb(t.diff.text))
                .child(row.signature.clone()),
        )
        .child(components::hint(t, "[", &format!("read {}", row.read20())))
        .child(components::hint(
            t,
            "{",
            &format!("all {} lines", row.all()),
        ))
}

/// One code line: gutters, change bar, marker, highlighted text.
/// Which line numbers a line shows: both (unified) or one side (split).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Gutter {
    Both,
    Old,
    New,
    /// Unified view of an added (new numbers) or deleted (old numbers)
    /// file: one number column, the other would stay empty.
    OnlyNew,
    OnlyOld,
}

fn line_row(t: &Theme, cx: &Ctx, row: &Row) -> gpui::Div {
    let Row::Line {
        hunk,
        line,
        body,
        reveal,
        wrap,
    } = row
    else {
        return div();
    };
    let gutter = match cx.s.hunks[cx.hunks[*hunk].k].status {
        FileStatus::Added => Gutter::OnlyNew,
        FileStatus::Deleted => Gutter::OnlyOld,
        _ => Gutter::Both,
    };
    line_cell(t, cx, *hunk, line, *body, *reveal, gutter, *wrap)
}

/// Split view (T-106): the old side and the new side next to each other;
/// a missing side is a blank, faintly hatched cell.
fn split_row(t: &Theme, cx: &Ctx, row: &Row) -> gpui::Div {
    let Row::Split {
        hunk,
        left,
        right,
        reveal,
        wrap,
    } = row
    else {
        return div();
    };
    let h = LINE_H * f32::from((*wrap).max(1));
    // Each side is exactly half (T-117: `flex_1` let a long line widen its
    // side, so the divider wandered from row to row).
    let half = |side: &Option<(diff::Line, Option<usize>)>, gutter: Gutter| {
        div()
            .w(gpui::relative(0.5))
            .flex_none()
            .h(px(h))
            .overflow_hidden()
            .map(|d| match side {
                Some((line, body)) => {
                    d.child(line_cell(t, cx, *hunk, line, *body, *reveal, gutter, *wrap))
                }
                None => d.bg(rgba(t.colors.glass_subtle)),
            })
    };
    div()
        .relative()
        .h(px(h))
        .flex_none()
        .flex()
        .child(half(left, Gutter::Old))
        .child(half(right, Gutter::New))
        .child(
            div()
                .absolute()
                .top_0()
                .left(gpui::relative(0.5))
                .w(px(1.))
                .h_full()
                .bg(rgba(t.colors.hairline_strong)),
        )
}

/// One code line: gutters, change bar, marker and the highlighted text.
#[allow(clippy::too_many_arguments)]
fn line_cell(
    t: &Theme,
    cx: &Ctx,
    hunk: usize,
    line: &diff::Line,
    body: Option<usize>,
    reveal: Option<Reveal>,
    gutter: Gutter,
    wrap: u8,
) -> gpui::Div {
    let (hunk, body, reveal) = (&hunk, &body, &reveal);
    let rows_h = LINE_H * f32::from(wrap.max(1));
    let st = &cx.hunks[*hunk];
    let h = &cx.s.hunks[st.k];
    let (line_bg, word_bg, bar, marker) = match line.kind {
        LineKind::Del => (
            Some(t.diff.del_bg),
            t.diff.del_word_bg,
            Some(t.diff.del_rail),
            "−",
        ),
        LineKind::Add => (
            Some(t.diff.add_bg),
            t.diff.add_word_bg,
            Some(t.diff.add_rail),
            "+",
        ),
        LineKind::Context => (None, 0, None, " "),
    };
    let at_cursor = (body.is_some() && cx.cursor == Some((*hunk, body.unwrap_or(usize::MAX))))
        || (body.is_none() && reveal.is_some() && cx.cursor_reveal == reveal.map(|r| (*hunk, r)));
    let selected = body.is_some_and(|k| {
        cx.selection
            .is_some_and(|(a, b)| crate::yank::contains(a, b, (*hunk, k)))
    });
    let text = line.text.clone();
    let words = body
        .map(|k| cx.s.word_spans(st.k)[k].clone())
        .unwrap_or_default();
    let syntax = cx.s.line_syntax(&h.path, line);
    // In split view a context line shows twice: the arrow sits on the right.
    let arrow = at_cursor && !(gutter == Gutter::Old && line.kind == LineKind::Context);
    // `/` search: every match on the line, the one the cursor is on solid.
    let found = cx
        .search
        .as_ref()
        .map(|q| crate::rows::Found {
            all: crate::view::find_all(&text, q.query),
            current: q
                .current
                .as_ref()
                .filter(|(k, line, _)| *k == st.k && *body == Some(*line))
                .map(|(_, _, r)| r.clone()),
        })
        .unwrap_or_default();
    let highlights: Vec<_> = crate::rows::runs(&text, &syntax, &words, None, &found)
        .into_iter()
        .map(|r| {
            // Amber as in most editors: every match tinted, the current
            // one solid.
            let style = if r.current {
                HighlightStyle {
                    color: Some(rgb(t.colors.surface).into()),
                    background_color: Some(rgb(t.colors.note_fg).into()),
                    ..Default::default()
                }
            } else if r.found {
                HighlightStyle {
                    color: r.role.map(|role| rgb(t.syntax(role)).into()),
                    background_color: Some(
                        rgba(components::with_alpha(t.colors.note_fg, 0x40)).into(),
                    ),
                    ..Default::default()
                }
            } else if r.cursor {
                HighlightStyle {
                    color: Some(rgb(t.colors.surface).into()),
                    background_color: Some(rgb(t.colors.ink).into()),
                    ..Default::default()
                }
            } else {
                HighlightStyle {
                    color: r.role.map(|role| rgb(t.syntax(role)).into()),
                    background_color: r.changed.then(|| rgb(word_bg).into()),
                    ..Default::default()
                }
            };
            (r.range, style)
        })
        .collect();
    let num = |n: Option<u32>| {
        div()
            .w(px(GUTTER_W))
            .flex_none()
            .text_right()
            .text_color(rgb(if at_cursor {
                t.colors.ink
            } else {
                t.diff.faint
            }))
            .child(n.map(|n| n.to_string()).unwrap_or_default())
    };
    let opacity = match reveal {
        Some(_) => DIM,
        None => 1.,
    };
    let marks = body
        .filter(|_| !(gutter == Gutter::Old && line.kind == LineKind::Context))
        .and_then(|b| cx.hidden.get(&(st.k, b)));
    div()
        .h(px(rows_h))
        .flex_none()
        .flex()
        .when(wrap <= 1, |d| d.items_center())
        .when(wrap > 1, |d| d.items_start())
        .font_family(mono())
        .text_size(code_px())
        .line_height(px(LINE_H))
        .gap_2()
        .pr_3()
        .when_some(line_bg, |d, c| d.bg(rgb(c)))
        .when(selected, |d| {
            d.bg(rgba(components::with_alpha(t.colors.accent, 0x59)))
        })
        // The theme's own "selected row" colour: visible on every theme
        // (a tint of the focus outline vanished on Cursor Dark).
        .when(at_cursor && !selected, |d| d.bg(rgba(t.colors.glass_hover)))
        // The cursor is a small arrow before the line number; the text
        // itself stays untouched.
        .child({
            let slot = div()
                .w(px(CURSOR_W))
                .h(px(LINE_H))
                .flex_none()
                .flex()
                .items_center()
                .justify_center();
            if let Some(items) = marks {
                let on_note = cx.on_note.clone();
                let on_comment = cx.on_comment.clone();
                let all = items.clone();
                slot.id(gpui::ElementId::Name(
                    format!("restore-{}-{body:?}", st.k).into(),
                ))
                .cursor_pointer()
                .tooltip(components::tooltip(
                    t,
                    "Show all hidden items on this line",
                    Some(&cx.note_keys.hide),
                ))
                .gap(px(2.))
                .flex_wrap()
                .overflow_hidden()
                .children(items.iter().map(|item| {
                    let color = match item {
                        Hidden::Comment(_) => t.colors.muted,
                        Hidden::Note(_, tag) if tag == "Risk" => t.colors.deletion,
                        Hidden::Note(_, tag) if tag == "Question" => t.colors.note_fg,
                        _ => t.colors.success,
                    };
                    div().size(px(6.)).flex_none().rounded_full().bg(rgb(color))
                }))
                .on_click(move |_, _, app| {
                    app.stop_propagation();
                    for item in &all {
                        match item {
                            Hidden::Comment(key) => {
                                if let Some(on) = &on_comment {
                                    on(key, NoteAct::Show, app)
                                }
                            }
                            Hidden::Note(idx, _) => {
                                if let Some(on) = &on_note {
                                    on(*idx, NoteAct::Show, app)
                                }
                            }
                        }
                    }
                })
                .into_any_element()
            } else {
                slot.when(arrow, |d| {
                    d.child(components::icon(Icon::ChevronRight, 12., t.colors.brand))
                })
                .into_any_element()
            }
        })
        .child(
            div()
                .flex()
                .gap_2()
                .h(px(LINE_H))
                .items_center()
                .opacity(opacity)
                .when(
                    matches!(gutter, Gutter::Both | Gutter::Old | Gutter::OnlyOld),
                    |d| d.child(num(line.old_no)),
                )
                .when(
                    matches!(gutter, Gutter::Both | Gutter::New | Gutter::OnlyNew),
                    |d| d.child(num(line.new_no)),
                ),
        )
        .child(
            div()
                .w(px(3.))
                .flex_none()
                .h(px(rows_h))
                .when_some(bar, |d, c| d.bg(rgb(c))),
        )
        .child(div().w(px(10.)).flex_none().child(marker))
        .child({
            let unified = matches!(gutter, Gutter::Both | Gutter::OnlyNew | Gutter::OnlyOld);
            let shift = if unified { cx.hscroll } else { 0. };
            // Cut off at the right: the edge fades into the row, so it
            // reads as "goes on" (UI review 2026-12-15, K). The single
            // gutter of an added file leaves one column more room.
            let room = cx.code_cols
                + if matches!(gutter, Gutter::OnlyNew | Gutter::OnlyOld) {
                    (GUTTER_W / (f32::from(code_px()) * 0.6)) as usize
                } else {
                    0
                }
                + (shift / (f32::from(code_px()) * 0.6)) as usize;
            let cut = unified && wrap <= 1 && cx.code_cols > 0 && text.chars().count() > room;
            // RGBA: the row's tint, or the card under a context line.
            let under = line_bg.map_or(t.colors.card, |c| components::with_alpha(c, 0xff));
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .h(px(rows_h))
                .overflow_hidden()
                .when(wrap <= 1, |d| d.whitespace_nowrap())
                .text_color(rgb(t.diff.text))
                .opacity(opacity)
                .child(
                    div()
                        .relative()
                        .when(shift > 0.5, |d| d.left(px(-shift)))
                        .child(StyledText::new(text).with_highlights(highlights)),
                )
                .when(cut && !at_cursor && !selected, |d| {
                    d.child(div().absolute().top_0().right_0().w(px(32.)).h_full().bg(
                        gpui::linear_gradient(
                            90.,
                            gpui::linear_color_stop(rgba(under & 0xffff_ff00), 0.),
                            gpui::linear_color_stop(rgba(under), 1.),
                        ),
                    ))
                })
        })
        .when_some(
            marks.filter(|_| at_cursor && cx.annotation.is_none() && !cx.typing),
            |d, m| {
                d.child(
                    div()
                        .flex_none()
                        .text_size(components::fs(12.))
                        .text_color(rgb(t.colors.muted))
                        .child(format!("{} show {} hidden", cx.note_keys.hide, m.len())),
                )
            },
        )
}

/// The inline comment composer under the cursor line (C.5, v1-05): the
/// comment, an optional suggested change in its own code box, and buttons
/// filled like a note's (user, 2026-12-13: the grey ones were lost).
fn composer_row(t: &Theme, cx: &Ctx, full: f32) -> gpui::Div {
    let Some(ui) = cx.composer.as_ref() else {
        return div();
    };
    // A quiet tool in the field's corner; its key is in the tooltip.
    let tool =
        |id: &'static str, icon: Option<Icon>, label: String, tip: &str, key: &str, color: u32| {
            div()
                .id(id)
                .cursor_pointer()
                .h(px(24.))
                .px(px(7.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(crate::settings::rr(6.)))
                .text_size(components::fs(12.))
                .text_color(rgb(color))
                .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                .tooltip(components::tooltip(t, tip, Some(key)))
                .when(id == "comment-ai", |d| {
                    d.child(components::agent_icon(t, cx.agent, 15.))
                })
                .children(icon.map(|i| components::icon(i, 13., color)))
                .child(label)
        };
    let suggestion = ui.suggest.as_ref().map(|(code, original, rows)| {
        let n = original.lines().count();
        let preview = if n > 3 {
            format!(
                "{}\n… {} more lines",
                original.lines().take(2).collect::<Vec<_>>().join("\n"),
                n - 2
            )
        } else {
            original.clone()
        };
        div()
            .flex_none()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(10.))
                    .h(px(36.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(components::fs(14.))
                            .child("Suggested change"),
                    )
                    .when(ui.busy, |d| {
                        d.child(
                            tool(
                                "stop-suggest",
                                Some(Icon::X),
                                format!("{} Generating…", components::spinner()),
                                "Cancel suggestion",
                                "esc",
                                t.colors.ink,
                            )
                            .on_click(|_, w, cx| {
                                crate::chrome::send(w, Box::new(CancelComment), cx)
                            }),
                        )
                    })
                    .when(ui.ai && !ui.busy, |d| {
                        d.child(
                            tool(
                                "comment-ai",
                                None,
                                format!("Suggest with {}", cx.agent),
                                "Preview replacement code",
                                "^⇧G",
                                t.colors.ink,
                            )
                            .bg(rgb(t.colors.sunken2))
                            .on_click(|_, w, cx| {
                                crate::chrome::send(w, Box::new(SuggestWithAi), cx)
                            }),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .overflow_hidden()
                    .font_family(mono())
                    .text_size(code_px())
                    .line_height(px(20.))
                    .child(
                        div()
                            .id("original-code")
                            .tooltip(components::tooltip(t, original, None))
                            .flex()
                            .items_start()
                            .h(px(crate::rows::original_h(n)))
                            .py(px(6.))
                            .bg(rgb(t.diff.del_bg))
                            .overflow_hidden()
                            .child(
                                div()
                                    .w(px(25.))
                                    .flex_none()
                                    .pl(px(8.))
                                    .text_color(rgb(t.diff.del_rail))
                                    .child("−"),
                            )
                            .child(
                                div().flex_1().min_w_0().overflow_hidden().children(
                                    preview
                                        .split('\n')
                                        .map(|l| div().h(px(20.)).truncate().child(l.to_string())),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .bg(rgb(t.diff.add_bg))
                            .h(px(crate::rows::suggest_code_h(*rows)))
                            .child(
                                div()
                                    .pl(px(8.))
                                    .pt(px(8.))
                                    .text_color(rgb(t.diff.add_rail))
                                    .child("+"),
                            )
                            .child(
                                div().flex_1().min_w_0().h_full().child(
                                    gpui_component::input::Textarea::new(code)
                                        .appearance(false)
                                        .h_full()
                                        .text_size(code_px()),
                                ),
                            ),
                    ),
            )
    });
    let enabled = ui.changed && !ui.busy;
    div()
        .h(px(full))
        .overflow_hidden()
        .flex_none()
        .when(ui.suggest.is_none(), |d| d.px(px(12.)).py(px(8.)))
        .child(
            div()
                .h_full()
                .when(ui.suggest.is_none(), |d| {
                    d.rounded(px(10.)).p(px(6.)).gap(px(8.))
                })
                .bg(rgba(t.colors.glass_subtle))
                .flex()
                .flex_col()
                .children(suggestion)
                .when_some(ui.proposal, |d, (code, why)| {
                    d.child(
                        div()
                            .h(px(crate::rows::proposal_h(code)))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("proposal-scroll")
                                    .overflow_y_scroll()
                                    .flex_1()
                                    .min_h_0()
                                    .child(
                                        div()
                                            .px(px(10.))
                                            .py(px(5.))
                                            .text_size(components::fs(13.))
                                            .child(format!("{} proposal  {}", cx.agent, why)),
                                    )
                                    .child(
                                        div()
                                            .bg(rgb(t.diff.add_bg))
                                            .px(px(10.))
                                            .py(px(5.))
                                            .font_family(mono())
                                            .text_size(code_px())
                                            .line_height(px(20.))
                                            .child(code.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .h(px(34.))
                                    .flex_none()
                                    .items_center()
                                    .justify_end()
                                    .px(px(10.))
                                    .gap(px(6.))
                                    .child(
                                        tool(
                                            "dismiss-suggestion",
                                            None,
                                            "Dismiss".into(),
                                            "Keep my draft",
                                            "",
                                            t.colors.muted,
                                        )
                                        .on_click(
                                            |_, w, cx| {
                                                crate::chrome::send(
                                                    w,
                                                    Box::new(DismissSuggestion),
                                                    cx,
                                                )
                                            },
                                        ),
                                    )
                                    .child(
                                        tool(
                                            "apply-suggestion",
                                            None,
                                            "Use change".into(),
                                            "Replace draft code",
                                            "",
                                            t.colors.brand_fg,
                                        )
                                        .bg(rgb(t.colors.accent))
                                        .hover(|d| d.bg(rgb(t.colors.accent_hover)))
                                        .on_click(
                                            |_, w, cx| {
                                                crate::chrome::send(
                                                    w,
                                                    Box::new(ApplySuggestion),
                                                    cx,
                                                )
                                            },
                                        ),
                                    ),
                            ),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .when(ui.suggest.is_none(), |d| {
                            d.rounded(px(8.))
                                .border_1()
                                .border_color(rgba(t.colors.hairline_strong))
                        })
                        .bg(rgb(t.colors.sunken))
                        .child(
                            div().flex_1().min_h_0().child(
                                gpui_component::input::Textarea::new(ui.field)
                                    .appearance(false)
                                    .h_full(),
                            ),
                        ),
                )
                .child(
                    div()
                        .h(px(28.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .when(ui.suggest.is_none(), |d| {
                            d.child(
                                tool(
                                    "comment-suggest",
                                    None,
                                    "Suggest change".into(),
                                    "Suggest a change",
                                    "^G",
                                    t.colors.muted,
                                )
                                .on_click(|_, w, cx| {
                                    crate::chrome::send(w, Box::new(SuggestChange), cx)
                                }),
                            )
                        })
                        .when(ui.suggest.is_some(), |d| d.px(px(8.)).h(px(36.)))
                        .child(div().flex_1())
                        .child(
                            tool(
                                "cancel-composer",
                                None,
                                "Cancel".into(),
                                "Cancel",
                                "esc",
                                t.colors.muted,
                            )
                            .on_click(|_, w, cx| {
                                crate::chrome::send(w, Box::new(CancelComment), cx)
                            }),
                        )
                        .child(
                            div()
                                .id("add-draft")
                                .h(px(24.))
                                .px(px(9.))
                                .flex()
                                .items_center()
                                .rounded(px(crate::settings::rr(6.)))
                                .text_size(components::fs(12.))
                                .child(if ui.suggest.is_some() {
                                    "Add suggestion"
                                } else {
                                    "Add comment"
                                })
                                .when(!enabled, |d| {
                                    d.bg(rgb(t.colors.sunken2)).text_color(rgb(t.colors.muted))
                                })
                                .when(enabled, |d| {
                                    d.cursor_pointer()
                                        .tooltip(components::tooltip(
                                            t,
                                            "Add to review",
                                            Some("⌘↵"),
                                        ))
                                        .bg(rgb(t.colors.accent))
                                        .text_color(rgb(t.colors.brand_fg))
                                        .hover(|d| d.bg(rgb(t.colors.accent_hover)))
                                        .on_click(|_, w, cx| {
                                            crate::chrome::send(w, Box::new(AddToReview), cx)
                                        })
                                }),
                        ),
                ),
        )
}

/// A note or comment under its line (UI review 2026-12-15, A): an
/// annotation, not a card, as wide as the diff (UI review 2026-12-16: an
/// inset left a dark strip on each side). No bar on its side (the user:
/// never); one header
/// row (who, tag, when; its buttons on the right while the cursor is on its
/// line or the pointer over it), then the text at 13 px, a step above the
/// code. `lines` lines of text (`rows::card_height`); 0 shows the header
/// only. `full` draws the text as markdown, else folded to `lines` lines.
#[allow(clippy::too_many_arguments)]
fn card(
    t: &Theme,
    cx: &Ctx,
    group: gpui::SharedString,
    focused: bool,
    header: gpui::Div,
    private: bool,
    text: &str,
    lines: u8,
    full: bool,
    buttons: gpui::Div,
) -> gpui::Div {
    let height = if lines == 0 {
        crate::rows::comment_height(0)
    } else {
        crate::rows::card_height(lines)
    };
    div().h(px(height)).flex_none().child(
        div()
            .id(gpui::ElementId::Name(group.clone()))
            .group(group.clone())
            .size_full()
            .border_t_1()
            .border_b_1()
            .border_color(rgba(t.colors.hairline_strong))
            .bg(rgba(if private {
                components::with_alpha(t.colors.brand, if focused { 0x28 } else { 0x14 })
            } else if focused {
                t.colors.glass_hover
            } else {
                t.colors.glass_subtle
            }))
            .px(px(16.))
            .pt(px(6.))
            .pb(px(6.))
            .flex()
            .flex_col()
            .gap(px(3.))
            .text_size(components::fs(13.))
            .child(
                header
                    .h(px(20.))
                    .flex_none()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().flex_1())
                    .child(
                        buttons
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .when(!focused, |d| {
                                d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))
                            }),
                    ),
            )
            .when(lines > 0, |d| {
                d.child(
                    // Fixed heights, so the text never yields (FIX-008).
                    div()
                        .h(px(crate::rows::NOTE_LINE_H * f32::from(lines)))
                        .flex_none()
                        .overflow_hidden()
                        .line_height(px(crate::rows::NOTE_LINE_H))
                        .when(!full, |d| d.line_clamp(lines.into()).text_ellipsis())
                        .child(match cx.note_body {
                            Some(body) => body(text, full),
                            None => text.to_string().into_any_element(),
                        }),
                )
            }),
    )
}

/// A small button in a note's header: a word and, when there is room, its
/// key in muted type.
fn card_button(
    t: &Theme,
    id: gpui::ElementId,
    label: &str,
    key: Option<&str>,
    on: impl Fn(&mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(20.))
        .px(px(6.))
        .flex()
        .items_center()
        .gap(px(5.))
        .rounded(px(crate::settings::rr(4.)))
        .text_size(components::fs(12.))
        .text_color(rgb(t.colors.ink))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(t.colors.glass_hover)))
        .child(label.to_string())
        .when_some(key, |d, k| {
            d.child(
                div()
                    .text_color(rgb(t.colors.faint))
                    .font_family(mono())
                    .child(k.to_string()),
            )
        })
        .on_click(move |_, _, app| on(app))
}

/// A small muted word or two in a card header ("1w ago", "by 0xmmhh").
fn card_aside(t: &Theme, text: String) -> gpui::Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .text_size(components::fs(12.))
        .text_color(rgb(t.colors.muted))
        .child(text)
}

/// A coloured tag in a card header ("Risk", "bot", "Pending").
fn card_tag(text: String, color: u32) -> gpui::Div {
    div()
        .flex_none()
        .px(px(6.))
        .rounded(px(crate::settings::rr(4.)))
        .bg(rgba(components::with_alpha(color, 0x2e)))
        .text_color(rgb(color))
        .text_size(components::fs(11.))
        .line_height(px(16.))
        .child(text)
}

/// The agent's note under its line (C.4, v1-06): logo, name, tag, the text
/// as markdown, and "Hide" / "Show more" on the right while focused.
fn note_row(
    t: &Theme,
    cx: &Ctx,
    at: (usize, usize),
    idx: usize,
    tag: &str,
    text: &str,
    shape: NoteShape,
) -> gpui::Div {
    let NoteShape {
        lines,
        long,
        narrow,
    } = shape;
    let tag_color = match tag {
        "Risk" => t.colors.deletion,
        "Question" => t.colors.note_fg,
        _ => t.colors.success,
    };
    let focused = cx.cursor == Some(at) && cx.annotation == Some(format!("note{idx}").as_str());
    // No room: the buttons lose their key hints rather than leave the card.
    let hints = focused && !cx.typing && !narrow;
    let action = |id: &'static str, label: &str, key: &str, act| {
        let on = cx.on_note.clone();
        card_button(
            t,
            gpui::ElementId::Name(format!("{id}-{idx}").into()),
            label,
            (hints && !key.is_empty()).then_some(key),
            move |app| {
                if let Some(on) = &on {
                    on(idx, act, app);
                }
            },
        )
    };
    let expanded = long && lines > crate::rows::NOTE_FOLDED;
    // The visibility label distinguishes private notes from a published discussion.
    let header = div()
        .child(components::agent_icon(t, cx.agent, 14.))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(components::fs(12.))
                .child(cx.agent.to_string()),
        )
        .child(card_tag(tag.to_string(), tag_color))
        .when(!narrow, |d| d.child(card_aside(t, "Private note".into())));
    let buttons = div()
        .when(!cx.typing, |d| {
            d.child(action("note-ask", "Ask", "", NoteAct::Ask))
        })
        .child(action(
            "note-hide",
            "Hide",
            &cx.note_keys.hide,
            NoteAct::Hide,
        ))
        .when(long, |d| {
            d.child(action(
                "note-expand",
                if expanded { "Show less" } else { "Show more" },
                &cx.note_keys.expand,
                NoteAct::Expand,
            ))
        });
    card(
        t,
        cx,
        format!("note-card-{idx}").into(),
        focused,
        header,
        true,
        text,
        lines.max(1),
        !long || expanded,
        buttons,
    )
}

/// A comment under its line, drawn like the agent's notes (user,
/// 2026-12-07): the author's picture and name (a bot marked as one), when,
/// the text as markdown, and "Hide", "Resolve" and "Show more" on the right
/// while focused. A resolved thread shows its header only.
fn comment_row(
    t: &Theme,
    cx: &Ctx,
    at: (usize, usize),
    card_model: &crate::rows::CommentCard,
    shape: NoteShape,
    expanded: bool,
) -> gpui::Div {
    let NoteShape {
        lines,
        long,
        narrow,
    } = shape;
    let focused = cx.cursor == Some(at) && cx.annotation == Some(card_model.key.as_str());
    let hints = focused && !cx.typing && !narrow;
    let key = card_model.key.clone();
    let action = |id: &'static str, label: &str, hint: &str, act| {
        let on = cx.on_comment.clone();
        let key = key.clone();
        card_button(
            t,
            gpui::ElementId::Name(format!("{id}-{key}").into()),
            label,
            hints.then_some(hint),
            move |app| {
                if let Some(on) = &on {
                    on(&key, act, app);
                }
            },
        )
    };
    let resolved = card_model.thread.as_ref().is_some_and(|m| m.resolved);
    let header = div()
        .children(cx.avatar.map(|avatar| avatar(&card_model.author, 16.)))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(components::fs(12.))
                .child(card_model.author.clone()),
        )
        .when(card_model.bot, |d| {
            d.child(card_tag("bot".into(), t.colors.note_fg))
        })
        .when(card_model.pending, |d| {
            d.child(card_tag("Pending".into(), t.colors.ink))
                .when(!narrow, |d| {
                    d.child(card_aside(t, "sent with your verdict".into()))
                })
        })
        .when(
            !narrow && !card_model.pending && !card_model.when.is_empty(),
            |d| d.child(card_aside(t, card_model.when.clone())),
        )
        // Who resolved it is not worth the room (user, 2026-12-15).
        .when(
            card_model.thread.as_ref().is_some_and(|m| m.resolved),
            |d| d.child(card_tag("Resolved".into(), t.colors.success)),
        );
    let buttons = div()
        .when(
            !card_model.pending
                && card_model
                    .key
                    .strip_prefix("gh")
                    .is_some_and(|id| id.parse::<u64>().is_ok()),
            |d| {
                d.child(action(
                    "comment-reply",
                    "Reply",
                    &cx.note_keys.reply,
                    NoteAct::Reply,
                ))
            },
        )
        .when_some(
            card_model.thread.as_ref().filter(|m| m.can_toggle),
            |d, m| {
                d.child(action(
                    "comment-resolve",
                    if m.resolved { "Reopen" } else { "Resolve" },
                    &cx.note_keys.resolve,
                    NoteAct::Resolve,
                ))
            },
        )
        .child(action(
            "comment-hide",
            "Hide",
            &cx.note_keys.hide,
            NoteAct::Hide,
        ))
        .when(long, |d| {
            d.child(action(
                "comment-expand",
                if resolved && !expanded {
                    "Show"
                } else if expanded {
                    "Show less"
                } else {
                    "Show more"
                },
                &cx.note_keys.expand,
                NoteAct::Expand,
            ))
        });
    div()
        .flex_none()
        .child(card(
            t,
            cx,
            format!("comment-card-{}", card_model.key).into(),
            focused,
            header,
            false,
            &card_model.text,
            lines,
            expanded || !long || resolved,
            buttons,
        ))
        .children(card_model.replies.iter().map(|r| {
            div()
                .pl(px(40.))
                .pr(px(16.))
                .h(px(r.height()))
                .overflow_hidden()
                .bg(rgba(if focused {
                    t.colors.glass_hover
                } else {
                    t.colors.glass_subtle
                }))
                .text_size(components::fs(13.))
                .line_height(px(crate::rows::NOTE_LINE_H))
                .child(
                    div()
                        .h(px(20.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .children(cx.avatar.map(|avatar| avatar(&r.author, 13.)))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .min_w_0()
                                .truncate()
                                .child(r.author.clone()),
                        )
                        .child(card_aside(t, r.when.clone())),
                )
                .child(match cx.note_body {
                    Some(body) => body(&r.text, expanded),
                    None => r.text.clone().into_any_element(),
                })
        }))
}

/// Above the latest of several comments on one line: how many came before
/// it, which a click or the "Show more" key shows in order, oldest first;
/// open, the same row folds them again.
fn earlier_row(
    t: &Theme,
    cx: &Ctx,
    at: (usize, usize),
    key: &str,
    count: usize,
    open: bool,
    narrow: bool,
) -> gpui::Div {
    let focused = cx.cursor == Some(at) && cx.annotation == Some(key);
    let group: gpui::SharedString = format!("earlier-{key}").into();
    let label = match (open, count) {
        (true, _) => "Show only the latest".to_string(),
        (false, 1) => "1 earlier comment".to_string(),
        (false, n) => format!("{n} earlier comments"),
    };
    let chevron = components::icon(Icon::ChevronRight, 13., t.colors.brand).with_transformation(
        gpui::Transformation::rotate(gpui::percentage(if open { 0.25 } else { 0. })),
    );
    let hide = cx.on_comment.clone();
    let hide_key = key.to_string();
    let on = cx.on_comment.clone();
    let key = key.to_string();
    div().h(px(crate::rows::EARLIER_H)).flex_none().child(
        div()
            .id(gpui::ElementId::Name(group.clone()))
            .group(group.clone())
            .size_full()
            .border_t_1()
            .border_color(rgba(t.colors.hairline))
            .bg(rgba(if focused {
                t.colors.glass_hover
            } else {
                t.colors.glass_subtle
            }))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .text_size(components::fs(12.))
            .text_color(rgb(t.colors.ink))
            .hover(|d| d.text_color(rgb(t.colors.ink)))
            .child(chevron)
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            )
            .when(focused && !cx.typing && !narrow, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_color(rgb(t.colors.faint))
                        .font_family(mono())
                        .child(cx.note_keys.expand.clone()),
                )
            })
            .child(div().flex_1())
            .when(!cx.typing, |d| {
                d.child(
                    div()
                        .id(gpui::ElementId::Name(format!("hide-{key}").into()))
                        .px(px(6.))
                        .text_color(rgb(t.colors.muted))
                        .hover(|d| d.text_color(rgb(t.colors.ink)))
                        .child("Hide all")
                        .on_click(move |_, _, app| {
                            app.stop_propagation();
                            if let Some(on) = &hide {
                                on(&hide_key, NoteAct::Hide, app);
                            }
                        }),
                )
            })
            .on_click(move |_, _, app| {
                if let Some(on) = &on {
                    on(&key, NoteAct::Expand, app);
                }
            }),
    )
}

/// The card header: badge, path, scope or hunk count, and the hunk's state
/// (v1-03, v1-07): a folded category row, the approved "Looks good" row,
/// or the comment/approve actions.
/// A file card's header row: status, path, scope and the card's actions.
pub fn header(t: &Theme, card: &CardModel, cx: &Ctx) -> gpui::Div {
    let (dir, file) = card
        .path
        .rsplit_once('/')
        .map(|(d, f)| (format!("{d}/"), f.to_string()))
        .unwrap_or((String::new(), card.path.clone()));
    let only = (card.hunks.len() == 1).then(|| &cx.hunks[card.hunks[0]]);
    // The card's focus, eased (M4): its key chips fade with it.
    let focused = card
        .hunks
        .iter()
        .map(|&i| cx.hunks[i].focus_mix)
        .fold(0., f32::max);
    // The change the card's buttons act on: its only one, else the one
    // under the cursor.
    let target = cx
        .cursor
        .map(|(h, _)| h)
        .filter(|h| card.hunks.contains(h))
        .or_else(|| card.hunks.first().copied())
        .unwrap_or(0);
    let approved = only.is_some_and(|s| s.approved);
    let collapsed = only.is_some_and(|s| s.collapsed);
    let category = only
        .filter(|s| s.collapsed && !s.approved)
        .and_then(|s| s.category);
    // T-124: a folded row (approved, low risk) has no code to carry the
    // cursor, so the row itself takes a mint outline and tint while focused.
    let row_focus = if collapsed { focused } else { 0. };
    div()
        .relative()
        .h(px(HEADER_H))
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        // A folded row opens when you click it (its key is space); the
        // buttons after it sit on top of this.
        .when_some(cx.on_row.clone().filter(|_| collapsed), |d, on| {
            d.child(
                div()
                    .id(("hdr-toggle", target))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .cursor_pointer()
                    .on_click(move |_, _, app| on(RowAction::Toggle(target), app)),
            )
        })
        .when(row_focus > 0.01, |d| {
            // One curve with the frame around the row (minus its border), so
            // the outline and the tint do not show two different corners.
            d.rounded(px(crate::settings::rr(scale::RADIUS_2XL) - 1.))
                .bg(rgba(mix_rgba(
                    0,
                    components::with_alpha(t.colors.accent_border, 0x26),
                    row_focus,
                )))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(px(crate::settings::rr(scale::RADIUS_2XL) - 1.))
                        .border_1()
                        .border_color(rgba(mix_rgba(
                            0,
                            components::with_alpha(t.colors.accent_border, 0xff),
                            row_focus,
                        ))),
                )
        })
        .when(approved && collapsed, |d| {
            d.child(components::icon(Icon::CircleCheck, 16., t.colors.success))
        })
        // The file's status in the colour git readers expect: amber changed,
        // green added, red deleted, accent renamed (T-135).
        .child({
            let c = status_color(t, card.status);
            div()
                .px_1p5()
                .rounded(px(crate::settings::rr(4.)))
                .bg(rgba(components::with_alpha(c, 0x1f)))
                .text_color(rgb(c))
                .font_weight(FontWeight::SEMIBOLD)
                .text_xs()
                .child(badge(card.status))
        })
        // A deep path gives up its folders (cut in the middle) before the
        // file name, and never pushes the card's actions away (T-123).
        .child(
            div()
                .font_family(mono())
                .text_sm()
                .flex()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_color(rgb(t.colors.muted))
                        .child(crate::queue::middle(&dir, 44)),
                )
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(file),
                ),
        )
        // T-117: changed since your last review.
        .when(card.hunks.iter().any(|&i| cx.hunks[i].new_since), |d| {
            d.child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .px(px(7.))
                    .rounded(px(crate::settings::rr(6.)))
                    .border_1()
                    .border_color(rgba(components::with_alpha(t.colors.brand, 0x80)))
                    .text_xs()
                    .text_color(rgb(t.colors.ink))
                    .child("Changed since your review"),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_xs()
                .text_color(rgb(t.colors.muted))
                // A single change shows only the path: the scope text that
                // used to follow it read as the file's first line (T-156).
                .child(match only {
                    Some(_) => String::new(),
                    None => format!("{} changes", card.hunks.len()),
                }),
        )
        .when_some(category, |d, cat| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .text_xs()
                    .text_color(rgb(t.colors.muted))
                    // The category is a label of its own; the key hint is a
                    // separate group, so "space" does not read as part of it
                    // (T-132).
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(1.))
                            .rounded(px(crate::settings::pill()))
                            .border_1()
                            .border_color(rgba(components::with_alpha(t.colors.brand, 0x66)))
                            .text_color(rgb(t.colors.ink))
                            .child(category_label(cat)),
                    ),
            )
        })
        .map(|d| {
            let (mut adds, mut dels) = (0, 0);
            for &i in &card.hunks {
                for l in &cx.s.hunks[cx.hunks[i].k].lines {
                    match l.kind {
                        diff::LineKind::Add => adds += 1,
                        diff::LineKind::Del => dels += 1,
                        _ => {}
                    }
                }
            }
            let reviewed = cx.hunks[target].approved;
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(components::fs(12.))
                    .child(
                        div()
                            .text_color(rgb(t.diff.add_rail))
                            .child(format!("+{adds}")),
                    )
                    .child(
                        div()
                            .text_color(rgb(t.diff.del_rail))
                            .child(format!("−{dels}")),
                    )
                    .when_some(
                        cx.on_row.clone().filter(|_| cx.compact && !cx.typing),
                        |d, on| {
                            d.child(
                                div()
                                    .id(("compact-reviewed", target))
                                    .cursor_pointer()
                                    .flex()
                                    .gap(px(5.))
                                    .items_center()
                                    .px(px(6.))
                                    .py(px(4.))
                                    .rounded(px(6.))
                                    .hover(|s| s.bg(rgba(t.colors.glass_hover)))
                                    .text_color(rgb(if reviewed {
                                        t.colors.success
                                    } else {
                                        t.colors.muted
                                    }))
                                    .child(components::icon(
                                        Icon::Check,
                                        14.,
                                        if reviewed {
                                            t.colors.success
                                        } else {
                                            t.colors.muted
                                        },
                                    ))
                                    .child(if reviewed {
                                        "Reviewed"
                                    } else {
                                        "Mark reviewed"
                                    })
                                    .on_click(move |_, _, app| {
                                        on(RowAction::Review(target, reviewed), app)
                                    }),
                            )
                        },
                    ),
            )
        })
        // A state, not buttons: the keys for this change are in the footer
        // (user, 2026-12-15: the header's buttons repeated them).
        .when(approved && !cx.compact, |d| {
            d.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(crate::components::fs(12.))
                    .text_color(rgb(t.colors.success))
                    .child(components::icon(Icon::Check, 13., t.colors.success))
                    .child("Reviewed"),
            )
        })
}

/// Render one file of the step inside the diff frame (T-120): a flat
/// section, not a rounded card. Its header row (when it has one) opens it
/// with a hairline; the frame's fixed header stands in for the first's.
/// `window` is the part of the card's rows (px below its header) to build;
/// the rest is kept as empty space of the same height (T-092).
/// The height `file_card` draws for `card`: its header plus the body, which a
/// folded or collapsing hunk shrinks (T-124).
pub fn card_height(card: &CardModel, hunks: &[HunkState]) -> f32 {
    let only = (card.hunks.len() == 1).then(|| &hunks[card.hunks[0]]);
    let body = match only {
        Some(s) if s.collapsed => 0.,
        _ => card.body_height(),
    };
    card.header_h() + body
}

pub fn file_card(t: &Theme, card: &CardModel, cx: &Ctx, window: Range<f32>) -> gpui::Div {
    let shell = div()
        .flex()
        .flex_col()
        .min_w_0()
        .flex_none()
        .when(card.header, |d| {
            d.child(
                header(t, card, cx)
                    .border_t_1()
                    .border_color(rgba(t.colors.hairline_strong)),
            )
        });
    let only = (card.hunks.len() == 1).then(|| &cx.hunks[card.hunks[0]]);
    let folded = only.is_some_and(|s| s.collapsed);
    if folded {
        return shell;
    }
    let cursor_hunk = cx.cursor.map(|(h, _)| h);
    let (shown, before, after) = rows::window(&card.rows, window.start, window.end);
    let body = div()
        .flex()
        .flex_col()
        .when(before > 0., |d| d.child(div().flex_none().h(px(before))))
        .children({
            let rows = &card.rows;
            // Edge to edge, as wide as the code lines (UI review 2026-12-16).
            let wrap = |item: gpui::Div| item.overflow_hidden().into_any_element();
            shown.map(move |index| match &rows[index] {
                row @ Row::Gap { .. } => gap_row(t, row, cursor_hunk, cx.on_row.as_ref()),
                Row::Scope { row, .. } => scope_row(t, row).into_any_element(),
                row @ Row::Line { .. } => line_row(t, cx, row).into_any_element(),
                row @ Row::Split { .. } => split_row(t, cx, row).into_any_element(),
                Row::Composer { h, .. } => composer_row(t, cx, *h).into_any_element(),
                Row::Comment {
                    hunk,
                    body,
                    card,
                    lines,
                    long,
                    narrow,
                    expanded,
                } => {
                    let shape = NoteShape {
                        lines: *lines,
                        long: *long,
                        narrow: *narrow,
                    };
                    wrap(comment_row(t, cx, (*hunk, *body), card, shape, *expanded))
                }
                Row::Earlier {
                    hunk,
                    body,
                    key,
                    count,
                    open,
                    narrow,
                } => wrap(earlier_row(
                    t,
                    cx,
                    (*hunk, *body),
                    key,
                    *count,
                    *open,
                    *narrow,
                )),
                Row::Note {
                    hunk,
                    body,
                    idx,
                    tag,
                    text,
                    lines,
                    long,
                    narrow,
                } => {
                    let shape = NoteShape {
                        lines: *lines,
                        long: *long,
                        narrow: *narrow,
                    };
                    wrap(note_row(t, cx, (*hunk, *body), *idx, tag, text, shape))
                }
            })
        })
        .when(after > 0., |d| d.child(div().flex_none().h(px(after))));
    shell.child(body)
}
