use super::*;

/// Frames a jump to a note keeps re-aiming: after a step change or an
/// unfold the cards are laid out a frame or two later.
const CENTER_FRAMES: u8 = 8;

/// A diff narrower than this (px) has no room for the key hints on a note's
/// buttons: Hide, Show more and Hide notes with their keys need ~360 px.
const NOTE_NARROW: f32 = 400.;

pub(super) const NOTE_GROUPS: [(&str, &str, &str); 4] = [
    ("Risk", "Risks", "risk"),
    ("Question", "Questions", "question"),
    ("Interesting", "Interesting observations", "observation"),
    ("Other", "Other notes", "note"),
];

/// `file` and `suffix` (":12") in at most `max` characters: a long name
/// loses its middle ("CreateOr…Request.cs:12"), never the line number.
fn file_link(file: &str, suffix: &str, max: usize) -> String {
    let n = file.chars().count();
    let room = max.saturating_sub(suffix.chars().count()).max(8);
    if n <= room {
        return format!("{file}{suffix}");
    }
    let tail = (room - 1) / 2 + (room - 1) % 2;
    let head = room - 1 - tail;
    let start: String = file.chars().take(head).collect();
    let end: String = file.chars().skip(n - tail).collect();
    format!("{start}…{end}{suffix}")
}

pub(super) fn note_group(tag: &str) -> usize {
    NOTE_GROUPS[..3]
        .iter()
        .position(|(name, ..)| *name == tag)
        .unwrap_or(3)
}

