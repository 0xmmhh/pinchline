//! `⌘⇧P`: the command palette (user, 2026-12-13). One field over commands,
//! the review's steps and files, and themes; `⌘P` opens it on files only.
//! Typing filters by [`shell::fuzzy::fuzzy`], `↑ ↓` pick, `↵` runs, `esc`
//! closes. "Change theme…" lists the themes and shows each as it is picked;
//! `esc` puts the theme back.

use super::*;

/// What the palette lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PickerMode {
    All,
    Steps,
    Review,
    Files,
    Themes,
}

/// The open palette.
pub(super) struct Picker {
    pub query: String,
    pub sel: usize,
    pub mode: PickerMode,
}

/// What a row does when it is run.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Pick {
    Code,
    Command(KeyAction),
    Step(usize),
    File {
        step: usize,
        hunk: usize,
        line: usize,
    },
    ChangeTheme,
    Theme(&'static str),
    CheckUpdates,
    UpdateNow,
    WhatsNew,
}

/// One row: what it does, the text matched and shown, and what is shown
/// beside it.
#[derive(Debug, Clone)]
pub(super) struct PickRow {
    pub pick: Pick,
    pub kind: &'static str,
    pub text: String,
    pub detail: String,
    pub key: Option<String>,
}

/// Keys that only move or confirm: nothing to pick from a list.
const NOT_LISTED: &[KeyAction] = &[
    KeyAction::MoveDown,
    KeyAction::MoveUp,
    KeyAction::HalfPageDown,
    KeyAction::HalfPageUp,
    KeyAction::ScrollLeft,
    KeyAction::ScrollRight,
    KeyAction::Cancel,
    KeyAction::Confirm,
    KeyAction::FocusDiff,
    KeyAction::FocusAsk,
    KeyAction::CommandPalette,
    KeyAction::FindFile,
];

/// Commands of the queue, listed nowhere else.
const QUEUE_ONLY: &[KeyAction] = &[
    KeyAction::ReviewFirst,
    KeyAction::Prepare,
    KeyAction::OpenLocal,
    KeyAction::OpenPrLink,
];

