//! The AI summary beside the code (user, 2026-12-15, D1 in
//! `notes-summary-mock.html`): `d` opens it where Ask opens, so the code
//! stays in view. Two tabs, the agent's summary with its notes as a list,
//! and the PR's description. In it `j/k` move through the notes, `↵` goes
//! to one (the pane stays open and the keys go back to the code), `⇥`
//! switches the tabs, `esc` closes it; `d` gives it the keys again, or
//! closes it when it has them.

use super::changes::{note_group, note_headline};
use super::*;

impl AppView {
    /// `d`: open the pane with the keys, give it the keys back, or close it.
    pub(super) fn toggle_summary(&mut self) {
        self.side_overlay = false;
        if !self.summary_open {
            self.summary_open = true;
            self.summary_keys = true;
            self.summary_cur = 0;
            // One pane on the right at a time.
            if self.ask_open {
                self.ask_open = false;
                self.composing = None;
                self.focus_field = Some(None);
            }
        } else if !self.summary_keys {
            self.summary_keys = true;
        } else {
            self.close_summary();
        }
    }

    pub(super) fn close_summary(&mut self) {
        self.summary_open = false;
        self.summary_keys = false;
    }

    /// Every note with a place in the diff, hidden or not, in review order:
    /// (note index, step, hunk, line).
    fn summary_notes(&self) -> Vec<(usize, usize, usize, usize)> {
        let mut v = self.notes_in_order();
        v.extend(self.hidden_notes_in_order());
        v.sort_by_key(|&(_, s, h, l)| (s, h, l));
        v
    }

    /// The pane's keys, when it is open. True when the key was used.
    pub(super) fn summary_key(&mut self, a: KeyAction, cx: &mut Context<Self>) -> bool {
        if a == KeyAction::ReadDescription {
            self.toggle_summary();
            return true;
        }
        if !self.summary_open {
            return false;
        }
        if a == KeyAction::Cancel {
            self.close_summary();
            return true;
        }
        if !self.summary_keys {
            return false;
        }
        let notes = self.summary_notes();
        match a {
            KeyAction::NextTab | KeyAction::PrevTab => {
                self.summary_desc = !self.summary_desc;
                self.summary_cur = 0;
                self.summary_scroll.set_offset(gpui::Point::default());
            }
            KeyAction::MoveDown | KeyAction::MoveUp if !self.summary_desc && !notes.is_empty() => {
                let last = notes.len() - 1;
                self.summary_cur = if a == KeyAction::MoveDown {
                    (self.summary_cur + 1).min(last)
                } else {
                    self.summary_cur.saturating_sub(1)
                };
                // The scroll's children: the summary, the notes' label, then
                // one row a note.
                self.summary_scroll.scroll_to_item(self.summary_cur + 2);
            }
            KeyAction::MoveDown
            | KeyAction::MoveUp
            | KeyAction::HalfPageDown
            | KeyAction::HalfPageUp
            | KeyAction::GoTop
            | KeyAction::GoBottom => scroll_by(&self.summary_scroll, a),
            KeyAction::Confirm if !self.summary_desc => {
                if let Some(&(index, ..)) = notes.get(self.summary_cur) {
                    self.summary_keys = false;
                    self.open_ai_note(index, cx);
                }
            }
            KeyAction::Confirm => {}
            // Any other key is the code's: the pane stays open.
            _ => {
                self.summary_keys = false;
                return false;
            }
        }
        true
    }

