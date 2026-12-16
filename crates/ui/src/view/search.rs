//! `/` in the Code tab: search the pull request's diff (user, 2026-12-13).
//! Typing jumps to the first match from where the search began; `↵` keeps
//! the matches lit, `n` / `⇧N` go to the next and previous one and `esc`
//! clears them (or, while typing, goes back to where the cursor was).

use super::*;
use std::ops::Range;

/// The diff search of one pull request.
pub(super) struct DiffSearch {
    /// The session it belongs to: another review starts without it.
    pub key: String,
    pub query: String,
    /// The bar has the keys.
    pub typing: bool,
    /// The match the cursor is on, into [`AppView::search_hits`].
    pub at: Option<usize>,
    /// Where the cursor was when `/` was pressed: (step, change, line).
    pub from: (usize, usize, usize),
}

/// One match: step, change in the step, line of the change and the bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Hit {
    pub step: usize,
    pub hunk: usize,
    pub line: usize,
    pub range: Range<usize>,
}

/// Every place `query` occurs in `text`, as byte ranges. Smart case: a
/// query in lower case ignores case, one with a capital letter does not.
pub(crate) fn find_all(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let exact = query.chars().any(char::is_uppercase);
    let fold = |c: char| {
        if exact {
            c
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    };
    let q: Vec<char> = query.chars().map(fold).collect();
    let t: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + q.len() <= t.len() {
        if (0..q.len()).all(|j| fold(t[i + j].1) == q[j]) {
            let end = t.get(i + q.len()).map_or(text.len(), |&(b, _)| b);
            out.push(t[i].0..end);
            i += q.len();
        } else {
            i += 1;
        }
    }
    out
}

impl AppView {
    /// The search of the open review, if there is one.
    pub(super) fn search(&self) -> Option<&DiffSearch> {
        self.diff_search.as_ref().filter(|s| s.key == self.s.key)
    }

    /// Every match in review order.
    pub(super) fn search_hits(&self) -> Vec<Hit> {
        let Some(s) = self.search() else {
            return Vec::new();
        };
        let mut hits = Vec::new();
        for (step, st) in self.s.steps.iter().enumerate() {
            for (hunk, &k) in st.hunks.iter().enumerate() {
                for (line, l) in self.s.hunks[k].lines.iter().enumerate() {
                    for range in find_all(&l.text, &s.query) {
                        hits.push(Hit {
                            step,
                            hunk,
                            line,
                            range,
                        });
                    }
                }
            }
        }
        hits
    }

    /// `/`: the search bar, empty, from the cursor line.
    pub(super) fn open_search(&mut self, cx: &mut Context<Self>) {
        self.diff_search = Some(DiffSearch {
            key: self.s.key.clone(),
            query: String::new(),
            typing: true,
            at: None,
            from: (self.nav.step, self.hunk_cur, self.line_cur),
        });
        cx.notify();
    }

    /// Drop the search and its highlights.
    pub(super) fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.diff_search = None;
        cx.notify();
    }

    /// `n` (`forward`) or `⇧N`: the next or previous match, round the end.
    pub(super) fn search_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let hits = self.search_hits();
        let Some(s) = self.search() else {
            return;
        };
        if hits.is_empty() {
            let msg = format!("No match for “{}”", s.query);
            return self.show_toast(msg, cx);
        }
        let here = (self.nav.step, self.hunk_cur, self.line_cur);
        let place = |h: &Hit| (h.step, h.hunk, h.line);
        // From the match the cursor is on, else from the cursor line.
        let at =
            s.at.filter(|&i| hits.get(i).is_some_and(|h| place(h) == here));
        let i = match (at, forward) {
            (Some(i), true) => (i + 1) % hits.len(),
            (Some(i), false) => (i + hits.len() - 1) % hits.len(),
            (None, true) => hits.iter().position(|h| place(h) > here).unwrap_or(0),
            (None, false) => hits
                .iter()
                .rposition(|h| place(h) < here)
                .unwrap_or(hits.len() - 1),
        };
        self.go_hit(&hits, i);
        cx.notify();
    }

    fn go_hit(&mut self, hits: &[Hit], i: usize) {
        let h = &hits[i];
        self.jump_to_note(h.step, h.hunk, h.line);
        if let Some(s) = self.diff_search.as_mut() {
            s.at = Some(i);
        }
    }

    /// While typing: the first match from where the search began.
    fn search_live(&mut self) {
        let hits = self.search_hits();
        let Some(from) = self.search().map(|s| s.from) else {
            return;
        };
        let first = hits
            .iter()
            .position(|h| (h.step, h.hunk, h.line) >= from)
            .or((!hits.is_empty()).then_some(0));
        match first {
            Some(i) => self.go_hit(&hits, i),
            // No match: back where the search began, as in vim.
            None => {
                self.search_go_back();
                if let Some(s) = self.diff_search.as_mut() {
                    s.at = None;
                }
            }
        }
    }

    /// Put the cursor back where `/` was pressed.
    fn search_go_back(&mut self) {
        let Some((step, hunk, line)) = self.search().map(|s| s.from) else {
            return;
        };
        if self.s.steps.get(step).is_some_and(|s| hunk < s.hunks.len()) {
            self.jump_to_note(step, hunk, line);
        }
    }

    /// The Code tab's search keys; `true` when the key was one.
    pub(super) fn search_key(&mut self, a: KeyAction, cx: &mut Context<Self>) -> bool {
        match a {
            KeyAction::Filter => self.open_search(cx),
            KeyAction::SearchNext if self.search().is_some() => self.search_step(true, cx),
            KeyAction::SearchNext => {
                let msg = format!("{} searches the code first", self.kl(KeyAction::Filter));
                self.show_toast(msg, cx);
            }
            // ⇧N goes back while matches are lit, as in vim; it toggles the
            // AI notes otherwise.
            KeyAction::ToggleNotes if self.search().is_some() => self.search_step(false, cx),
            KeyAction::Cancel if self.search().is_some() => self.clear_search(cx),
            _ => return false,
        }
        true
    }

    /// A key while the bar is typed in (dev hooks call this too).
    pub(super) fn search_press(
        &mut self,
        key: &str,
        key_char: Option<&str>,
        (control, alt, platform): (bool, bool, bool),
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.diff_search.as_mut() else {
            return;
        };
        match (key, control, platform) {
            ("escape", ..) => {
                self.search_go_back();
                self.diff_search = None;
            }
            ("enter", ..) => {
                s.typing = false;
                if s.query.is_empty() {
                    self.diff_search = None;
                }
            }
            ("backspace", _, true) | ("u", true, _) => {
                s.query.clear();
                s.at = None;
            }
            ("backspace", ..) => {
                if s.query.pop().is_none() {
                    self.search_go_back();
                    self.diff_search = None;
                } else {
                    self.search_live();
                }
            }
            (_, false, false) if !alt || key_char.is_some() => {
                if let Some(c) = key_char.filter(|c| !c.chars().any(char::is_control)) {
                    s.query.push_str(c);
                    self.search_live();
                }
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn search_key_event(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        self.search_press(
            &k.key,
            k.key_char.as_deref(),
            (m.control, m.alt, m.platform),
            cx,
        );
    }

    /// The bar under the code: `/query▏  3 of 12  ↵ esc` while typing, the
    /// count and `n ⇧N esc` once kept.
    pub(super) fn search_bar(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let s = self.search()?;
        let t = &self.theme;
        let hits = self.search_hits();
        let count = match s.at {
            _ if s.query.is_empty() => String::new(),
            _ if hits.is_empty() => "No matches".to_string(),
            Some(i) => format!("{} of {}", i + 1, hits.len()),
            None => format!("{} matches", hits.len()),
        };
        let field = div()
            .flex()
            .items_center()
            .max_w(px(320.))
            .overflow_hidden()
            .font_family(crate::diffview::mono())
            .child(div().text_color(rgb(t.colors.brand)).child("/"))
            .child(
                div()
                    .text_color(rgb(t.colors.ink))
                    .whitespace_nowrap()
                    .child(s.query.clone()),
            )
            .when(s.typing, |d| {
                d.child(div().w(px(2.)).h(px(16.)).bg(rgb(t.colors.brand)))
            })
            .when(s.typing && s.query.is_empty(), |d| {
                d.child(
                    div()
                        .pl(px(4.))
                        .text_color(rgb(t.colors.muted))
                        .child("search the code"),
                )
            });
        let bar = components::glass_bar(t)
            .py(px(6.))
            .min_w_0()
            .text_size(crate::components::fs(15.))
            .child(field)
            .when(!count.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_color(rgb(if hits.is_empty() {
                            t.colors.deletion
                        } else {
                            t.colors.muted
                        }))
                        .child(count),
                )
            });
        Some(if s.typing {
            bar.child(
                div()
                    .id("search-keep")
                    .cursor_pointer()
                    .child(self.hint("↵", "keep"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.search_press("enter", None, (false, false, false), cx)
                    })),
            )
            .child(
                div()
                    .id("search-cancel")
                    .cursor_pointer()
                    .child(self.hint("esc", "cancel"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.search_press("escape", None, (false, false, false), cx)
                    })),
            )
        } else {
            bar.child(self.key_btn(
                "search-next",
                &self.kl(KeyAction::SearchNext),
                "next",
                KeyAction::SearchNext,
                cx,
            ))
            .child(self.key_btn(
                "search-prev",
                &self.kl(KeyAction::ToggleNotes),
                "prev",
                KeyAction::ToggleNotes,
                cx,
            ))
            .child(self.key_btn(
                "search-clear",
                "esc",
                "clear",
                KeyAction::Cancel,
                cx,
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::find_all;

    #[test]
    fn lower_case_ignores_case_and_a_capital_does_not() {
        let t = "let Order = order.clone(); // ORDER";
        assert_eq!(find_all(t, "order"), vec![4..9, 12..17, 30..35]);
        assert_eq!(find_all(t, "Order"), vec![4..9]);
        assert_eq!(find_all(t, ""), Vec::<std::ops::Range<usize>>::new());
        assert_eq!(find_all(t, "missing"), Vec::<std::ops::Range<usize>>::new());
    }

    #[test]
    fn matches_do_not_overlap_and_ranges_are_bytes() {
        assert_eq!(find_all("aaaa", "aa"), vec![0..2, 2..4]);
        // "é" is two bytes: the match after it starts at byte 3.
        assert_eq!(find_all("é ok", "ok"), vec![3..5]);
        assert_eq!(find_all("ÉCOLE école", "école"), vec![0..6, 7..13]);
    }
}