/// The rows of `rows` that match `query`, best first (in list order for an
/// empty query), with the matched char positions of each.
pub(super) fn filter_rows(rows: Vec<PickRow>, query: &str) -> Vec<(PickRow, Vec<usize>)> {
    if query.trim().is_empty() {
        return rows.into_iter().map(|r| (r, Vec::new())).collect();
    }
    let mut hits: Vec<(i32, usize, PickRow, Vec<usize>)> = rows
        .into_iter()
        .enumerate()
        .filter_map(|(i, r)| {
            shell::fuzzy::fuzzy(query, &r.text).map(|(score, pos)| (score, i, r, pos))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().map(|(_, _, r, p)| (r, p)).collect()
}

/// Char positions as byte ranges of `text`, neighbours joined.
pub(super) fn byte_ranges(text: &str, chars: &[usize]) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    for (ci, (b, c)) in text.char_indices().enumerate() {
        if !chars.contains(&ci) {
            continue;
        }
        let r = b..b + c.len_utf8();
        match out.last_mut() {
            Some(last) if last.end == r.start => last.end = r.end,
            _ => out.push(r),
        }
    }
    out
}

impl AppView {
    /// Open the palette (`⌘⇧P`, `⌘P`), or close it when it is open.
    pub(super) fn toggle_picker(&mut self, mode: PickerMode, cx: &mut Context<Self>) {
        if self.picker.is_some() {
            return self.close_picker();
        }
        if mode == PickerMode::Files && !matches!(self.nav.screen, Screen::Workspace { .. }) {
            return self.show_toast("Open a review to go to its files".into(), cx);
        }
        let sel = if mode == PickerMode::Steps {
            self.nav.step
        } else {
            0
        };
        self.picker = Some(Picker {
            query: String::new(),
            sel,
            mode,
        });
        self.picker_scroll.scroll_to_item(sel);
    }

    /// Close the palette; a theme only being shown goes back.
    pub(super) fn close_picker(&mut self) {
        self.picker = None;
        self.theme_preview = None;
    }

    /// Every row the palette lists in `mode`, before filtering.
    pub(super) fn picker_rows(&self, mode: PickerMode) -> Vec<PickRow> {
        let in_review = matches!(self.nav.screen, Screen::Workspace { .. });
        let mut rows = Vec::new();
        if mode == PickerMode::Themes {
            let current = crate::settings::palette_id();
            for c in shell::theme::catalog() {
                let dark = matches!(c.appearance, shell::theme::Appearance::Dark);
                rows.push(PickRow {
                    pick: Pick::Theme(c.id),
                    kind: "Theme",
                    text: c.name.to_string(),
                    detail: match (c.id == current, dark) {
                        (true, _) => "current".into(),
                        (false, true) => "dark".into(),
                        (false, false) => "light".into(),
                    },
                    key: None,
                });
            }
            return rows;
        }
        if mode == PickerMode::Review {
            rows.push(PickRow {
                pick: Pick::Code,
                kind: "View",
                text: "Code".into(),
                detail: String::new(),
                key: None,
            });
            for (action, label) in [
                (KeyAction::ConversationTab, "Conversation"),
                (KeyAction::VerdictTab, "Finish review"),
                (KeyAction::AskAgent, "Ask agent"),
                (KeyAction::SuggestChange, "Suggest change"),
                (KeyAction::Comment, "Comment"),
                (KeyAction::ToggleSplit, "Unified / split"),
                (KeyAction::FindFile, "Go to file"),
                (KeyAction::Filter, "Search changes"),
                (KeyAction::ToggleSidebar, "Toggle sidebar"),
                (KeyAction::Settings, "Settings"),
                (KeyAction::Help, "All keys"),
                (KeyAction::BackToQueue, "Review queue"),
            ] {
                if self.s.pr.is_none()
                    && matches!(action, KeyAction::ConversationTab | KeyAction::VerdictTab)
                {
                    continue;
                }
                if matches!(
                    action,
                    KeyAction::SuggestChange
                        | KeyAction::Comment
                        | KeyAction::ToggleSplit
                        | KeyAction::Filter
                ) && !matches!(
                    self.nav.screen,
                    Screen::Workspace {
                        tab: Tab::Changes,
                        ..
                    }
                ) {
                    continue;
                }
                let text = if action == KeyAction::AskAgent {
                    format!("Ask {}", agent_name())
                } else {
                    label.into()
                };
                rows.push(PickRow {
                    pick: Pick::Command(action),
                    kind: "Review",
                    text,
                    detail: String::new(),
                    key: Some(self.kl(action)),
                });
            }
            return rows;
        }
        if in_review && matches!(mode, PickerMode::All | PickerMode::Steps) {
            for (i, s) in self.s.steps.iter().enumerate() {
                let files: std::collections::BTreeSet<&str> = s
                    .hunks
                    .iter()
                    .map(|&k| self.s.hunks[k].path.as_str())
                    .collect();
                rows.push(PickRow {
                    pick: Pick::Step(i),
                    kind: "Step",
                    text: format!("{} {}", i + 1, s.title),
                    detail: match files.len() {
                        1 => "1 file".into(),
                        n => format!("{n} files"),
                    },
                    key: None,
                });
            }
        }
        if mode == PickerMode::Steps {
            return rows;
        }
        if in_review {
            // Each file once, where the review first shows it.
            let mut seen: HashMap<&str, usize> = HashMap::new();
            for (step, s) in self.s.steps.iter().enumerate() {
                for (h, &k) in s.hunks.iter().enumerate() {
                    let hunk = &self.s.hunks[k];
                    let (add, del) = hunk.lines.iter().fold((0, 0), |(a, d), l| match l.kind {
                        diff::LineKind::Add => (a + 1, d),
                        diff::LineKind::Del => (a, d + 1),
                        _ => (a, d),
                    });
                    if let Some(&row) = seen.get(hunk.path.as_str()) {
                        let r: &mut PickRow = &mut rows[row];
                        let (a, d) = parse_counts(&r.detail);
                        r.detail = counts(a + add, d + del);
                        continue;
                    }
                    let line = diff::change_starts(&hunk.lines)
                        .first()
                        .copied()
                        .unwrap_or(0);
                    seen.insert(hunk.path.as_str(), rows.len());
                    rows.push(PickRow {
                        pick: Pick::File {
                            step,
                            hunk: h,
                            line,
                        },
                        kind: "File",
                        text: hunk.path.clone(),
                        detail: counts(add, del),
                        key: None,
                    });
                }
            }
        }
        if mode == PickerMode::Files {
            return rows;
        }
        for (_, group) in self.keymap.sheet_rows() {
            for (action, label, cap, _) in group {
                let queue_only = QUEUE_ONLY.contains(&action);
                let shown = !NOT_LISTED.contains(&action)
                    && match self.nav.screen {
                        Screen::Queue => self.queue_command(action),
                        Screen::Workspace { .. } => !queue_only,
                        _ => !queue_only && self.queue_command(action),
                    };
                if shown {
                    rows.push(PickRow {
                        pick: Pick::Command(action),
                        kind: "Command",
                        text: label.to_string(),
                        detail: String::new(),
                        key: Some(cap),
                    });
                }
            }
        }
        rows.push(PickRow {
            pick: Pick::ChangeTheme,
            kind: "Command",
            text: "Change theme…".into(),
            detail: String::new(),
            key: None,
        });
        if let Some(o) = self.update.as_ref() {
            let v = o.release.version.to_string();
            let text = match &o.stage {
                update::UpdateStage::Ready { .. } | update::UpdateStage::Fake => {
                    Some(format!("Restart to update to v{v}"))
                }
                update::UpdateStage::Manual(_) => Some(format!("Download v{v}")),
                update::UpdateStage::Failed(_) => Some(format!("Download v{v} again")),
                _ => None,
            };
            if let Some(text) = text {
                rows.push(PickRow {
                    pick: Pick::UpdateNow,
                    kind: "Command",
                    text,
                    detail: String::new(),
                    key: None,
                });
            }
            rows.push(PickRow {
                pick: Pick::WhatsNew,
                kind: "Command",
                text: format!("What's new in v{v}"),
                detail: String::new(),
                key: None,
            });
        } else if let Some(n) = self.whats_new.as_ref() {
            rows.push(PickRow {
                pick: Pick::WhatsNew,
                kind: "Command",
                text: format!("What's new in v{}", n.version),
                detail: String::new(),
                key: None,
            });
        }
        rows.push(PickRow {
            pick: Pick::CheckUpdates,
            kind: "Command",
            text: "Check for updates".into(),
            detail: format!("you have {}", super::update::current_version()),
            key: None,
        });
        rows
    }

    /// A command that does something outside a review.
    fn queue_command(&self, a: KeyAction) -> bool {
        matches!(
            a,
            KeyAction::Help
                | KeyAction::ToggleKeyBar
                | KeyAction::BackToQueue
                | KeyAction::ReviewFirst
                | KeyAction::Prepare
                | KeyAction::Refresh
                | KeyAction::Filter
                | KeyAction::OpenLocal
                | KeyAction::OpenPrLink
                | KeyAction::OpenOnGithub
                | KeyAction::Settings
        )
    }

    /// The rows shown now, filtered by the query.
    pub(super) fn picker_matches(&self) -> Vec<(PickRow, Vec<usize>)> {
        let Some(p) = &self.picker else {
            return Vec::new();
        };
        filter_rows(self.picker_rows(p.mode), &p.query)
    }

    /// A key while the palette is open; it takes every key.
    pub(super) fn picker_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        self.picker_press(
            &k.key,
            k.key_char.as_deref(),
            (m.control, m.alt, m.shift, m.platform),
            cx,
        );
    }

    /// [`picker_key`](Self::picker_key) from a key name, for the dev hooks.
    pub(super) fn picker_press(
        &mut self,
        key: &str,
        key_char: Option<&str>,
        (control, alt, _shift, platform): (bool, bool, bool, bool),
        cx: &mut Context<Self>,
    ) {
        let n = self.picker_matches().len();
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        match (key, control, platform) {
            ("escape", ..) => {
                // In the theme list esc goes back to everything.
                if p.mode == PickerMode::Themes {
                    p.mode = PickerMode::All;
                    p.query.clear();
                    p.sel = 0;
                    self.theme_preview = None;
                } else {
                    self.close_picker();
                }
                return cx.notify();
            }
            ("p", _, true) => {
                self.close_picker();
                return cx.notify();
            }
            ("enter", ..) => {
                let sel = p.sel;
                if let Some((row, _)) = self.picker_matches().into_iter().nth(sel) {
                    self.picker_run(row.pick, cx);
                }
                return cx.notify();
            }
            ("down", ..) | ("tab", false, false) | ("n" | "j", true, false) => {
                p.sel = (p.sel + 1).min(n.saturating_sub(1));
            }
            ("up", ..) | ("p" | "k", true, false) => {
                p.sel = p.sel.saturating_sub(1);
            }
            ("backspace", _, true) => {
                p.query.clear();
                p.sel = 0;
            }
            ("backspace", ..) => {
                p.query.pop();
                p.sel = 0;
            }
            _ => {
                if let Some(text) = key_char.filter(|s| !s.chars().any(char::is_control))
                    && !control
                    && !platform
                    && !alt
                {
                    p.query.push_str(text);
                    p.sel = 0;
                }
            }
        }
        let sel = p.sel;
        let themes = p.mode == PickerMode::Themes;
        self.picker_scroll.scroll_to_item(sel);
        // The theme list shows the picked theme at once.
        if themes {
            self.theme_preview = match self.picker_matches().into_iter().nth(sel) {
                Some((
                    PickRow {
                        pick: Pick::Theme(id),
                        ..
                    },
                    _,
                )) => Some(id.to_string()),
                _ => None,
            };
        }
        cx.notify();
    }

    /// Do what row `pick` stands for.
    pub(super) fn picker_run(&mut self, pick: Pick, cx: &mut Context<Self>) {
        match pick {
            Pick::ChangeTheme => {
                let current = crate::settings::palette_id();
                let sel = shell::theme::catalog()
                    .iter()
                    .position(|c| c.id == current)
                    .unwrap_or(0);
                self.picker = Some(Picker {
                    query: String::new(),
                    sel,
                    mode: PickerMode::Themes,
                });
                self.theme_preview = None;
                self.picker_scroll.scroll_to_item(sel);
            }
            Pick::Theme(id) => {
                let mut s = crate::settings::get();
                s.palette = Some(id.to_string());
                if let Err(e) = crate::settings::set(s) {
                    self.show_toast(format!("Could not save the theme: {e}"), cx);
                }
                self.close_picker();
            }
            Pick::Code => {
                self.close_picker();
                self.select_tab(Tab::Changes);
            }
            Pick::Command(KeyAction::BackToQueue)
                if self
                    .picker
                    .as_ref()
                    .is_some_and(|p| p.mode == PickerMode::Review) =>
            {
                self.close_picker();
                self.go_to_queue(cx);
            }
            Pick::Command(action) => {
                self.close_picker();
                self.dispatch(action, cx);
            }
            Pick::Step(step) => {
                self.close_picker();
                self.go_step(step as isize - self.nav.step as isize);
            }
            Pick::File { step, hunk, line } => {
                self.close_picker();
                self.jump_to_note(step, hunk, line);
            }
            Pick::CheckUpdates => {
                self.close_picker();
                self.check_for_update(true, cx);
            }
            Pick::UpdateNow => {
                self.close_picker();
                self.restart_to_update(cx);
            }
            Pick::WhatsNew => {
                self.close_picker();
                self.open_update_notes();
                self.whats_new = None;
            }
        }
        cx.notify();
    }

    /// The palette, at the top of the window.
    pub(super) fn render_picker(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let p = self.picker.as_ref()?;
        let t = &self.theme;
        let matches = self.picker_matches();
        let placeholder = match p.mode {
            PickerMode::All => "Type a command, step, file or theme",
            PickerMode::Steps => "Jump to a review step",
            PickerMode::Review => "Review actions",
            PickerMode::Files => "Go to a file",
            PickerMode::Themes => "Pick a theme (esc goes back)",
        };
        let rows = matches.into_iter().enumerate().map(|(i, (row, hits))| {
            let sel = i == p.sel;
            let file = matches!(row.pick, Pick::File { .. });
            let (name, folder, hits) = if file && p.mode == PickerMode::Files {
                file_label(&row.text, hits)
            } else {
                (row.text.as_str(), None, hits)
            };
            let highlights: Vec<_> = byte_ranges(name, &hits)
                .into_iter()
                .map(|r| {
                    (
                        r,
                        gpui::HighlightStyle {
                            color: Some(rgb(t.colors.brand).into()),
                            font_weight: Some(gpui::FontWeight::BOLD),
                            ..Default::default()
                        },
                    )
                })
                .collect();
            let pick = row.pick.clone();
            div()
                .id(("pick", i))
                // Rows keep their height: the list scrolls.
                .flex_none()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(12.))
                .h(px(if folder.is_some() { 52. } else { 36. }))
                .rounded(px(crate::settings::rr(8.)))
                .cursor_pointer()
                .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                .when(sel, |d| {
                    d.bg(rgba(t.colors.glass_hover))
                        .border_1()
                        .border_color(rgba(t.colors.hairline_strong))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.picker_run(pick.clone(), cx);
                }))
                .when(p.mode != PickerMode::Files, |d| {
                    d.child(
                        div()
                            .w(px(72.))
                            .flex_none()
                            .text_size(crate::components::fs(12.))
                            .text_color(rgb(t.colors.faint))
                            .child(row.kind),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(crate::components::fs(15.))
                        .text_color(rgb(if sel { t.colors.ink } else { t.colors.muted }))
                        .when(row.kind == "File", |d| d.font_family(diffview::mono()))
                        .flex()
                        .flex_col()
                        .child(div().truncate().child(
                            gpui::StyledText::new(name.to_owned()).with_highlights(highlights),
                        ))
                        .when_some(folder, |d, path| {
                            d.child(
                                div()
                                    .truncate()
                                    .text_size(components::fs(12.))
                                    .text_color(rgb(t.colors.muted))
                                    .child(path),
                            )
                        }),
                )
                .when(file, |d| {
                    let (added, removed) = parse_counts(&row.detail);
                    d.child(
                        div()
                            .flex_none()
                            .flex()
                            .gap(px(8.))
                            .font_family(diffview::mono())
                            .text_size(components::fs(13.))
                            .child(
                                div()
                                    .text_color(rgb(t.colors.success))
                                    .child(format!("+{added}")),
                            )
                            .child(
                                div()
                                    .text_color(rgb(t.colors.deletion))
                                    .child(format!("−{removed}")),
                            ),
                    )
                })
                .when(!file && !row.detail.is_empty(), |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_size(crate::components::fs(13.))
                            .text_color(rgb(t.colors.faint))
                            .child(row.detail.clone()),
                    )
                })
                .children(row.key.as_deref().map(|k| self.keycap(k)))
        });
        let rows: Vec<_> = rows.collect();
        let empty = rows.is_empty();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .pt(px(72.))
                .bg(rgba(components::with_alpha(t.colors.sunken, 0x80)))
                .occlude()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_picker();
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("picker")
                        .w(gpui::relative(0.9))
                        .max_w(px(680.))
                        .max_h(gpui::relative(0.7))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .p(px(10.))
                        .rounded(px(crate::settings::rr(14.)))
                        .border_1()
                        .border_color(rgba(t.colors.hairline_strong))
                        .bg(rgb(t.colors.surface))
                        .shadow_lg()
                        // A click inside does not close it.
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .px(px(12.))
                                .py(px(10.))
                                .rounded(px(crate::settings::rr(8.)))
                                .border_1()
                                .border_color(rgb(t.colors.brand))
                                .child(components::icon(Icon::Search, 16., t.colors.muted))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(crate::components::fs(16.))
                                        .map(|d| {
                                            if p.query.is_empty() {
                                                d.text_color(rgb(t.colors.faint)).child(placeholder)
                                            } else {
                                                d.text_color(rgb(t.colors.ink))
                                                    .child(format!("{}▏", p.query))
                                            }
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id("picker-rows")
                                .track_scroll(&self.picker_scroll)
                                .flex_initial()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .when(empty, |d| {
                                    d.child(
                                        div()
                                            .px(px(12.))
                                            .py(px(8.))
                                            .text_color(rgb(t.colors.faint))
                                            .child("Nothing matches"),
                                    )
                                })
                                .children(rows),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(16.))
                                .px(px(4.))
                                .text_size(crate::components::fs(13.))
                                .text_color(rgb(t.colors.faint))
                                .when(empty, |d| {
                                    d.child(
                                        div()
                                            .id("picker-clear")
                                            .cursor_pointer()
                                            .child(components::hint(t, "⌘⌫", "clear query"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(p) = &mut this.picker {
                                                    p.query.clear();
                                                    p.sel = 0;
                                                }
                                                cx.notify();
                                            })),
                                    )
                                })
                                .when(!empty, |d| {
                                    d.child(components::hint(t, "↑ ↓", "pick")).child(
                                        components::hint(
                                            t,
                                            "↵",
                                            match p.mode {
                                                PickerMode::Steps => "go to step",
                                                PickerMode::Files => "open file",
                                                _ => "run",
                                            },
                                        ),
                                    )
                                })
                                .child(components::hint(t, "esc", "close")),
                        ),
                ),
        )
    }
}

