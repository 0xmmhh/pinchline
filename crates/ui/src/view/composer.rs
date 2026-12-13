use super::*;

impl AppView {
    /// `m`: a comment composer under the cursor line (T-080, v1-05).
    pub(super) fn open_composer(&mut self) {
        self.open_composer_from(None);
    }

    /// The composer under the cursor line, for the lines from `from` (in the
    /// same change) down to it: `V` then `m` (T-224).
    pub(super) fn open_composer_from(&mut self, from: Option<usize>) {
        let Some(&k) = self.step_hunks().get(self.hunk_cur) else {
            return;
        };
        if self.collapsed(k) {
            return;
        }
        self.composer_at = Some((self.nav.step, self.hunk_cur, self.line_cur));
        self.composer_from = from.filter(|&f| f < self.line_cur);
        self.composer_lines = 0;
        self.fx.composer_out = None;
        self.fx.composer_in = Some(Instant::now());
        self.clear_comment = true;
        self.composing = Some(Field::Comment);
        self.focus_field = Some(Some(Field::Comment));
        self.follow = true;
    }

    /// The composer's text and the line it is about, if open.
    pub(super) fn composer_target(&self, cx: &Context<Self>) -> Option<(usize, usize, String)> {
        let (step, i, line) = self.composer_at?;
        let &k = self.s.steps.get(step)?.hunks.get(i)?;
        let text = self
            .comment_field
            .as_ref()?
            .read(cx)
            .value()
            .trim()
            .to_string();
        Some((k, line, text))
    }

    /// esc / Cancel: the composer folds away the way it opened (T-114);
    /// `tick_motion` drops it once the fold is over.
    pub(super) fn cancel_composer(&mut self) {
        if self.composer_at.is_none() {
            return;
        }
        self.composing = None;
        self.focus_field = Some(None);
        self.fx.composer_in = None;
        self.fx.composer_out = Some(Instant::now());
    }

    pub(super) fn close_composer(&mut self) {
        self.fx.composer_out = None;
        self.composer_at = None;
        self.composer_from = None;
        self.composer_lines = 0;
        self.clear_comment = true;
        self.composing = None;
        self.focus_field = Some(None);
    }

    /// "Add to review" (⌘↵): hold the comment until the verdict.
    pub(super) fn add_to_review(&mut self, cx: &mut Context<Self>) {
        let Some((k, line, text)) = self.composer_target(cx) else {
            return;
        };
        if !text.is_empty() {
            let lines = &self.s.hunks[k].lines;
            let first = self.composer_from.and_then(|f| lines.get(f));
            let msg = match self.s.add_draft(k, first, &lines[line], &text) {
                Ok(()) => {
                    let n = self.s.drafts().len();
                    format!(
                        "Held for your review, {n} comment{}",
                        if n == 1 { "" } else { "s" }
                    )
                }
                Err(e) => format!("Could not hold the comment: {e}"),
            };
            self.show_toast(msg, cx);
        }
        self.close_composer();
    }

    /// "Comment now": post this one comment to GitHub at once.
    pub(super) fn comment_now(&mut self, cx: &mut Context<Self>) {
        let (Some((k, line, text)), Some(d)) = (self.composer_target(cx), self.s.pr.clone()) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let l = &self.s.hunks[k].lines[line];
        let Some((side, no)) = crate::session::draft_anchor(l) else {
            return;
        };
        let start = self
            .composer_from
            .and_then(|f| self.s.hunks[k].lines.get(f))
            .and_then(|f| crate::session::range_start(f, l));
        let git_side = |s: &str| {
            if s == "old" {
                git::Side::Old
            } else {
                git::Side::New
            }
        };
        let comment = git::ReviewComment {
            path: self.s.hunks[k].path.clone(),
            side: if side == "old" {
                git::Side::Old
            } else {
                git::Side::New
            },
            line: no,
            body: text,
            start: start.map(|(s, n)| (git_side(s), n)),
        };
        // It stays on its line at once, like a note (user, 2026-12-07: it
        // vanished from the diff); the reload after the post replaces this
        // copy with GitHub's.
        if let Some((pr, entries)) = self.conversation.as_mut()
            && *pr == d.pr
        {
            entries.push(git::Entry {
                id: None,
                bot: false,
                author: self.viewer.clone().unwrap_or_else(|| "You".into()),
                body: comment.body.clone(),
                created_at: chrono_now(),
                kind: git::EntryKind::Inline {
                    path: comment.path.clone(),
                    line: Some(no),
                    id: None,
                    reply_to: None,
                    diff_hunk: None,
                    side: Some(if side == "old" { "LEFT" } else { "RIGHT" }.into()),
                    start_line: start.map(|(_, n)| n),
                },
            });
        }
        self.close_composer();
        let job = cx.background_executor().spawn(async move {
            GithubRest::new(SystemRunner).post_inline_comment(&d.pr, &d.head_sha, &comment)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                let msg = match result {
                    Ok(()) => "Commented on GitHub".to_string(),
                    Err(e) => format!("Could not comment: {e}"),
                };
                view.show_toast(msg, cx);
                view.conv_refresh = true;
                view.load_conversation(cx);
            });
        })
        .detach();
    }
}

