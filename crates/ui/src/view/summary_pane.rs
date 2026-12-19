//! Summary and private notes replace the review steps while open.

use super::changes::{note_group, note_headline};
use super::*;

impl AppView {
    /// Toggle between the summary and review steps.
    pub(super) fn toggle_summary(&mut self) {
        self.side_overlay = false;
        if !self.summary_open {
            self.summary_open = true;
            self.summary_desc =
                self.s.pr.is_some() && self.s.summary.trim().is_empty() && self.s.notes.is_empty();
            self.summary_scroll.set_offset(gpui::Point::default());
            self.summary_keys = true;
            self.summary_cur = 0;
            // Return keyboard focus from chat to the summary.
            if self.ask_open {
                self.ask_open = false;
                self.composing = None;
                self.focus_field = Some(None);
            }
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
            KeyAction::NextTab | KeyAction::PrevTab if self.s.pr.is_some() => {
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
                    self.close_summary();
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
        let body = if self.summary_desc {
            self.summary_description()
        } else {
            self.summary_body(cx)
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .id("summary-scroll")
                    .flex_1()
                    .min_h_0()
                    .track_scroll(&self.summary_scroll)
                    .overflow_y_scroll()
                    .px(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .text_size(components::fs(13.))
                    .children(body),
            )
            .when(self.s.pr.is_some(), |d| {
                d.child(
                    div()
                        .id("summary-description")
                        .cursor_pointer()
                        .text_color(rgb(t.colors.muted))
                        .text_size(components::fs(12.))
                        .child(if self.summary_desc {
                            "Show summary"
                        } else {
                            "PR description"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.summary_keys = true;
                            this.summary_key(KeyAction::NextTab, cx);
                            cx.notify()
                        })),
                )
            })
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
                        this.close_summary();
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