fn file_label(path: &str, hits: Vec<usize>) -> (&str, Option<String>, Vec<usize>) {
    match path.rsplit_once('/') {
        Some((dir, name)) => {
            let prefix = dir.chars().count() + 1;
            (
                name,
                Some(format!("{dir}/")),
                hits.into_iter()
                    .filter_map(|i| i.checked_sub(prefix))
                    .collect(),
            )
        }
        None => (path, Some("Repository root".into()), hits),
    }
}

fn counts(add: usize, del: usize) -> String {
    format!("+{add} −{del}")
}

fn parse_counts(s: &str) -> (usize, usize) {
    let mut it = s.split_whitespace().map(|p| {
        p.trim_start_matches(['+', '−'])
            .parse::<usize>()
            .unwrap_or(0)
    });
    (it.next().unwrap_or(0), it.next().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_results_keep_folder_and_filename_distinct() {
        assert_eq!(
            file_label("é/src/foo.rs", vec![0, 6, 8]),
            ("foo.rs", Some("é/src/".into()), vec![0, 2])
        );
        assert_eq!(file_label("Cargo.toml", vec![1]).0, "Cargo.toml");
    }

    fn row(text: &str) -> PickRow {
        PickRow {
            pick: Pick::ChangeTheme,
            kind: "Command",
            text: text.into(),
            detail: String::new(),
            key: None,
        }
    }

    #[test]
    fn an_empty_query_keeps_the_order_and_a_query_ranks() {
        let rows = vec![row("Next step"), row("Settings"), row("Next file")];
        let all = filter_rows(rows.clone(), "  ");
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].0.text, "Next step");
        let hits = filter_rows(rows, "nf");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0.text, "Next file");
        assert_eq!(hits[0].1, vec![0, 5]);
    }

    #[test]
    fn matched_chars_become_joined_byte_ranges() {
        assert_eq!(byte_ranges("abcd", &[0, 1, 3]), vec![0..2, 3..4]);
        // "ż" is two bytes.
        assert_eq!(byte_ranges("żab", &[0, 1]), vec![0..3]);
    }

    #[test]
    fn file_counts_add_up() {
        assert_eq!(parse_counts(&counts(3, 12)), (3, 12));
    }
}