impl AppView {
    /// `^G` or "Suggest" in the composer: a ```suggestion block with the
    /// commented lines of the new version, to edit into the change you want
    /// (T-224, GitHub's own `^G`). Deleted lines cannot be replaced, so the
    /// range shrinks to the lines the new version has.
    pub(super) fn insert_suggestion(&mut self, cx: &mut Context<Self>) {
        self.suggest(false, cx);
    }

    /// `M`: the composer opened on the line (or the `V` lines) with a
    /// suggestion of them already in it, to edit (user, 2026-12-13: suggest a
    /// change without writing a comment first).
    pub(super) fn open_suggestion(&mut self, from: Option<usize>, cx: &mut Context<Self>) {
        self.open_composer_from(from);
        if self.composing == Some(Field::Comment) {
            self.suggest(true, cx);
        }
    }

    /// Put a suggestion of the composer's lines in it; `fresh`: the field is
    /// being cleared, its old text does not count.
    fn suggest(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let Some((step, i, line)) = self.composer_at else {
            return;
        };
        let Some(&k) = self.s.steps.get(step).and_then(|s| s.hunks.get(i)) else {
            return;
        };
        let lines = &self.s.hunks[k].lines;
        let from = self.composer_from.unwrap_or(line);
        let kept: Vec<usize> = (from..=line.min(lines.len().saturating_sub(1)))
            .filter(|&j| lines[j].kind != diff::LineKind::Del)
            .collect();
        let (Some(&first), Some(&last)) = (kept.first(), kept.last()) else {
            return self.show_toast(
                "A suggestion replaces lines of the new version: pick a + or unchanged line".into(),
                cx,
            );
        };
        let current = (!fresh)
            .then_some(self.comment_field.as_ref())
            .flatten()
            .map(|f| f.read(cx).value().to_string())
            .unwrap_or_default();
        if current.contains("```suggestion") {
            return self.show_toast("This comment already suggests a change".into(), cx);
        }
        let code: Vec<&str> = kept.iter().map(|&j| lines[j].text.as_str()).collect();
        let block = suggestion_block(&code);
        let text = if current.trim().is_empty() {
            block
        } else {
            format!("{}\n\n{block}", current.trim_end())
        };
        self.composer_at = Some((step, i, last));
        self.composer_from = (first < last).then_some(first);
        self.composer_lines = self.composer_rows(&text);
        self.fill_comment = Some(text);
        self.focus_field = Some(Some(Field::Comment));
        cx.notify();
    }
}

/// A GitHub suggestion of `lines` (the code the commented lines become).
pub(super) fn suggestion_block(lines: &[&str]) -> String {
    format!("```suggestion\n{}\n```", lines.join("\n"))
}

/// How many text rows the composer shows for `text` (3 to 14).
/// Rows `text` takes in a field `cols` characters wide: wrapped lines
/// count, and one more so the closing fence of a suggestion shows.
pub(super) fn text_rows(text: &str, cols: usize) -> u8 {
    let cols = cols.max(20);
    let rows: usize = text
        .lines()
        .map(|l| l.chars().count().div_ceil(cols).max(1))
        .sum();
    (rows + 1).clamp(3, 14) as u8
}

impl AppView {
    /// [`text_rows`] for the comment field as wide as the diff is now.
    pub(super) fn composer_rows(&self, text: &str) -> u8 {
        let width = f32::from(self.scroll.bounds().size.width);
        // Card margins and padding, then about 9 px a character.
        text_rows(text, ((width - 100.) / 9.).max(20.) as usize)
    }
}

/// Now as GitHub writes times (`2026-12-07T10:00:00Z`), for a comment shown
/// before GitHub has sent it back.
fn chrono_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    crate::queue::format_rfc3339(secs)
}