/// What a note is about in a few words, for the overview: the agent's
/// title, else the first sentence of its text, cut short. The whole text
/// stays on the note under its line.
pub(super) fn note_headline(note: &agent::Note) -> String {
    const MAX: usize = 60;
    let source = if note.title.trim().is_empty() {
        &note.text
    } else {
        &note.title
    };
    let flat = source
        .replace('`', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let first = flat
        .find(". ")
        .map_or(flat.as_str(), |end| &flat[..end])
        .trim_end_matches('.');
    if first.chars().count() <= MAX {
        return first.to_string();
    }
    let cut: String = first.chars().take(MAX).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{}…", cut.trim_end_matches([',', ';', ':']))
}

/// One entry of a step's marks: a colour dot (or the comment icon) and the
/// count.
pub(super) struct StepMark {
    pub count: usize,
    pub color: u32,
    pub comment: bool,
}

/// The diff frame's footer (keys and Ask), px.
const FOOTER_H: f32 = 46.;

impl AppView {
    /// Whether the key bar under the diff shows: as Help / `⇧H` left it.
    /// It sits in the frame's footer and drops keys that do not fit, so it
    /// shows at every width (it floated over the code before).
    pub(super) fn key_bar_shown(&self) -> bool {
        self.key_bar.unwrap_or(true)
    }

    /// What a step holds besides code: agent notes by kind, then your held
    /// comments. Drawn as dots with counts so more kinds fit on one line.
    pub(super) fn step_marks(&self, step: usize) -> Vec<StepMark> {
        let hunks = &self.s.steps[step].hunks;
        let mut counts = [0; NOTE_GROUPS.len()];
        if crate::settings::ai_notes() {
            for note in &self.s.notes {
                if self
                    .s
                    .note_pos(note)
                    .is_some_and(|(k, _)| hunks.contains(&k))
                {
                    counts[note_group(&note.tag)] += 1;
                }
            }
        }
        let mut marks: Vec<StepMark> = counts
            .into_iter()
            .enumerate()
            .filter(|&(_, count)| count != 0)
            .map(|(group, count)| StepMark {
                count,
                color: self.note_color(group),
                comment: false,
            })
            .collect();
        let comments = self
            .s
            .drafts()
            .iter()
            .filter(|d| self.s.draft_pos(d).is_some_and(|(k, _)| hunks.contains(&k)))
            .count();
        if comments != 0 {
            marks.push(StepMark {
                count: comments,
                color: self.theme.colors.muted,
                comment: true,
            });
        }
        marks
    }

    /// The notes of the whole review by kind, as (count, colour), for the
    /// sidebar's overview row.
    pub(super) fn note_counts(&self) -> Vec<(usize, u32)> {
        if !crate::settings::ai_notes() {
            return Vec::new();
        }
        let mut counts = [0; NOTE_GROUPS.len()];
        for note in &self.s.notes {
            if self.s.note_pos(note).is_some() {
                counts[note_group(&note.tag)] += 1;
            }
        }
        counts
            .into_iter()
            .enumerate()
            .filter(|&(_, n)| n != 0)
            .map(|(group, n)| (n, self.note_color(group)))
            .collect()
    }

    pub(super) fn note_color(&self, group: usize) -> u32 {
        match group {
            0 => self.theme.colors.deletion,
            1 => self.theme.colors.note_fg,
            2 => self.theme.colors.success,
            _ => self.theme.colors.muted,
        }
    }

    /// The notes under the AI summary: a separate list, one line per note
    /// (what it is about and where), grouped by kind. The full text is on
    /// the note in the diff, one click away.
    pub(super) fn render_note_overview(&self, session: &Session) -> Option<gpui::Div> {
        if !crate::settings::ai_notes() || session.notes.is_empty() {
            return None;
        }
        let mut groups: [Vec<_>; NOTE_GROUPS.len()] = Default::default();
        for (index, note) in session.notes.iter().enumerate() {
            if let Some((hunk, _)) = session.note_pos(note) {
                groups[note_group(&note.tag)].push((index, &session.hunks[hunk].path, note));
            }
        }
        if groups.iter().all(Vec::is_empty) {
            return None;
        }
        let t = &self.theme;
        let small = crate::components::fs(13.);
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(10.))
                // A clear rule between the summary and the notes: the
                // theme's hairline was too faint to read as a divider.
                .child(
                    div()
                        .mt(px(8.))
                        .mb(px(2.))
                        .h(px(1.))
                        .bg(rgba(components::with_alpha(t.colors.muted, 0x80))),
                )
                .children(
                    groups
                        .into_iter()
                        .enumerate()
                        .filter(|(_, notes)| !notes.is_empty())
                        .map(|(group, notes)| {
                            let color = self.note_color(group);
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(small)
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(rgb(color))
                                        .child(div().size(px(7.)).rounded_full().bg(rgb(color)))
                                        .child(format!("{} {}", NOTE_GROUPS[group].1, notes.len())),
                                )
                                .children(notes.into_iter().map(|(index, path, note)| {
                                    let file = path.rsplit('/').next().unwrap_or(path);
                                    let old = if note.line.side == "old" {
                                        " (old)"
                                    } else {
                                        ""
                                    };
                                    div()
                                        .id(("ai-note-link", index))
                                        .cursor_pointer()
                                        .tooltip(components::tooltip(
                                            t,
                                            &format!("{path}:{}{old}", note.line.number),
                                            None,
                                        ))
                                        .on_click(move |_, w, cx| {
                                            crate::chrome::send(w, Box::new(OpenAiNote(index)), cx)
                                        })
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .pl(px(13.))
                                        .py(px(2.))
                                        .rounded(px(crate::settings::rr(6.)))
                                        .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .text_color(rgb(t.colors.ink))
                                                .child(note_headline(note)),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .max_w(px(180.))
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_size(small)
                                                .text_color(rgb(t.colors.brand))
                                                // Cut in the middle: the line
                                                // number and the extension stay
                                                // (UI review 2026-12-15, G).
                                                .child(file_link(
                                                    file,
                                                    &format!(":{}{old}", note.line.number),
                                                    22,
                                                )),
                                        )
                                }))
                        }),
                ),
        )
    }

    /// Whether the current step has agent notes to hide or show.
    pub(super) fn step_has_notes(&self) -> bool {
        crate::settings::ai_notes()
            && self
                .notes_in_order()
                .iter()
                .any(|&(_, step, ..)| step == self.nav.step)
    }

    /// `⇧N` or the bar's button: hide the notes in the diff, or show them.
    pub(super) fn toggle_notes(&mut self, cx: &mut Context<Self>) {
        if !crate::settings::ai_notes() {
            self.show_toast("AI notes are off in Settings".into(), cx);
            return;
        }
        self.notes_hidden = !self.notes_hidden;
        self.frame_cards.borrow_mut().clear();
        let key = self.keymap.label(KeyAction::ToggleNotes);
        let msg = if self.notes_hidden {
            format!("AI notes hidden, {key} shows them")
        } else {
            "AI notes shown".to_string()
        };
        self.show_toast(msg, cx);
    }

    pub(super) fn show_notes(&mut self) {
        if std::mem::take(&mut self.notes_hidden) {
            self.frame_cards.borrow_mut().clear();
        }
    }

    pub(super) fn open_ai_note(&mut self, index: usize, cx: &mut Context<Self>) {
        self.show_notes();
        self.s.set_note_hidden(index, false);
        self.frame_cards.borrow_mut().clear();
        if matches!(self.nav.screen, Screen::Description { .. }) {
            self.confirm_description();
        }
        if !matches!(self.nav.screen, Screen::Workspace { .. }) {
            return;
        }
        if let Some((_, step, hunk, line)) = self
            .notes_in_order()
            .into_iter()
            .find(|&(i, ..)| i == index)
        {
            self.jump_to_note(step, hunk, line);
            self.annotation = Some(format!("note{index}"));
        }
        if std::mem::take(&mut self.conv_refresh) {
            self.load_conversation(cx);
        }
        cx.notify();
    }

    pub(super) fn jump_to_note(&mut self, step: usize, hunk: usize, line: usize) {
        self.go_step(step as isize - self.nav.step as isize);
        self.unfold(self.s.hunks[self.step_hunks()[hunk]].id.clone());
        self.set_stop(hunk, rows::Stop::Body(line));
        self.center_note = CENTER_FRAMES;
    }

    /// The scroll offset that puts the cursor line and the note under it in
    /// the middle of the diff, once the step's cards are laid out.
    pub(super) fn note_center_offset(&self) -> Option<f32> {
        let line_top = self.cursor_line_top()?;
        let (offset, note_h) = self.annotation_bounds().unwrap_or((0., rows::LINE_H));
        let view_h = f32::from(self.scroll.bounds().size.height);
        let max = f32::from(self.scroll.max_offset().y);
        if view_h <= 0. {
            return None;
        }
        if self.in_composer() {
            let bottom = line_top + offset + note_h;
            let target = if note_h + rows::LINE_H <= view_h {
                line_top - (view_h - note_h - offset).max(0.) / 2.
            } else if self.composing == Some(Field::Suggest) {
                bottom - view_h
            } else {
                line_top
            };
            return Some(target.clamp(0., max.max(0.)));
        }
        let block = note_h;
        Some((line_top + offset - (view_h - block).max(0.) / 2.).clamp(0., max.max(0.)))
    }

    /// Every shown agent note in review order: (note, step, hunk in the
    /// step, line).
    pub(super) fn notes_in_order(&self) -> Vec<(usize, usize, usize, usize)> {
        self.notes_where(false)
    }

    /// The notes the reviewer hid, in the same shape.
    pub(super) fn hidden_notes_in_order(&self) -> Vec<(usize, usize, usize, usize)> {
        self.notes_where(true)
    }

    fn notes_where(&self, hidden: bool) -> Vec<(usize, usize, usize, usize)> {
        if !crate::settings::ai_notes() {
            return Vec::new();
        }
        let mut v: Vec<_> = (self.s.notes.iter().enumerate())
            .filter(|(_, n)| n.hidden == hidden)
            .filter_map(|(i, n)| {
                let (k, line) = self.s.note_pos(n)?;
                let (step, h) =
                    self.s.steps.iter().enumerate().find_map(|(si, st)| {
                        st.hunks.iter().position(|&x| x == k).map(|h| (si, h))
                    })?;
                Some((i, step, h, line))
            })
            .collect();
        v.sort_by_key(|&(_, s, h, l)| (s, h, l));
        v
    }

    /// A note's buttons: "Hide" hides it (a mark beside its line shows it
    /// again); "Show more" shows all of it.
    pub(super) fn note_action(
        &mut self,
        idx: usize,
        act: diffview::NoteAct,
        cx: &mut Context<Self>,
    ) {
        use diffview::NoteAct;
        if idx >= self.s.notes.len() {
            return;
        }
        match act {
            NoteAct::Hide => {
                self.s.set_note_hidden(idx, true);
                self.annotation = None;
            }
            NoteAct::Show => {
                self.show_notes();
                self.s.set_note_hidden(idx, false);
            }
            NoteAct::Expand => {
                if !self.expanded_notes.remove(&idx) {
                    self.expanded_notes.insert(idx);
                }
            }
            // Agent notes have no thread on GitHub.
            NoteAct::Resolve | NoteAct::Reply => {}
        }
        self.frame_cards.borrow_mut().clear();
        cx.notify();
    }

    /// Every comment the diff can show, by (`Session::hunks` index, line):
    /// your held ones, then GitHub's inline threads (yours, reviewers',
    /// bots'), one card per thread with its replies (user, 2026-12-07).
    /// Outdated threads (no line in this diff) stay in Conversation only.
    pub(super) fn comment_cards(&self) -> Vec<(usize, usize, rows::CommentCard)> {
        let me = self.viewer.as_deref();
        let mut out = Vec::new();
        for d in self.s.drafts() {
            if let (Some((k, line)), Some(id)) = (self.s.draft_pos(&d), d.id) {
                let text = if d.text.contains("```suggestion") {
                    let lines = &self.s.hunks[k].lines;
                    let first = d
                        .start
                        .as_ref()
                        .and_then(|(side, no)| {
                            lines.iter().position(|l| match side.as_str() {
                                "old" => l.old_no == Some(*no),
                                _ => l.new_no == Some(*no) && l.kind != diff::LineKind::Del,
                            })
                        })
                        .unwrap_or(line)
                        .min(line);
                    let old: Vec<String> = lines[first..=line]
                        .iter()
                        .filter(|l| l.kind != diff::LineKind::Del)
                        .map(|l| l.text.clone())
                        .collect();
                    markdown::show_replaced(&d.text, &old)
                } else {
                    d.text.clone()
                };
                out.push((
                    k,
                    line,
                    rows::CommentCard {
                        key: format!("draft{id}"),
                        author: me.unwrap_or("You").to_string(),
                        bot: false,
                        mine: true,
                        pending: true,
                        when: String::new(),
                        text,
                        replies: Vec::new(),
                        thread: None,
                    },
                ));
            }
        }
        let Some((pr, entries)) = &self.conversation else {
            return out;
        };
        if self.s.pr.as_ref().map(|d| &d.pr) != Some(pr) {
            return out;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        for item in crate::timeline::timeline_where(entries, true) {
            let crate::timeline::Item::Thread {
                path,
                entries: thread,
                ..
            } = item
            else {
                continue;
            };
            let Some(first) = thread.first() else {
                continue;
            };
            let git::EntryKind::Inline {
                line: Some(no),
                side,
                id,
                start_line,
                ..
            } = &first.kind
            else {
                continue;
            };
            let side = if side.as_deref() == Some("LEFT") {
                "old"
            } else {
                "new"
            };
            let Some((k, line)) = self.s.line_at(path, side, *no) else {
                continue;
            };
            // A suggestion draws over the lines it replaces (new side only).
            let text = if side == "new" && first.body.contains("```suggestion") {
                let file = self.s.file(path);
                let from = start_line.unwrap_or(*no).min(*no) as usize;
                let old: Vec<String> = file
                    .get(from.saturating_sub(1)..(*no as usize).min(file.len()))
                    .map(<[String]>::to_vec)
                    .unwrap_or_default();
                markdown::show_replaced(&first.body, &old)
            } else {
                first.body.clone()
            };
            let replies = thread[1..]
                .iter()
                .map(|r| rows::Reply {
                    author: r.author.clone(),
                    when: queue::relative_time(&r.created_at, now),
                    text: r.body.clone(),
                    lines: 1,
                })
                .collect();
            out.push((
                k,
                line,
                rows::CommentCard {
                    key: match id {
                        Some(id) => format!("gh{id}"),
                        None => format!("gh{path}:{no}:{}", first.created_at),
                    },
                    author: first.author.clone(),
                    bot: first.bot,
                    mine: me == Some(first.author.as_str()),
                    // Unsent on github.com: it goes out with your verdict.
                    pending: first.unsent,
                    when: queue::relative_time(&first.created_at, now),
                    text,
                    replies,
                    thread: id
                        .and_then(|id| self.thread_of(id))
                        .map(|t| rows::ThreadMark {
                            resolved: t.resolved,
                            by: t.resolved_by.clone(),
                            can_toggle: if t.resolved {
                                t.can_unresolve
                            } else {
                                t.can_resolve
                            },
                        }),
                },
            ));
        }
        out
    }

    /// A comment card's buttons, like a note's: "Hide" (a mark beside the
    /// line shows it again), "Show more".
    pub(super) fn comment_action(
        &mut self,
        key: &str,
        act: diffview::NoteAct,
        cx: &mut Context<Self>,
    ) {
        use diffview::NoteAct;
        match act {
            // On the "earlier comments" row: every comment of its line.
            NoteAct::Hide if rows::parse_earlier_key(key).is_some() => {
                let at = rows::parse_earlier_key(key);
                for (k, line, card) in self.comment_cards() {
                    if Some((k, line)) == at {
                        self.hidden_comments.insert(card.key);
                    }
                }
                self.annotation = None;
            }
            NoteAct::Hide => {
                self.hidden_comments.insert(key.to_string());
                self.annotation = None;
            }
            NoteAct::Show => {
                self.hidden_comments.remove(key);
            }
            NoteAct::Expand => {
                if !self.expanded_comments.remove(key) {
                    self.expanded_comments.insert(key.to_string());
                }
            }
            NoteAct::Reply => {
                if let Some(id) = key.strip_prefix("gh").and_then(|id| id.parse().ok())
                    && let Some(i) = self
                        .thread_places()
                        .iter()
                        .position(|(_, root, _)| *root == Some(id))
                {
                    self.select_tab(Tab::Conversation);
                    self.thread_sel = Some(i);
                    if let Some((item, ..)) = self.thread_places().get(i) {
                        self.conv_scroll
                            .scroll_to_item(*item + usize::from(self.conversation_error.is_some()));
                    }
                    self.composing = Some(Field::Reply);
                    self.focus_field = Some(Some(Field::Reply));
                }
            }
            NoteAct::Resolve => {
                if let Some(id) = key.strip_prefix("gh").and_then(|id| id.parse().ok()) {
                    self.toggle_thread(id, cx);
                }
            }
        }
        self.frame_cards.borrow_mut().clear();
        cx.notify();
    }

    pub(super) fn annotation_bounds(&self) -> Option<(f32, f32)> {
        let composer = self.in_composer();
        if !composer && self.annotation.is_none() {
            return None;
        }
        let mut y = rows::LINE_H;
        for row in self.card_models(self.nav.step).iter().flat_map(|c| &c.rows) {
            let (at, active) = match row {
                rows::Row::Note {
                    hunk, body, idx, ..
                } => (
                    (*hunk, *body),
                    !composer && self.annotation.as_deref() == Some(format!("note{idx}").as_str()),
                ),
                rows::Row::Comment {
                    hunk, body, card, ..
                } => (
                    (*hunk, *body),
                    !composer && self.annotation.as_ref() == Some(&card.key),
                ),
                rows::Row::Earlier {
                    hunk, body, key, ..
                } => (
                    (*hunk, *body),
                    !composer && self.annotation.as_ref() == Some(key),
                ),
                rows::Row::Composer { hunk, body, .. } => ((*hunk, *body), composer),
                _ => continue,
            };
            if at == (self.hunk_cur, self.line_cur) {
                if active {
                    return Some((y, row.height()));
                }
                y += row.height();
            }
        }
        None
    }

    pub(super) fn annotations(&self) -> Vec<String> {
        if self.cursor_reveal().is_some()
            || self
                .step_hunks()
                .get(self.hunk_cur)
                .is_none_or(|&k| self.collapsed(k))
        {
            return vec![];
        }
        self.card_models(self.nav.step)
            .iter()
            .flat_map(|c| &c.rows)
            .filter_map(|row| match row {
                rows::Row::Note {
                    hunk, body, idx, ..
                } if (*hunk, *body) == (self.hunk_cur, self.line_cur) => Some(format!("note{idx}")),
                rows::Row::Comment {
                    hunk, body, card, ..
                } if (*hunk, *body) == (self.hunk_cur, self.line_cur) => Some(card.key.clone()),
                rows::Row::Earlier {
                    hunk, body, key, ..
                } if (*hunk, *body) == (self.hunk_cur, self.line_cur) => Some(key.clone()),
                _ => None,
            })
            .collect()
    }

    /// The comment card on the cursor line, if any: its key and whether it
    /// is hidden.
    pub(super) fn comment_at_cursor(&self) -> Option<(String, bool)> {
        let &k = self.step_hunks().get(self.hunk_cur)?;
        self.comment_cards()
            .into_iter()
            .find(|(ck, line, card)| {
                (*ck, *line) == (k, self.line_cur)
                    && self.annotation.as_ref().is_none_or(|a| a == &card.key)
            })
            .map(|(.., c)| {
                let hidden = self.hidden_comments.contains(&c.key);
                (c.key, hidden)
            })
    }

    pub(super) fn next_unreviewed_step(&self, step: usize) -> Option<usize> {
        (step + 1..self.s.steps.len()).chain(0..step).find(|&i| {
            let (done, total) = self.step_done(i);
            done < total
        })
    }

    pub(super) fn go_step(&mut self, d: isize) {
        self.side_overlay = false;
        // A step is code: from Comments or Submit, picking one (a click, ⌘J,
        // ⌘K) goes to the Code tab at that step (T-124).
        if let Screen::Workspace { tab, .. } = self.nav.screen
            && tab != Tab::Changes
        {
            self.nav.set_tab(Tab::Changes);
        }
        let before = self.nav.step;
        self.nav.go_step(d);
        if self.nav.step != before {
            self.fx.step_change = Some((before, Instant::now()));
            self.fx.step_enter = Some(Instant::now());
            self.fx.step_exit = Some((before, Instant::now()));
            self.fx.focus = None;
            self.hscroll.set(0.);
        }
        self.s.save_step(self.nav.step);
        self.steps_scroll.scroll_to_item(self.nav.step);
        self.reset_cursor();
    }

    pub(super) fn step_hunks(&self) -> &[usize] {
        self.s
            .steps
            .get(self.nav.step)
            .map_or(&[], |s| s.hunks.as_slice())
    }

    pub(super) fn current_hunk(&self) -> Option<&Hunk> {
        self.step_hunks()
            .get(self.hunk_cur)
            .map(|&i| &self.s.hunks[i])
    }

    /// Lines shown above hunk `k`: what the user expanded, else the automatic
    /// function context (a near signature is pulled into view, C.3a).
    pub(super) fn revealed(&self, k: usize) -> u32 {
        let h = &self.s.hunks[k];
        let max = self.max_above(k);
        let auto = match self.s.context(k) {
            Some(diff::HunkContext::Inline { new_start }) => h.new.start - new_start,
            _ => 0,
        };
        self.expand.get(&h.id).copied().unwrap_or(auto).min(max)
    }

    /// How many lines can be revealed above hunk `k`: up to the end of the
    /// previous hunk of the same file, else to the top of the file.
    pub(super) fn max_above(&self, k: usize) -> u32 {
        let h = &self.s.hunks[k];
        let floor = self.s.neighbors(k).above.unwrap_or(0);
        h.new.start.saturating_sub(1).saturating_sub(floor)
    }

    /// How many lines can be revealed below hunk `k`: up to the next hunk of
    /// the same file, else to the end of the file.
    pub(super) fn max_below(&self, k: usize) -> u32 {
        let h = &self.s.hunks[k];
        match self.s.neighbors(k).below {
            Some(start) => start.saturating_sub(h.new.end),
            None => (self.s.file(&h.path).len() as u32 + 1).saturating_sub(h.new.end),
        }
    }

    pub(super) fn revealed_below(&self, k: usize) -> u32 {
        let h = &self.s.hunks[k];
        self.expand_below
            .get(&h.id)
            .copied()
            .unwrap_or(0)
            .min(self.max_below(k))
    }

    /// `]` reveals `n` more lines below the focused hunk.
    pub(super) fn expand_below_current(&mut self, n: u32) {
        let Some(&k) = self.step_hunks().get(self.hunk_cur) else {
            return;
        };
        let cur = self.revealed_below(k);
        let target = (cur + n).min(self.max_below(k));
        let id = self.s.hunks[k].id.clone();
        if target > cur {
            self.fx
                .reveal
                .insert(id.clone(), (0, (target - cur) as usize, Instant::now()));
        }
        self.expand_below.insert(id, target);
    }

    /// `[` / `\` reveal `n` more lines above the focused hunk; `{` (None)
    /// reveals up to the enclosing function's signature (or everything).
    pub(super) fn expand_current(&mut self, n: Option<u32>) {
        let Some(&k) = self.step_hunks().get(self.hunk_cur) else {
            return;
        };
        let h = &self.s.hunks[k];
        let (id, start) = (h.id.clone(), h.new.start);
        let max = self.max_above(k);
        let cur = self.revealed(k);
        let target = match n {
            Some(n) => (cur + n).min(max),
            None => match self.s.context(k) {
                Some(diff::HunkContext::Scope(row)) => (start - row.func_start).min(max),
                _ => max,
            },
        };
        let target = target.max(cur);
        if target > cur {
            let below = self.fx.reveal.get(&id).map_or(0, |r| r.1);
            self.fx
                .reveal
                .insert(id.clone(), ((target - cur) as usize, below, Instant::now()));
        }
        self.expand.insert(id, target);
        // Lines appear above the cursor: keep the cursor line where it is.
        self.smooth
            .anchor(&self.scroll, (target - cur) as f32 * rows::LINE_H);
    }

    pub(super) fn reset_cursor(&mut self) {
        self.annotation = None;
        self.visual = None;
        self.hunk_cur = 0;
        self.line_cur = 0;
        self.ext_cur = None;
        // The very top, not `scroll_to_item(0)`: that puts the first card's
        // top at the viewport's, under the floating step header (T-118).
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
    }

    /// j/k walk lines inside a hunk, then spill into the neighbouring hunk of the step.
    /// Cursor stops in the step's hunk `i`: its lines, or one for a
    /// collapsed hunk (its header row).
    pub(super) fn stops(&self, i: usize) -> usize {
        self.step_hunks().get(i).map_or(0, |&k| {
            if self.collapsed(k) {
                1
            } else {
                self.s.hunks[k].lines.len()
            }
        })
    }

    /// The revealed context line the cursor stands on, if any.
    pub(super) fn cursor_reveal(&self) -> Option<rows::Reveal> {
        let (step, h, line, r) = self.ext_cur?;
        (step == self.nav.step && h == self.hunk_cur && line == self.line_cur).then_some(r)
    }

    /// The stop the cursor is on now.
    pub(super) fn cursor_stop(&self) -> rows::Stop {
        match self.cursor_reveal() {
            Some(r) => rows::Stop::Rev(r),
            None => rows::Stop::Body(self.line_cur),
        }
    }

    /// Put the cursor on a stop of the step's hunk `h`. A revealed line keeps
    /// `line_cur` on the hunk line next to it, so the rest of the code
    /// still has a sane line.
    pub(super) fn set_stop(&mut self, h: usize, stop: rows::Stop) {
        self.annotation = None;
        self.hunk_cur = h;
        match stop {
            rows::Stop::Body(b) => {
                self.line_cur = b;
                self.ext_cur = None;
            }
            rows::Stop::Rev(r) => {
                let n = self
                    .step_hunks()
                    .get(h)
                    .map_or(0, |&k| self.s.hunks[k].lines.len());
                self.line_cur = match r {
                    rows::Reveal::Above(_) => 0,
                    rows::Reveal::Below(_) => n.saturating_sub(1),
                };
                self.ext_cur = Some((self.nav.step, h, self.line_cur, r));
            }
        }
    }

    /// Whether hunk `k` shows lines it did not change (expanded or the
    /// automatic function context).
    fn shows_context(&self, k: usize) -> bool {
        self.revealed(k) > 0 || self.revealed_below(k) > 0
    }

    /// The cursor's stops in the step's hunk `i`, top to bottom: its lines
    /// and the revealed lines around them (T-168); one for a collapsed hunk.
    pub(super) fn stop_list(&self, i: usize) -> Vec<rows::Stop> {
        let Some(&k) = self.step_hunks().get(i) else {
            return Vec::new();
        };
        if self.collapsed(k) {
            return vec![rows::Stop::Body(0)];
        }
        if !crate::settings::split_view() && !self.shows_context(k) {
            return (0..self.s.hunks[k].lines.len())
                .map(rows::Stop::Body)
                .collect();
        }
        rows::hunk_stops(&self.card_models(self.nav.step), i)
    }

    /// Where the cursor is in `list`.
    fn stop_index(&self, list: &[rows::Stop]) -> usize {
        let here = self.cursor_stop();
        if let Some(i) = list.iter().position(|s| *s == here) {
            return i;
        }
        // Split view: the cursor may be on the other side of a row.
        if let rows::Stop::Body(b) = here
            && crate::settings::split_view()
        {
            let cards = self.card_models(self.nav.step);
            if let Some((_, Some(other))) = rows::split_place(&cards, self.hunk_cur, b)
                && let Some(i) = list.iter().position(|s| *s == rows::Stop::Body(other))
            {
                return i;
            }
        }
        0
    }

    /// j/k: one stop up or down, spilling into the next hunk of the step at
    /// the ends (side by side, one row at a time, T-117).
    pub(super) fn move_cursor(&mut self, d: isize) {
        let walk = self.visual.is_none() && d.unsigned_abs() == 1;
        if walk {
            let ids = self.annotations();
            let current = self
                .annotation
                .as_ref()
                .and_then(|a| ids.iter().position(|id| id == a));
            if d > 0
                && let Some(id) = ids.get(current.map_or(0, |i| i + 1))
            {
                self.annotation = Some(id.clone());
                return;
            }
            if d < 0
                && let Some(i) = current
            {
                self.annotation = i.checked_sub(1).map(|j| ids[j].clone());
                return;
            }
        }
        let before = (self.hunk_cur, self.cursor_stop());
        self.move_line(d);
        if walk && d < 0 && before != (self.hunk_cur, self.cursor_stop()) {
            self.annotation = self.annotations().pop();
        }
    }

    fn move_line(&mut self, d: isize) {
        if self.current_hunk().is_none() {
            return;
        }
        let list = self.stop_list(self.hunk_cur);
        let next = self.stop_index(&list) as isize + d;
        if next >= 0 && (next as usize) < list.len() {
            self.set_stop(self.hunk_cur, list[next as usize]);
            return;
        }
        let n = self.step_hunks().len();
        let to = if next < 0 {
            self.hunk_cur.checked_sub(1)
        } else {
            Some(self.hunk_cur + 1).filter(|&h| h < n)
        };
        let Some(h) = to else {
            return;
        };
        let list = self.stop_list(h);
        let stop = if next < 0 { list.last() } else { list.first() };
        self.set_stop(h, stop.copied().unwrap_or(rows::Stop::Body(0)));
    }

    /// Jump to the first hunk of the neighboring file in review order.
    pub(super) fn go_file(&mut self, forward: bool) {
        let Some(current) = self.current_hunk() else {
            return;
        };
        let path = &current.path;
        let step = self.nav.step;
        let positions = self
            .s
            .steps
            .iter()
            .enumerate()
            .flat_map(|(s, item)| item.hunks.iter().enumerate().map(move |(h, &k)| (s, h, k)));
        let target = if forward {
            positions
                .skip_while(|&(s, h, _)| (s, h) <= (step, self.hunk_cur))
                .find(|&(_, _, k)| self.s.hunks[k].path != *path)
        } else {
            let mut previous = None;
            let mut block = None;
            for (s, h, k) in positions.take_while(|&(s, h, _)| (s, h) <= (step, self.hunk_cur)) {
                if block.is_none_or(|(_, _, from): (usize, usize, usize)| {
                    self.s.hunks[from].path != self.s.hunks[k].path
                }) {
                    previous = block;
                    block = Some((s, h, k));
                }
            }
            previous
        };
        if let Some((next, hunk, _)) = target {
            self.go_step(next as isize - step as isize);
            self.set_stop(hunk, rows::Stop::Body(0));
        }
    }

    /// ← / → in split view: the line on the other side of the cursor row.
    pub(super) fn switch_side(&mut self) {
        if !crate::settings::split_view() {
            return;
        }
        let cards = self.card_models(self.nav.step);
        if let Some((_, Some(other))) = rows::split_place(&cards, self.hunk_cur, self.line_cur) {
            self.annotation = None;
            self.line_cur = other;
        }
    }

    pub(super) fn mark_current_reviewed(&mut self) {
        let Some(id) = self.current_hunk().map(|h| h.id.clone()) else {
            return;
        };
        // Already reviewed: no second collapse (it replayed the M6
        // animation, so the card flashed open and shut).
        let step = self.nav.step;
        let before = self.step_fraction(step);
        if self.approved.insert(id.clone()) {
            let now = Instant::now();
            self.unfolded.remove(&id);
            self.folded.remove(&id);
            self.s.set_approved(&id, true);
            self.fx.collapse.insert(id.clone(), (true, now));
            self.fx.bar_from.insert(step, (before, now));
            let (done, total) = self.step_done(step);
            if done == total && total > 0 {
                self.fx.all_good = Some((step, now));
            }
        }
        let next = self
            .step_hunks()
            .iter()
            .position(|&k| !self.approved.contains(&self.s.hunks[k].id));
        if let Some(i) = next {
            self.annotation = None;
            self.hunk_cur = i;
            self.line_cur = 0;
            self.ext_cur = None;
        }
    }

    /// Share of step `i`'s hunks approved.
    pub(super) fn step_fraction(&self, i: usize) -> f32 {
        let (done, total) = self.step_done(i);
        if total == 0 {
            0.
        } else {
            done as f32 / total as f32
        }
    }

    pub(super) fn total_hunks(&self) -> u64 {
        self.s.hunks.len() as u64
    }

    pub(super) fn progress(&self) -> Progress {
        Progress::new(self.approved.len() as u64, self.total_hunks())
    }

    /// Files of step `i` whose every change is reviewed, and its files.
    pub(super) fn step_files_done(&self, i: usize) -> (u32, u32) {
        let hs = self.s.steps.get(i).map_or(&[][..], |s| s.hunks.as_slice());
        let mut files: Vec<(&str, bool)> = Vec::new();
        for &k in hs {
            let h = &self.s.hunks[k];
            let ok = self.approved.contains(&h.id);
            match files.iter_mut().find(|(p, _)| *p == h.path) {
                Some((_, all)) => *all &= ok,
                None => files.push((&h.path, ok)),
            }
        }
        let done = files.iter().filter(|(_, ok)| *ok).count();
        (done as u32, files.len() as u32)
    }

    /// Lines added and removed in step `i`.
    pub(super) fn step_lines(&self, i: usize) -> (usize, usize) {
        let hs = self.s.steps.get(i).map_or(&[][..], |s| s.hunks.as_slice());
        hs.iter()
            .flat_map(|&k| &self.s.hunks[k].lines)
            .fold((0, 0), |(a, d), l| match l.kind {
                diff::LineKind::Add => (a + 1, d),
                diff::LineKind::Del => (a, d + 1),
                diff::LineKind::Context => (a, d),
            })
    }

    pub(super) fn step_done(&self, i: usize) -> (u32, u32) {
        let hs = self.s.steps.get(i).map_or(&[][..], |s| s.hunks.as_slice());
        let done = hs
            .iter()
            .filter(|&&k| self.approved.contains(&self.s.hunks[k].id))
            .count();
        (done as u32, hs.len() as u32)
    }

    /// Changed lines in approved hunks count as "good"; the rest as unseen.
    /// Changed lines approved, seen on screen (T-041), or not seen yet.
    /// Mark the changed lines now inside the diff viewport as seen (T-041).
    /// Runs when the step, the scroll or the cursor moved since last time.
    /// Returns `true` when it has to wait for layout (ask for another frame).
    pub(super) fn track_seen(&mut self) -> bool {
        if !matches!(
            self.nav.screen,
            Screen::Workspace {
                tab: Tab::Changes,
                ..
            }
        ) {
            return false;
        }
        let offset = f32::from(self.scroll.offset().y);
        let view_h = f32::from(self.scroll.bounds().size.height);
        let sig = (
            self.nav.step,
            offset.round() as i32,
            view_h.round() as i32,
            self.hunk_cur,
        );
        // Wait for a laid-out, settled step: cards still sliding in (M7) or
        // not laid out yet would be counted in the wrong place, and the
        // signature would keep a still screen from ever being counted.
        if self.seen_sig == Some(sig) {
            return false;
        }
        if view_h <= 0. || self.fx.step_enter.is_some() {
            return true;
        }
        let cards = self.card_models(self.nav.step);
        let tops: Vec<Option<f32>> = (0..cards.len()).map(|c| self.card_top(c)).collect();
        if tops.iter().any(Option::is_none) {
            return true;
        }
        self.seen_sig = Some(sig);
        let ks = self.step_hunks().to_vec();
        let open: Vec<bool> = cards
            .iter()
            .map(|c| !(c.hunks.len() == 1 && self.collapsed(ks[c.hunks[0]])))
            .collect();
        let visible = rows::visible_lines(&cards, &tops, &open, -offset, -offset + view_h);
        if std::env::var_os("PINCHLINE_PROFILE").is_some() {
            eprintln!(
                "pinchline: seen pass step={} tops={tops:?} open={open:?} visible={}",
                self.nav.step,
                visible.len()
            );
        }
        self.s.mark_seen(visible.iter().map(|&(i, line)| {
            let h = &self.s.hunks[ks[i]];
            (h.path.as_str(), &h.lines[line])
        }));
        false
    }

    /// The file cards of `step` (T-031): one card per run of hunks of one
    /// file; approved, folded and collapsing hunks stand alone.
    pub(super) fn card_models(&self, step: usize) -> Rc<Vec<rows::CardModel>> {
        self.frame_cards
            .borrow_mut()
            .entry(step)
            .or_insert_with(|| Rc::new(self.build_cards(step)))
            .clone()
    }

    pub(super) fn build_cards(&self, step: usize) -> Vec<rows::CardModel> {
        let ks = self
            .s
            .steps
            .get(step)
            .map_or(&[][..], |st| st.hunks.as_slice());
        let files: Vec<_> = ks
            .iter()
            .map(|&k| self.s.file(&self.s.hunks[k].path))
            .collect();
        let sections: Vec<rows::Section> = ks
            .iter()
            .enumerate()
            .map(|(i, &k)| {
                let h = &self.s.hunks[k];
                let near = self.s.neighbors(k);
                rows::Section {
                    step_i: i,
                    hunk: h,
                    file: &files[i],
                    above: self.revealed(k),
                    below: self.revealed_below(k),
                    max_above: self.max_above(k),
                    max_below: self.max_below(k),
                    prev_in_file: near.above.is_some(),
                    next_in_file: near.below.is_some(),
                    scope_row: match self.s.context(k) {
                        Some(diff::HunkContext::Scope(row)) => Some(row),
                        _ => None,
                    },
                    solo: self.approved.contains(&h.id)
                        || self.fx.collapse.contains_key(&h.id)
                        || self.collapsed(k),
                }
            })
            .collect();
        let mut cards = rows::build(&sections);
        // The diff frame's fixed header shows the first card's (T-120).
        if let Some(first) = cards.first_mut() {
            first.header = false;
        }
        // Comments (held ones and GitHub's) and the open composer hang
        // under their lines (T-080), each thread a card of its own.
        let local: HashMap<usize, usize> = ks.iter().enumerate().map(|(i, &k)| (k, i)).collect();
        let width = f32::from(self.scroll.bounds().size.width);
        // Several on one line show the latest, the earlier ones a click away
        // (UI review 2026-12-16, option A): eight comments pushed the next
        // line off the screen.
        let mut lines: Vec<(usize, usize, Vec<rows::CommentCard>)> = Vec::new();
        for (k, line, card) in self.comment_cards() {
            if !local.contains_key(&k) || self.hidden_comments.contains(&card.key) {
                continue;
            }
            match lines.iter_mut().find(|l| (l.0, l.1) == (k, line)) {
                Some(l) => l.2.push(card),
                None => lines.push((k, line, vec![card])),
            }
        }
        for (k, line, mut here) in lines {
            let i = local[&k];
            // Oldest first: GitHub's threads as they were opened, then the
            // ones you are holding.
            here.sort_by_key(|c| c.key.starts_with("draft"));
            if here.len() > 1 {
                let key = rows::earlier_key(k, line);
                let open = self.expanded_comments.contains(&key);
                let count = here.len() - 1;
                if !open {
                    here.drain(..count);
                }
                rows::insert_under(
                    &mut cards,
                    i,
                    line,
                    rows::Row::Earlier {
                        hunk: i,
                        body: line,
                        key,
                        count,
                        open,
                        narrow: width < NOTE_NARROW,
                    },
                );
            }
            for card in here {
                self.insert_comment(&mut cards, i, line, card, width);
            }
        }
        for (idx, n) in self
            .s
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| crate::settings::ai_notes() && !self.notes_hidden && !n.hidden)
        {
            if let Some((k, line)) = self.s.note_pos(n)
                && let Some(&i) = local.get(&k)
            {
                let needed = rows::note_md_lines(&n.text, width);
                let lines = rows::shown_lines(needed, self.expanded_notes.contains(&idx));
                rows::insert_under(
                    &mut cards,
                    i,
                    line,
                    rows::Row::Note {
                        hunk: i,
                        body: line,
                        idx,
                        tag: n.tag.clone(),
                        text: n.text.clone(),
                        lines,
                        long: rows::note_overflows(&n.text, width),
                        // Hide + Show more + Hide notes, each with its key.
                        narrow: width < NOTE_NARROW,
                    },
                );
            }
        }
        if let Some((s, i, line)) = self.composer_at
            && s == step
        {
            rows::insert_under(
                &mut cards,
                i,
                line,
                rows::Row::Composer {
                    hunk: i,
                    body: line,
                    h: self.composer_height(),
                },
            );
        }
        // T-106: old and new side by side.
        if crate::settings::split_view() {
            let width = f32::from(self.scroll.bounds().size.width);
            let cols = diffview::split_cols(width);
            // A new or deleted file has one side only: split, half the
            // view stayed blank. It stays unified (UI review 2026-12-15, L).
            for card in &mut cards {
                let one_side = matches!(
                    card.status,
                    diff::FileStatus::Added | diff::FileStatus::Deleted
                );
                if !one_side {
                    rows::split(std::slice::from_mut(card), cols);
                } else if crate::settings::wrap_lines() {
                    rows::wrap_lines(std::slice::from_mut(card), diffview::unified_cols(width));
                }
            }
        } else if crate::settings::wrap_lines() {
            let cols = diffview::unified_cols(f32::from(self.scroll.bounds().size.width));
            rows::wrap_lines(&mut cards, cols);
        }
        cards
    }

    /// One comment card under line `line` of the step's hunk `i`, `width`
    /// px wide: as many text lines as it needs, folded or whole.
    fn insert_comment(
        &self,
        cards: &mut [rows::CardModel],
        i: usize,
        line: usize,
        mut card: rows::CommentCard,
        width: f32,
    ) {
        // As many lines as the text needs: one for a short comment, two
        // folded, all of it expanded.
        let needed = rows::note_md_lines(&card.text, width);
        // A suggested change opens in full: its diff is the point (T-224);
        // "Show less" folds it like any other card.
        // A resolved thread folds to one line (T-225).
        let resolved = card.thread.as_ref().is_some_and(|t| t.resolved);
        let expanded = self.expanded_comments.contains(&card.key)
            != (card.text.contains("```suggestion") && !resolved);
        // A resolved thread shows its header only (UI review, I).
        let lines = if resolved && !expanded {
            0
        } else {
            rows::shown_lines(needed, expanded)
        };
        if lines == 0 {
            card.replies.clear();
        }
        for reply in &mut card.replies {
            reply.lines =
                rows::shown_lines(rows::note_md_lines(&reply.text, width - 28.), expanded);
        }
        rows::insert_under(
            cards,
            i,
            line,
            rows::Row::Comment {
                hunk: i,
                body: line,
                long: rows::note_overflows(&card.text, width)
                    || resolved
                    || card
                        .replies
                        .iter()
                        .any(|r| rows::note_overflows(&r.text, width - 28.)),
                narrow: width < NOTE_NARROW,
                expanded,
                card,
                lines,
            },
        );
    }

    /// How far the code can scroll sideways: the longest line less the room
    /// for text (T-124). Nothing when lines wrap, or in split view.
    pub(super) fn max_hscroll(&self, step: usize) -> f32 {
        if crate::settings::wrap_lines() || crate::settings::split_view() {
            return 0.;
        }
        let longest = self
            .card_models(step)
            .iter()
            .flat_map(|c| &c.rows)
            .filter_map(|r| match r {
                rows::Row::Line { line, .. } => Some(
                    line.text
                        .chars()
                        .map(|c| if c == '\t' { 4 } else { 1 })
                        .sum::<usize>(),
                ),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        let char_w = f32::from(diffview::code_px()) * 0.6;
        let room = diffview::unified_cols(f32::from(self.scroll.bounds().size.width)) as f32;
        ((longest as f32 - room + 2.) * char_w).max(0.)
    }

    /// Scroll the code sideways by `dx` px, within the lines' width.
    pub(super) fn scroll_code_x(&self, dx: f32) {
        let max = self.max_hscroll(self.nav.step);
        self.hscroll.set((self.hscroll.get() + dx).clamp(0., max));
    }

    /// An approved hunk stays folded unless opened with `space`; any other
    /// is folded only after `space`.
    pub(super) fn collapsed(&self, k: usize) -> bool {
        let id = &self.s.hunks[k].id;
        (self.approved.contains(id) && !self.unfolded.contains(id)) || self.folded.contains(id)
    }

    /// Open a folded change (a jump to a note or a comment lands in it).
    pub(super) fn unfold(&mut self, id: HunkId) {
        self.folded.remove(&id);
        self.unfolded.insert(id);
    }

    /// The file cards of `step`; `cur` is the focused hunk (None while the
    /// step is leaving), `enter` the M7 entry progress.
    pub(super) fn step_cards(
        &self,
        step: usize,
        cur: Option<usize>,
        enter: f32,
        now: Instant,
    ) -> StepCards {
        let t = &self.theme;
        let ks = self
            .s
            .steps
            .get(step)
            .map_or(&[][..], |st| st.hunks.as_slice());
        let cur_i = cur.unwrap_or(usize::MAX);
        let agent = agent_name();
        let states: Vec<diffview::HunkState> = ks
            .iter()
            .enumerate()
            .map(|(i, &k)| {
                let h = &self.s.hunks[k];
                let (above_new, below_new, reveal_p) = match self.fx.reveal.get(&h.id) {
                    Some(&(a, b, start)) => (a, b, eased(start, motion::dur::CONTENT, now)),
                    None => (0, 0, 1.),
                };
                diffview::HunkState {
                    k,
                    new_since: self.is_new_since(&h.id),
                    approved: self.approved.contains(&h.id),
                    category: self.s.category(k),
                    collapsed: self.collapsed(k),
                    focus_mix: match self.fx.focus {
                        Some((prev, start)) => {
                            let p = eased(start, motion::dur::MICRO, now);
                            if i == cur_i {
                                p
                            } else if i == prev {
                                1. - p
                            } else {
                                0.
                            }
                        }
                        None => f32::from(u8::from(i == cur_i)),
                    },
                    above_new,
                    below_new,
                    reveal_p,
                    body: self.fx.collapse.get(&h.id).map(|&(approving, start)| {
                        let p = eased(start, COLLAPSE, now);
                        if approving { 1. - p } else { p }
                    }),
                }
            })
            .collect();
        let cx = diffview::Ctx {
            s: &self.s,
            hunks: &states,
            cursor: cur.map(|h| {
                // On a revealed line the arrow is on that row, not on a hunk line.
                (
                    h,
                    if self.cursor_reveal().is_some() {
                        usize::MAX
                    } else {
                        self.line_cur
                    },
                )
            }),
            cursor_reveal: cur.zip(self.cursor_reveal()),
            selection: self
                .visual
                .filter(|_| cur.is_some())
                .map(|a| (a, (self.hunk_cur, self.line_cur)))
                // The lines a comment on several lines covers stay marked
                // while it is written (T-224).
                .or_else(|| {
                    let (s, i, line) = self.composer_at?;
                    let from = self.composer_from?;
                    (s == step).then_some(((i, from), (i, line)))
                }),
            search: self.search().filter(|s| !s.query.is_empty()).map(|s| {
                let current = s.at.and_then(|i| self.search_hits().get(i).cloned());
                diffview::SearchMark {
                    query: &s.query,
                    current: current.map(|h| (self.s.steps[h.step].hunks[h.hunk], h.line, h.range)),
                }
            }),
            composer: self
                .comment_field
                .as_ref()
                .map(|field| diffview::ComposerUi {
                    field,
                    suggest: self
                        .suggesting
                        .then_some(self.suggest_field.as_ref())
                        .flatten()
                        .map(|f| (f, self.suggest_label(), self.suggest_rows)),
                    busy: self.suggest_busy,
                    ai: self.agent_available(),
                }),
            hscroll: self.hscroll.get().min(self.max_hscroll(step)),
            code_cols: diffview::unified_cols(f32::from(self.scroll.bounds().size.width)),
            agent: &agent,
            on_note: self.note_handler.clone(),
            on_comment: self.comment_handler.clone(),
            annotation: self.annotation.as_deref(),
            hidden: {
                let mut marks = HashMap::<_, Vec<_>>::new();
                for (k, line, c) in self.comment_cards() {
                    if self.hidden_comments.contains(&c.key) {
                        marks
                            .entry((k, line))
                            .or_default()
                            .push(diffview::Hidden::Comment(c.key));
                    }
                }
                if !self.notes_hidden {
                    for (i, ..) in self.hidden_notes_in_order() {
                        let n = &self.s.notes[i];
                        if let Some(pos) = self.s.note_pos(n) {
                            marks
                                .entry(pos)
                                .or_default()
                                .push(diffview::Hidden::Note(i, n.tag.clone()));
                        }
                    }
                }
                marks
            },
            avatar: Some(&|login, size| self.user_avatar(login, size)),
            on_row: self.row_handler.clone(),
            typing: self.composing.is_some(),
            note_body: Some(&|text, full| self.note_markdown(text, full)),
            note_keys: diffview::NoteKeys {
                reply: self.kl(KeyAction::Refresh),
                hide: self.kl(KeyAction::NoteDismiss),
                expand: self.kl(KeyAction::ToggleNoteText),
                resolve: self.kl(KeyAction::ResolveThread),
            },
            // Closing plays the opening backwards (T-116: `1 - eased`
            // dropped fast first and felt abrupt).
            composer_open: match (self.fx.composer_in, self.fx.composer_out) {
                (_, Some(_)) if motion::reduced_motion() => 0.,
                (_, Some(s)) => {
                    let t = (now.saturating_duration_since(s).as_secs_f32()
                        / motion::dur::CONTENT.as_secs_f32())
                    .clamp(0., 1.);
                    motion::ease_out_quint(1. - t)
                }
                (Some(s), _) => eased(s, motion::dur::CONTENT, now),
                _ => 1.,
            },
        };
        let cards = self.card_models(step);
        // Only the rows near the viewport are built (T-092): the current
        // step scrolls, a leaving one is pinned at the top.
        let scrolling = cur.is_some();
        let (view_top, view_h) = if scrolling {
            (
                -f32::from(self.scroll.offset().y),
                f32::from(self.scroll.bounds().size.height),
            )
        } else {
            (0., 0.)
        };
        // Not laid out yet: assume a tall window.
        // A frame that fitted its short content reports a small viewport: rows
        // must still be drawn for the frame that grows back (T-125).
        let view_h = view_h.max(1600.);
        let margin = view_h;
        let mut model_top = 0.;
        let windows: Vec<std::ops::Range<f32>> = cards
            .iter()
            .enumerate()
            .map(|(c, card)| {
                let top = scrolling
                    .then(|| self.card_top(c))
                    .flatten()
                    .unwrap_or(model_top);
                model_top = top + card.header_h() + card.body_height();
                let body_top = top + card.header_h();
                (view_top - margin - body_top)..(view_top + view_h + margin - body_top)
            })
            .collect();
        // How bright a card is depends on its status and on whether it is
        // selected, never on where the cursor is (T-130): an approved, folded
        // row is grey until selected; everything else is bright.
        let status_dim = |card: &rows::CardModel| -> f32 {
            let Some(h) = (card.hunks.len() == 1)
                .then(|| states.get(card.hunks[0]))
                .flatten()
            else {
                return 1.;
            };
            if h.approved && h.collapsed {
                motion::lerp(APPROVED_DIM, 1., h.focus_mix)
            } else {
                1.
            }
        };
        // The frame's fixed header names the file at the top of the view:
        // the last one whose own header has scrolled out of sight (T-120).
        let top_card = if scrolling {
            (1..cards.len())
                .rev()
                .find(|&c| {
                    self.card_top(c)
                        .is_some_and(|y| y + cards[c].header_h() <= view_top + 0.5)
                })
                .unwrap_or(0)
        } else {
            0
        };
        let head = cards
            .get(top_card)
            .map(|card| diffview::header(t, card, &cx).opacity(enter * status_dim(card)));
        // A folded row outlines itself (T-124); the frame around the table
        // must not outline too, or the two borders overlap (T-129).
        let focus = cards.get(top_card).map_or(0., |card| {
            if card.hunks.len() == 1
                && states
                    .get(card.hunks[0])
                    .is_some_and(|h| h.collapsed && h.body.is_none())
            {
                return 0.;
            }
            card.hunks
                .iter()
                .filter_map(|&i| cx.hunks.get(i))
                .map(|h| h.focus_mix)
                .fold(0., f32::max)
        });
        let height = cards
            .iter()
            .map(|card| diffview::card_height(card, &states))
            .sum();
        let cards = cards
            .iter()
            .enumerate()
            .map(|(c, card)| {
                let dim = status_dim(card);
                div()
                    .relative()
                    .top(px((1. - enter) * 48.))
                    .opacity(enter * dim)
                    .child(diffview::file_card(t, card, &cx, windows[c].clone()))
            })
            .collect();
        StepCards {
            cards,
            head,
            focus,
            height,
        }
    }

    /// How wide the average character of a note's text is in the font in use,
    /// so the layout knows whether a note fits its two folded lines.
    fn measure_note_font(cx: &mut Context<Self>) {
        const SAMPLE: &str = "The quick brown fox jumps over the lazy dog, and checks that the \
                              change handles an empty list before it reads the first item.";
        let ts = cx.text_system();
        let family = crate::settings::ui_font().unwrap_or_else(|| ".SystemUIFont".into());
        let id = ts.resolve_font(&gpui::font(family));
        let size = crate::components::fs(13.);
        let width: f32 = SAMPLE
            .chars()
            .filter_map(|c| ts.advance(id, size, c).ok())
            .map(|a| f32::from(a.width))
            .sum();
        rows::set_body_em(width / SAMPLE.chars().count() as f32);
    }

    /// "AI Summary" beside Unified / Split while the sidebar, which has its
    /// own row for it, is folded or hidden (UI review 2026-12-16: the rail's
    /// icon and `d` went unnoticed). The same action as `d`.
    fn summary_button(&self) -> impl IntoElement {
        let t = &self.theme;
        let open = self.summary_open;
        let key = self.kl(KeyAction::ReadDescription);
        div()
            .id("summary-button")
            .flex_none()
            .h(px(24.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(crate::settings::rr(6.)))
            .border_1()
            .border_color(rgba(t.colors.hairline_strong))
            .bg(rgba(if open {
                t.colors.glass_hover
            } else {
                t.colors.glass_subtle
            }))
            .text_size(crate::components::fs(12.))
            .text_color(rgb(t.colors.ink))
            .cursor_pointer()
            .hover(|d| d.bg(rgba(t.colors.glass_hover)))
            .tooltip(components::tooltip(
                t,
                if open {
                    "Close the AI summary"
                } else {
                    "Open the AI summary, the notes and the description"
                },
                Some(&key),
            ))
            .child(components::icon(Icon::Sparkles, 13., t.colors.brand))
            .child("AI Summary")
            .child(components::keycap(t, key))
            .on_click(|_, w, cx| crate::chrome::send(w, Box::new(ReadDescriptionAct), cx))
    }

    /// Unified / Split as two buttons, like Zed's diff toolbar: the mouse
    /// way to what `s` does (user, 2026-12-07).
    fn view_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        let split = crate::settings::split_view();
        let segment = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .px(px(8.))
                .py(px(2.))
                .rounded(px(crate::settings::rr(5.)))
                .text_size(crate::components::fs(12.))
                .when(on, |d| {
                    d.bg(rgba(t.colors.glass_hover))
                        .text_color(rgb(t.colors.ink))
                })
                .when(!on, |d| {
                    d.text_color(rgb(t.colors.muted))
                        .cursor_pointer()
                        .hover(|d| d.text_color(rgb(t.colors.ink)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.dispatch(KeyAction::ToggleSplit, cx);
                        }))
                })
                .child(label)
        };
        div().flex().flex_none().items_center().gap(px(6.)).child(
            div()
                .flex()
                .items_center()
                .p(px(2.))
                .gap(px(2.))
                .rounded(px(crate::settings::rr(7.)))
                .border_1()
                .border_color(rgba(t.colors.hairline_strong))
                .child(segment("view-unified", "Unified", !split))
                .child(segment("view-split", "Split", split)),
        )
    }

    pub(super) fn render_changes(&self, step: usize, cx: &mut Context<Self>) -> gpui::Div {
        Self::measure_note_font(cx);
        let t = &self.theme;
        let now = Instant::now();
        // M7: the step's content rises and fades in after a short beat.
        let enter = self.fx.step_enter.map_or(1., |start| {
            let since = now.saturating_duration_since(start);
            if since < STEP_ENTER_DELAY {
                0.
            } else {
                eased(start + STEP_ENTER_DELAY, STEP_ENTER, now)
            }
        });
        let header_in = self
            .fx
            .step_enter
            .map_or(1., |start| eased(start, motion::dur::MICRO, now));
        let Some(st) = self.s.steps.get(step) else {
            return self
                .card()
                .p_4()
                .child("Nothing to review — the diff is empty.");
        };
        let cards = self.step_cards(step, Some(self.hunk_cur), enter, now);
        // M7: the previous step's cards fade out over the new ones.
        let leaving = self.fx.step_exit.and_then(|(prev, start)| {
            let p = eased(start, STEP_ENTER_DELAY, now);
            (p < 1.).then_some((prev, 1. - p))
        });
        let (_, next_in) = match self.fx.all_good {
            Some((s, start)) if s == step => (
                eased(start, motion::dur::CONTENT, now),
                eased_after(start, NEXT_STEP_DELAY, motion::dur::CONTENT, now),
            ),
            _ => (1., 1.),
        };
        let StepCards {
            cards,
            head,
            focus,
            height: content_h,
        } = cards;
        // T-128: the frame is as tall as its code, up to the window (flex
        // basis auto, may shrink): the layout alone decides, nothing is
        // measured. T-124 measured last frame's viewport to decide, and that
        // feedback loop flickered. Only the bottom edge's *style* depends on
        // the size, and only roughly: short code gets a closed, rounded frame.
        let fit = leaving.is_none() && content_h < 520.;
        // T-120: one fixed frame under the step header. Its top row names
        // the file at the top of the view; only the code below it scrolls,
        // so nothing shows through the frame's rounded corners.
        let frame_border = diffview::mix_rgba(
            t.colors.hairline_strong,
            components::with_alpha(t.colors.accent_border, 0xff),
            focus,
        );
        // The keys and the Ask button sit in the frame's own footer, under
        // the code, not over it (UI review 2026-12-15, B).
        let footer = self.diff_footer(cx);
        let has_footer = footer.is_some();
        let mut pill = self.bottom_pill(now);
        let status = if !self.toast_error {
            pill.take().map(|(p, _)| p)
        } else {
            None
        };
        let (inner_pill, outer_pill) = match pill {
            Some(p) if has_footer => (Some(p), None),
            p => (None, p),
        };
        let root = div().relative().flex().flex_col().size_full().min_w_0();
        root
            // T-120: the step header sits above the diff frame; nothing
            // scrolls under it any more.
            // No box around it: it sits on the panel above the diff.
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .overflow_hidden()
                    .px(px(16.))
                    .py(px(8.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .h(px(32.))
                                    .child({
                                        // The step's changed lines, green and
                                        // red as in the diff (user, 2026-12-07).
                                        let (added, deleted) = self.step_lines(step);
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.))
                                            .text_size(crate::components::fs(12.))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .child(div().text_color(rgb(t.colors.brand)).child(
                                                format!(
                                                    "Step {} of {}",
                                                    step + 1,
                                                    self.nav.total_steps
                                                ),
                                            ))
                                            .child(
                                                div().text_color(rgb(t.diff.add_rail)).child(
                                                    format!("+{}", queue::count(added as u64)),
                                                ),
                                            )
                                            .child(div().text_color(rgb(t.diff.del_rail)).child(
                                                format!("−{}", queue::count(deleted as u64)),
                                            ))
                                    })
                                    .children(status)
                                    .child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .when(!self.sidebar_shown(), |d| {
                                                d.child(self.summary_button())
                                            })
                                            .child(self.view_switch(cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(crate::components::fs(19.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .opacity(header_in)
                                    .child(step_title(&st.title)),
                            )
                            .child({
                                // Two lines, and "more" for the rest: a long
                                // one took 40 % of a short window before any
                                // code (UI review 2026-12-15, K). The fallback
                                // plan's sentence says nothing new: hidden.
                                let cols = (f32::from(self.scroll.bounds().size.width) - 32.)
                                    / (f32::from(crate::components::fs(16.)) * 0.6);
                                let long = st.instruction.chars().count() as f32
                                    > cols.max(20.) * 2.
                                    || st.instruction.trim().lines().count() > 2;
                                let open = self.step_text_open || !long;
                                div()
                                    .when(
                                        self.in_composer()
                                            || is_fallback_instruction(&st.instruction),
                                        |d| d.h_0().overflow_hidden(),
                                    )
                                    .flex()
                                    .flex_col()
                                    .items_start()
                                    .gap(px(2.))
                                    .pt(px(3.))
                                    .opacity(header_in)
                                    .child(
                                        div()
                                            .id("step-instruction")
                                            .w_full()
                                            .text_size(crate::components::fs(16.))
                                            .line_height(crate::components::fs(23.))
                                            .text_color(rgb(t.colors.muted))
                                            .when(!open, |d| {
                                                d.max_h(crate::components::fs(46.))
                                                    .overflow_hidden()
                                            })
                                            .when(open, |d| {
                                                d.max_h(px((self.win_h * 0.3).max(23. * 4. + 2.)))
                                                    .overflow_y_scroll()
                                            })
                                            // The agent writes Markdown: code
                                            // spans, bold, lists (T-132).
                                            .child(self.render_markdown(&markdown::parse(
                                                &st.instruction,
                                            ))),
                                    )
                                    .when(long, |d| {
                                        d.child(
                                            div()
                                                .id("step-text-more")
                                                .cursor_pointer()
                                                .text_size(crate::components::fs(13.))
                                                .text_color(rgb(t.colors.brand))
                                                .hover(|d| d.text_color(rgb(t.colors.ink)))
                                                .child(if self.step_text_open {
                                                    "less"
                                                } else {
                                                    "more"
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.step_text_open = !this.step_text_open;
                                                    cx.notify();
                                                })),
                                        )
                                    })
                            }),
                    ),
            )
            .child(div().h(px(CARD_GAP)).flex_none())
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_initial()
                            .when(fit, |d| {
                                d.rounded_b(px(crate::settings::rr(scale::RADIUS_2XL)))
                            })
                            .min_h_0()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .rounded_t(px(crate::settings::rr(scale::RADIUS_2XL)))
                            .border_1()
                            .when(!fit && !has_footer, |d| d.border_b_0())
                            .when(has_footer, |d| {
                                d.rounded_b(px(crate::settings::rr(scale::RADIUS_2XL)))
                            })
                            .border_color(rgba(frame_border))
                            .bg(rgba(t.colors.card))
                            .children(head)
                            .child(
                                div()
                                    .relative()
                                    .flex_initial()
                                    .min_h_0()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .id("diff")
                                            .track_scroll(&self.scroll)
                                            // A sideways swipe scrolls the code (T-124).
                                            .on_scroll(cx.listener(
                                                |this, ev: &gpui::ScrollEvent, _, cx| {
                                                    let d = ev.delta.pixel_delta(px(20.));
                                                    if f32::from(d.x).abs() > f32::from(d.y).abs() {
                                                        this.scroll_code_x(-f32::from(d.x));
                                                        cx.notify();
                                                    }
                                                },
                                            ))
                                            .flex_initial()
                                            // Without this a flex child grows to its content and never scrolls.
                                            .min_h_0()
                                            .min_w_0()
                                            .overflow_y_scroll()
                                            .flex()
                                            .flex_col()
                                            .children(cards)
                                            // Every change reviewed: a summary and the way on (T-171).
                                            .when_some(
                                                self.render_step_done(step, next_in, cx),
                                                |d, s| d.child(s),
                                            )
                                            // Room under the last card for the floating bars
                                            // (T-167); a frame that fits its content is
                                            // short and clear of them.
                                            .when(!fit, |d| {
                                                d.child(
                                                    div()
                                                        .h(px(if has_footer { 24. } else { 64. }))
                                                        .flex_none(),
                                                )
                                            }),
                                    )
                                    .when_some(leaving, |d, (prev, alpha)| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .left_0()
                                                .size_full()
                                                .overflow_hidden()
                                                .flex()
                                                .flex_col()
                                                .opacity(alpha)
                                                .children(
                                                    self.step_cards(prev, None, 1., now).cards,
                                                ),
                                        )
                                    })
                                    // With the key bar docked, toasts float just
                                    // above it, over the code: from the column's
                                    // foot they covered it when the code was short.
                                    .when_some(inner_pill, |d, (pill, left)| {
                                        d.child(place_pill(pill, left, 10.))
                                    }),
                            )
                            .children(footer),
                    )
                    .when_some(outer_pill, |d, (pill, left)| {
                        d.child(place_pill(pill, left, 16.))
                    }),
            )
    }

    /// The diff frame's footer: the keys the diff answers to, as they are
    /// bound now (T-136), on the left, as many as fit; "Ask" on the right.
    /// While a comment is being written, the composer's keys instead.
    fn diff_footer(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let t = &self.theme;
        if !self.in_composer() && self.visual.is_none() && self.search().is_some() {
            return self
                .search_bar(cx)
                .map(|d| d.flex_none().h(px(FOOTER_H)).overflow_hidden());
        }
        let keys = self.key_bar_shown() || self.visual.is_some();
        let ask = !(self.s.pr.is_some() && self.progress().is_complete() && self.win_w < 720.)
            && self.agent_available()
            && !self.ask_open
            && self.fx.ask_dock.is_none()
            && !self.in_composer()
            && self.visual.is_none();
        if !keys && !ask {
            return None;
        }
        let k = |a: KeyAction| self.keymap.label(a);
        // About 7.5 px a character at 13 px, the keycap's padding and the gap.
        let cost = |cap: &str, label: &str| {
            (cap.chars().count() + label.chars().count()) as f32 * 7.5 + 34.
        };
        let width = f32::from(self.scroll.bounds().size.width).min(self.win_w - 90.);
        let compact = width < 720.;
        let mut room = width
            - 32.
            - if !ask {
                0.
            } else if compact {
                124.
            } else {
                160.
            };
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .min_w_0()
            .overflow_hidden();
        if self.visual.is_some() {
            let p = self
                .fx
                .visual_in
                .map_or(1., |s| eased(s, motion::dur::MICRO, Instant::now()));
            row = row
                .opacity(p)
                .child(self.key_btn(
                    "range-comment",
                    &k(KeyAction::Comment),
                    "comment",
                    KeyAction::Comment,
                    cx,
                ))
                .child(self.key_btn(
                    "range-suggest",
                    &k(KeyAction::SuggestChange),
                    "suggest",
                    KeyAction::SuggestChange,
                    cx,
                ))
                .child(
                    self.act_btn("visual-copy", &k(KeyAction::Yank), "copy", || {
                        Box::new(VisualYankAct)
                    }),
                )
                .child(self.act_btn("visual-esc", "esc", "cancel", || Box::new(VisualEscAct)));
        } else if self.in_composer() && self.suggest_busy {
            row = row.child(self.act_btn("dock-stop", "esc", "stop suggestion", || {
                Box::new(CancelAct)
            }));
        } else if keys && self.in_composer() {
            row = row
                .child(self.act_btn("dock-add", "⌘↵", "add to review", || {
                    Box::new(diffview::AddToReview)
                }))
                .when(self.s.pr.is_some(), |d| {
                    d.child(self.act_btn("dock-now", "⌥⌘↵", "post now", || {
                        Box::new(diffview::CommentNow)
                    }))
                })
                .when(width >= 600. && !self.suggesting, |d| {
                    d.child(self.act_btn("dock-suggest", "^G", "suggest", || {
                        Box::new(diffview::SuggestChange)
                    }))
                })
                .when(width >= 750. && self.agent_available(), |d| {
                    d.child(self.act_btn("dock-ai", "^⇧G", "suggest with AI", || {
                        Box::new(diffview::SuggestWithAi)
                    }))
                })
                .child(self.act_btn("dock-cancel", "esc", "cancel", || {
                    Box::new(diffview::CancelComment)
                }));
        } else if keys {
            let id = self.current_hunk().map(|h| h.id.clone());
            let approved = id.as_ref().is_some_and(|i| self.approved.contains(i));
            // Reviewed changes fold by themselves unless opened again.
            let folded = id.as_ref().is_some_and(|i| {
                if approved {
                    !self.unfolded.contains(i)
                } else {
                    self.folded.contains(i)
                }
            });
            let help = (
                k(KeyAction::Help),
                if compact { "keys" } else { "all keys" },
            );
            let finish = self.s.pr.is_some() && self.progress().is_complete();
            let mut items: Vec<(String, &'static str, &'static str, Option<KeyAction>)> = vec![
                // The keys of the change under the cursor: the file's header
                // has no buttons any more (user, 2026-12-15).
                if approved {
                    (
                        k(KeyAction::UndoApprove),
                        "not reviewed",
                        "bar-undo",
                        Some(KeyAction::UndoApprove),
                    )
                } else {
                    (
                        k(KeyAction::Approve),
                        "reviewed",
                        "bar-approve",
                        Some(KeyAction::Approve),
                    )
                },
                (
                    k(KeyAction::Comment),
                    "comment",
                    "bar-comment",
                    Some(KeyAction::Comment),
                ),
                if finish {
                    (
                        k(KeyAction::VerdictTab),
                        "finish review",
                        "bar-finish",
                        Some(KeyAction::VerdictTab),
                    )
                } else {
                    (
                        k(KeyAction::NextStep),
                        "next unreviewed",
                        "bar-next-step",
                        Some(KeyAction::NextStep),
                    )
                },
                (
                    k(KeyAction::ToggleFold),
                    if folded { "expand" } else { "fold" },
                    "bar-fold",
                    Some(KeyAction::ToggleFold),
                ),
                (
                    format!("{} {}", k(KeyAction::MoveDown), k(KeyAction::MoveUp)),
                    "move",
                    "bar-move",
                    None,
                ),
            ];
            if self.step_has_notes() {
                items.push((
                    k(KeyAction::ToggleNotes),
                    if self.notes_hidden {
                        "show notes"
                    } else {
                        "hide notes"
                    },
                    "bar-notes",
                    Some(KeyAction::ToggleNotes),
                ));
            }
            if !finish && self.next_unreviewed_step(self.nav.step).is_none() {
                items.retain(|(_, _, _, a)| *a != Some(KeyAction::NextStep));
            }
            if finish {
                items.swap(0, 2);
            }
            for (cap, label, id, action) in items {
                if room
                    < cost(&cap, label)
                        + if id == "bar-approve"
                            || id == "bar-undo"
                            || id == "bar-comment"
                            || id == "bar-finish"
                        {
                            0.
                        } else {
                            cost(&help.0, help.1)
                        }
                {
                    break;
                }
                room -= cost(&cap, label);
                row = match action {
                    Some(a) => row.child(self.key_btn(id, &cap, label, a, cx)),
                    None => row.child(self.hint(&cap, label)),
                };
            }
            if room >= cost(&help.0, help.1) {
                row = row.child(self.key_btn("bar-keys", &help.0, help.1, KeyAction::Help, cx));
            }
        }
        Some(
            div()
                .flex_none()
                .h(px(FOOTER_H))
                .px(px(12.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .border_t_1()
                .border_color(rgba(t.colors.hairline))
                .text_size(crate::components::fs(13.))
                .child(row)
                .when(ask, |d| {
                    d.child(
                        div()
                            .relative()
                            .flex_none()
                            .child(crate::transitions::probe(&self.pill_spot))
                            .id("ask-pill")
                            .cursor_pointer()
                            // A button, not a hint: asking is the app's core
                            // (user, 2026-12-15: "could be a little bigger").
                            .h(px(32.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded(px(crate::settings::rr(8.)))
                            .border_1()
                            .border_color(rgba(components::with_alpha(t.colors.brand, 0x59)))
                            .bg(rgba(components::with_alpha(t.colors.brand, 0x1f)))
                            .hover(|s| s.bg(rgba(components::with_alpha(t.colors.brand, 0x33))))
                            .text_size(crate::components::fs(14.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(t.colors.ink))
                            .child(components::agent_icon(t, &agent_name(), 16.))
                            .child(if compact {
                                "Ask".into()
                            } else {
                                format!("Ask {}", agent_name())
                            })
                            .child(components::keycap(t, k(KeyAction::AskAgent)))
                            .on_click(|_, w, cx| crate::chrome::send(w, Box::new(OpenAsk), cx)),
                    )
                }),
        )
    }

    /// The shared status or error overlay.
    pub(super) fn bottom_pill(&self, now: Instant) -> Option<(gpui::Div, bool)> {
        self.center_pill(now).map(|p| (p, false))
    }

    fn center_pill(&self, now: Instant) -> Option<gpui::Div> {
        let t = &self.theme;
        let bar = || {
            components::glass_bar(t)
                .py(px(6.))
                .text_size(crate::components::fs(15.))
        };
        let (text, at) = self.toast.as_ref()?;
        let (icon, color, up) = if self.toast_error {
            (Icon::X, t.colors.deletion, TOAST_ERROR)
        } else {
            (Icon::Check, t.colors.success, TOAST)
        };
        let since = now.saturating_duration_since(*at);
        // In: 140 ms rise and fade. Out: the last 150 ms fade (T-127).
        let enter = eased(*at, motion::dur::MICRO, now);
        let left = up.saturating_sub(since);
        let exit = if motion::reduced_motion() {
            1.
        } else {
            (left.as_secs_f32() / 0.15).min(1.)
        };
        (since < up).then(|| {
            let shown = |d: gpui::Div| {
                d.relative()
                    .top(px(6. * (1. - enter)))
                    .opacity(enter * exit)
                    .max_w(px(720.))
                    // It may shrink below its text's width: the text wraps.
                    .min_w_0()
            };
            if !self.toast_error {
                return shown(bar())
                    .child(components::icon(icon, 15., color))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(text.clone()),
                    );
            }
            // An error is a small card like the AI notes (user, 2026-12-13):
            // what failed in a few words, the reason under it, and Copy. A
            // long reason scrolls.
            let (title, reason) = error_parts(text);
            let copy = text.clone();
            shown(components::glass_bar(t))
                .max_w(px(560.))
                .flex_col()
                .items_start()
                .gap(px(6.))
                .px(px(14.))
                .pt(px(10.))
                .pb(px(12.))
                .rounded(px(crate::settings::rr(12.)))
                .text_size(crate::components::fs(14.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .min_w_0()
                        .child(components::icon(icon, 14., color))
                        .child(
                            div()
                                .min_w_0()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(t.colors.ink))
                                .child(title.to_string()),
                        ),
                )
                .when_some(reason, |card, reason| {
                    card.child(
                        div()
                            .id("toast-error-text")
                            .max_h(px(110.))
                            .overflow_y_scroll()
                            .min_w_0()
                            .text_color(rgb(t.colors.muted))
                            .child(reason.to_string()),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            components::button(
                                t,
                                "toast-error-copy",
                                components::ButtonKind::Card,
                                None,
                                "Copy error",
                                None,
                            )
                            .h(px(24.))
                            .on_click(move |_, w, cx| {
                                crate::chrome::send(w, Box::new(super::CopyText(copy.clone())), cx)
                            }),
                        )
                        .child(div().flex_1())
                        .child(components::keycap(t, "esc"))
                        .child(div().text_color(rgb(t.colors.muted)).child("close")),
                )
        })
    }

    /// Content-space top of the cursor line inside the focused card.
    /// Top of the cursor line in the diff column's content (unscrolled) px.
    pub(super) fn cursor_line_top(&self) -> Option<f32> {
        let cards = self.card_models(self.nav.step);
        let (c, y) = rows::cursor_offset_at(&cards, self.hunk_cur, self.cursor_stop())?;
        // A collapsed hunk is drawn as its header only: the cursor is the card.
        let collapsed = self.step_hunks().get(self.hunk_cur).is_some_and(|&k| {
            self.collapsed(k) && !self.fx.collapse.contains_key(&self.s.hunks[k].id)
        });
        Some(self.card_top(c)? + if collapsed { 0. } else { y })
    }

    /// A card's top in content px. GPUI records child bounds before the
    /// scroll offset is applied, so they must not be shifted by it again
    /// (doing so ran the view ahead of a held `j`, FIX-002).
    pub(super) fn card_top(&self, c: usize) -> Option<f32> {
        let card = self.scroll.bounds_for_item(c)?;
        Some(f32::from(card.top() - self.scroll.bounds().top()))
    }
}

/// An error toast's title and reason: "Could not comment: HTTP 422 …" is
/// "Could not comment" over "HTTP 422 …".
fn error_parts(text: &str) -> (&str, Option<&str>) {
    match text.split_once(": ") {
        Some((title, reason)) if !reason.trim().is_empty() => (title.trim(), Some(reason.trim())),
        _ => (text.trim(), None),
    }
}

/// A toast or the search bar, floating `bottom` px over the foot of its box.
/// It stays inside the column however narrow the window (an error ran out
/// of it); the search bar sits left, where the keys are, clear of Ask.
fn place_pill(pill: gpui::Div, left: bool, bottom: f32) -> gpui::Div {
    div()
        .absolute()
        .bottom(px(bottom))
        .left_0()
        .w_full()
        .px(px(16.))
        .flex()
        .when(left, |d| d.justify_start())
        .when(!left, |d| d.justify_center())
        .child(pill)
}

#[cfg(test)]
mod tests {
    use super::{error_parts, file_link, note_headline};

    #[test]
    fn a_long_file_link_keeps_its_line_number() {
        assert_eq!(file_link("OrderStore.cs", ":20", 22), "OrderStore.cs:20");
        let cut = file_link("CreateOrderRequest.cs", ":12", 22);
        assert!(cut.ends_with("equest.cs:12"), "{cut}");
        assert!(cut.starts_with("Create"), "{cut}");
        assert_eq!(cut.chars().count(), 22);
    }

    #[test]
    fn an_error_splits_into_what_failed_and_why() {
        assert_eq!(
            error_parts("Could not comment: HTTP 422: line must be part of the diff"),
            (
                "Could not comment",
                Some("HTTP 422: line must be part of the diff")
            )
        );
        assert_eq!(error_parts("Could not delete"), ("Could not delete", None));
        assert_eq!(
            error_parts("Could not delete: "),
            ("Could not delete:", None)
        );
    }

    fn note(title: &str, text: &str) -> agent::Note {
        agent::Note {
            hunk_id: "h".into(),
            line: agent::NoteLine {
                side: "new".into(),
                number: 1,
            },
            tag: "Risk".into(),
            title: title.into(),
            text: text.into(),
            hidden: false,
        }
    }

    #[test]
    fn headline_prefers_the_title() {
        let n = note("Replacement can evict another key", "Long text. More.");
        assert_eq!(note_headline(&n), "Replacement can evict another key");
    }

    #[test]
    fn headline_without_a_title_is_the_first_sentence_cut_short() {
        let n = note("", "If `evict` runs first, a key is lost. Check the test.");
        assert_eq!(note_headline(&n), "If evict runs first, a key is lost");
        let long = "word ".repeat(40);
        let h = note_headline(&note("", &long));
        assert!(h.ends_with('…'));
        assert!(h.chars().count() <= 61);
    }
}