    pub(super) fn render_summary_pane(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let name = agent_name();
        let tab = |id: &'static str, label: &'static str, on: bool, desc: bool| {
            div()
                .id(id)
                .cursor_pointer()
                .px(px(10.))
                .py(px(3.))
                .rounded(px(crate::settings::rr(6.)))
                .text_size(crate::components::fs(13.))
                .when(on, |d| {
                    d.bg(rgba(t.colors.glass_hover))
                        .text_color(rgb(t.colors.ink))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                })
                .when(!on, |d| d.text_color(rgb(t.colors.muted)))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.summary_desc = desc;
                    this.summary_keys = true;
                    this.summary_scroll.set_offset(gpui::Point::default());
                    cx.notify();
                }))
        };
        let header = div()
            .px(px(14.))
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .border_b_1()
            .border_color(rgba(t.colors.hairline))
            .child(components::agent_icon(t, &name, 18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .p(px(2.))
                    .gap(px(2.))
                    .rounded(px(crate::settings::rr(8.)))
                    .border_1()
                    .border_color(rgba(t.colors.hairline_strong))
                    .child(tab("summary-tab", "Summary", !self.summary_desc, false))
                    .child(tab(
                        "summary-desc-tab",
                        "Description",
                        self.summary_desc,
                        true,
                    )),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("summary-close")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(crate::components::fs(13.))
                    .text_color(rgb(t.colors.muted))
                    .child("Close")
                    .child(self.keycap(&self.keymap.label(KeyAction::ReadDescription)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_summary();
                        cx.notify();
                    })),
            );
        let body = if self.summary_desc {
            self.summary_description()
        } else {
            self.summary_body(cx)
        };
        let hints: Vec<(String, &str)> = if !self.summary_keys {
            vec![(self.keymap.label(KeyAction::ReadDescription), "keys here")]
        } else if self.summary_desc {
            vec![
                (
                    format!(
                        "{} {}",
                        self.keymap.label(KeyAction::MoveDown),
                        self.keymap.label(KeyAction::MoveUp)
                    ),
                    "scroll",
                ),
                ("⇥".into(), "summary"),
                ("esc".into(), "close"),
            ]
        } else {
            vec![
                (
                    format!(
                        "{} {}",
                        self.keymap.label(KeyAction::MoveDown),
                        self.keymap.label(KeyAction::MoveUp)
                    ),
                    "move",
                ),
                ("↵".into(), "go to the note"),
                ("⇥".into(), "description"),
                ("esc".into(), "close"),
            ]
        };
        let footer = div()
            .px(px(14.))
            .h(px(40.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(12.))
            .border_t_1()
            .border_color(rgba(t.colors.hairline))
            .children(hints.iter().map(|(cap, label)| self.hint(cap, label)));
        div()
            .w(px(ASK_W))
            .flex_none()
            .h_full()
            .pt(px(self.ask_top()))
            .pr(px(12.))
            .pb(px(12.))
            .child(
                self.card()
                    .size_full()
                    .flex()
                    .flex_col()
                    // The pane has the keys: its frame says so.
                    .when(self.summary_keys, |d| {
                        d.border_color(rgba(components::with_alpha(t.colors.brand, 0x80)))
                    })
                    .child(header)
                    .child(
                        div()
                            .id("summary-scroll")
                            .flex_1()
                            .min_h_0()
                            .track_scroll(&self.summary_scroll)
                            .overflow_y_scroll()
                            .px(px(18.))
                            .py(px(18.))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .text_size(crate::components::fs(14.))
                            .children(body),
                    )
                    .child(footer),
            )
    }

    /// The summary and the notes, one child a row (`summary_key` scrolls to
    /// a note by its place).
    fn summary_body(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let t = &self.theme;
        let summary = self.s.summary.trim();
        let mut out = vec![if summary.is_empty() {
            div()
                .pb(px(8.))
                .text_color(rgb(t.colors.muted))
                .child(if self.s.planned_by_agent {
                    "The agent wrote no summary for this review."
                } else {
                    "No AI summary yet: the agent is still planning, or none is set up."
                })
                .into_any_element()
        } else {
            self.render_markdown(&markdown::parse(summary))
                .pb(px(8.))
                .into_any_element()
        }];
        let notes = self.summary_notes();
        out.push(
            div()
                .pt(px(8.))
                .pb(px(2.))
                .border_t_1()
                .border_color(rgba(t.colors.hairline_strong))
                .text_size(crate::components::fs(12.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(t.colors.muted))
                .child(match notes.len() {
                    0 => "No notes".to_string(),
                    1 => "1 note".to_string(),
                    n => format!("{n} notes"),
                })
                .into_any_element(),
        );
        for (row, &(index, ..)) in notes.iter().enumerate() {
            let note = &self.s.notes[index];
            let path = self
                .s
                .note_pos(note)
                .map(|(h, _)| self.s.hunks[h].path.clone())
                .unwrap_or_default();
            let file = path.rsplit('/').next().unwrap_or(&path).to_string();
            let color = self.note_color(note_group(&note.tag));
            let on = self.summary_keys && row == self.summary_cur;
            out.push(
                div()
                    .id(("summary-note", index))
                    .cursor_pointer()
                    .px(px(10.))
                    .py(px(11.))
                    .rounded(px(crate::settings::rr(8.)))
                    .border_1()
                    .border_color(if on {
                        rgba(t.colors.hairline_strong)
                    } else {
                        rgba(0)
                    })
                    .when(on, |d| d.bg(rgba(t.colors.glass_hover)))
                    .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                    .flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .mt(px(7.))
                            .flex_none()
                            .size(px(7.))
                            .rounded_full()
                            .bg(rgb(color)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(note_headline(note))
                            .child(
                                div()
                                    .font_family(diffview::mono())
                                    .text_size(crate::components::fs(12.))
                                    .text_color(rgb(t.colors.faint))
                                    .child(format!("{file}:{}", note.line.number)),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.summary_cur = row;
                        this.summary_keys = false;
                        this.open_ai_note(index, cx);
                    }))
                    .into_any_element(),
            );
        }
        out
    }

    /// The PR's description from GitHub; a local review has none.
    fn summary_description(&self) -> Vec<gpui::AnyElement> {
        let t = &self.theme;
        let pr = match &self.open {
            Some(Target::Pr(pr)) => Some(pr),
            _ => None,
        };
        let detail = self.detail.as_ref().filter(|d| Some(&d.pr) == pr);
        let el = match (pr, detail) {
            (None, _) => div()
                .text_color(rgb(t.colors.muted))
                .child("A local review has no description.")
                .into_any_element(),
            (Some(_), None) => div()
                .text_color(rgb(t.colors.muted))
                .child("Loading the description…")
                .into_any_element(),
            (Some(_), Some(d)) if d.body.trim().is_empty() => div()
                .text_color(rgb(t.colors.faint))
                .child("No description provided.")
                .into_any_element(),
            (Some(_), Some(d)) => self
                .render_markdown(&markdown::parse(&d.body))
                .into_any_element(),
        };
        vec![el]
    }
}
