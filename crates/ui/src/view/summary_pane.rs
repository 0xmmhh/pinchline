//! Summary and private notes replace the review steps while open.

use super::changes::{note_group, note_headline};
use super::*;

impl AppView {
    /// Toggle between the summary and review steps.
    pub(super) fn toggle_summary(&mut self) {
        self.side_overlay = false;
        if !self.summary_open {
            self.summary_open = true;
            self.summary_scroll.set_offset(gpui::Point::default());
            self.summary_keys = true;
            self.summary_cur = 0;
            self.summary_return_ask = self.composing == Some(Field::Ask);
            if self.summary_return_ask {
                self.composing = None;
                self.focus_field = Some(None);
            }
        } else {
            self.close_summary();
        }
    }

    pub(super) fn close_summary(&mut self) {
        if std::mem::take(&mut self.summary_return_ask) && self.ask_open && self.composing.is_none()
        {
            self.composing = Some(Field::Ask);
            self.focus_field = Some(Some(Field::Ask));
        }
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
            KeyAction::MoveDown | KeyAction::MoveUp if !notes.is_empty() => {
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
            KeyAction::Confirm => {
                if let Some(&(index, ..)) = notes.get(self.summary_cur) {
                    self.visit_finding(index, cx);
                }
            }

            // Any other key is the code's: the pane stays open.
            _ => {
                self.summary_keys = false;
                return false;
            }
        }
        true
    }

    fn visit_finding(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.ask_open
            && self.ask_draft_anchor.is_none()
            && self
                .ask_field
                .as_ref()
                .is_some_and(|field| !field.read(cx).value().trim().is_empty())
        {
            self.ask_draft_anchor = self.ask_context().map(|(label, code)| {
                let path = self
                    .current_hunk()
                    .map(|h| h.path.clone())
                    .unwrap_or_default();
                (label, code, path)
            });
        }
        self.open_ai_note(index, cx);
    }

    pub(super) fn render_summary_pane(&self, cx: &mut Context<Self>) -> gpui::Div {
        let body = self.summary_body(cx);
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
    }

    /// The summary and the notes, one child a row (`summary_key` scrolls to
    /// a note by its place).
    fn summary_body(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let t = &self.theme;
        let summary = self.s.summary.trim();
        let notes = self.summary_notes();
        if summary.is_empty() && notes.is_empty() {
            let busy = self.planning_since(&self.s).is_some();
            let available = self.agent_available();
            return vec![
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(32.))
                    .gap(px(12.))
                    .child(components::icon(Icon::Sparkles, 22., t.colors.muted))
                    .child(if busy {
                        "Generating summary…"
                    } else {
                        "No AI summary yet"
                    })
                    .when(
                        !busy && !self.s.hunks.is_empty() && !self.s.repo.as_os_str().is_empty(),
                        |d| {
                            d.child(
                                div()
                                    .id("generate-summary")
                                    .cursor_pointer()
                                    .rounded(px(crate::settings::rr(8.)))
                                    .px(px(12.))
                                    .py(px(8.))
                                    .bg(rgb(t.colors.ink))
                                    .text_color(rgb(t.colors.surface))
                                    .hover(|d| d.opacity(0.9))
                                    .child(if available {
                                        "Generate summary"
                                    } else {
                                        "Set up agent"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.agent_available() {
                                            this.open_setup(cx);
                                            return;
                                        }
                                        if this.planning.is_none() {
                                            this.spawn_planning(
                                                PlanJob {
                                                    key: this.s.key.clone(),
                                                    cwd: this.s.repo.clone(),
                                                    req: this.s.plan_request(),
                                                    pr: this.s.pr.clone(),
                                                },
                                                cx,
                                            );
                                            cx.notify();
                                        }
                                    })),
                            )
                        },
                    )
                    .into_any_element(),
            ];
        }
        let mut out = vec![if summary.is_empty() {
            div()
                .text_color(rgb(t.colors.muted))
                .child("No AI summary yet")
                .into_any_element()
        } else {
            self.render_markdown(&markdown::parse(summary))
                .pb(px(8.))
                .into_any_element()
        }];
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
                    0 => "No findings".to_string(),
                    1 => "1 finding".to_string(),
                    n => format!("{n} findings"),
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
            let on = row == self.summary_cur;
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
                                    .flex()
                                    .min_w_0()
                                    .font_family(diffview::mono())
                                    .text_size(crate::components::fs(12.))
                                    .text_color(rgb(t.colors.muted))
                                    .child(div().min_w_0().truncate().child(file))
                                    .child(
                                        div().flex_none().child(format!(":{}", note.line.number)),
                                    ),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.summary_cur = row;
                        this.summary_keys = true;
                        this.visit_finding(index, cx);
                    }))
                    .into_any_element(),
            );
        }
        out
    }
}
