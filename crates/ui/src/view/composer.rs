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

    /// One of the composer's fields has the keys.
    pub(super) fn in_composer(&self) -> bool {
        matches!(self.composing, Some(Field::Comment | Field::Suggest))
    }

    /// The composer's text and the line it is about, if open.
    pub(super) fn composer_target(&self, cx: &Context<Self>) -> Option<(usize, usize, String)> {
        let (step, i, line) = self.composer_at?;
        let &k = self.s.steps.get(step)?.hunks.get(i)?;
        let mut text = self
            .comment_field
            .as_ref()?
            .read(cx)
            .value()
            .trim()
            .to_string();
        // The code box becomes GitHub's ```suggestion block.
        if self.suggesting
            && let Some(code) = self.suggest_field.as_ref().map(|f| f.read(cx).value())
        {
            let code: Vec<&str> = code.trim_end_matches('\n').lines().collect();
            let block = suggestion_block(&code);
            text = if text.is_empty() {
                block
            } else {
                format!("{text}\n\n{block}")
            };
        }
        Some((k, line, text))
    }

    /// esc / Cancel: the composer goes at once (user, 2026-12-13: the
    /// fold left an empty gap under the line while the diff kept its room).
    pub(super) fn cancel_composer(&mut self) {
        if self.composer_at.is_none() {
            return;
        }
        self.fx.composer_in = None;
        self.close_composer();
    }

    pub(super) fn close_composer(&mut self) {
        self.fx.composer_out = None;
        self.suggesting = false;
        self.suggest_rows = 0;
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
                unsent: false,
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
                    Ok(false) => "Commented on GitHub".to_string(),
                    // GitHub cannot post it alone while you have an unsent
                    // review there: it waits in that review.
                    Ok(true) => "Added to your unsent review on github.com: \
                                 Finish review sends it"
                        .to_string(),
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
    /// `^G` or "Suggest a change": a code box under the comment with the
    /// commented lines of the new version, to edit into the change you want
    /// (T-224; user, 2026-12-13: the raw ```suggestion text in the comment
    /// was not something a first-time user would understand). Pressed again
    /// it takes the suggestion away. Deleted lines cannot be replaced, so the
    /// range shrinks to the lines the new version has.
    pub(super) fn insert_suggestion(&mut self, cx: &mut Context<Self>) {
        if self.suggesting {
            self.suggesting = false;
            self.suggest_rows = 0;
            self.composing = Some(Field::Comment);
            self.focus_field = Some(Some(Field::Comment));
            return cx.notify();
        }
        self.suggest(cx);
    }

    /// `M`: the composer opened on the line (or the `V` lines) with the code
    /// box ready to edit (user, 2026-12-13).
    pub(super) fn open_suggestion(&mut self, from: Option<usize>, cx: &mut Context<Self>) {
        self.open_composer_from(from);
        if self.composing == Some(Field::Comment) {
            self.suggest(cx);
        }
    }

    /// The new-version lines of the composer's range: (first, last) line
    /// indices and their text; `None` when only deleted lines are picked.
    fn suggest_lines(&self) -> Option<(usize, usize, usize, Vec<String>)> {
        let (step, i, line) = self.composer_at?;
        let &k = self.s.steps.get(step)?.hunks.get(i)?;
        let lines = &self.s.hunks[k].lines;
        let from = self.composer_from.unwrap_or(line);
        let kept: Vec<usize> = (from..=line.min(lines.len().saturating_sub(1)))
            .filter(|&j| lines[j].kind != diff::LineKind::Del)
            .collect();
        let (&first, &last) = (kept.first()?, kept.last()?);
        let code = kept.iter().map(|&j| lines[j].text.clone()).collect();
        Some((k, first, last, code))
    }

    /// Open the code box with the composer's lines in it.
    fn suggest(&mut self, cx: &mut Context<Self>) {
        let Some((step, i, _)) = self.composer_at else {
            return;
        };
        let Some((_, first, last, code)) = self.suggest_lines() else {
            return self.show_toast(
                "A suggestion replaces lines of the new version: pick a + or unchanged line".into(),
                cx,
            );
        };
        let text = code.join("\n");
        self.composer_at = Some((step, i, last));
        self.composer_from = (first < last).then_some(first);
        self.suggesting = true;
        self.suggest_rows = self.code_rows(&text);
        self.fill_suggest = Some(text);
        self.composing = Some(Field::Suggest);
        self.focus_field = Some(Some(Field::Suggest));
        cx.notify();
    }

    /// "Lines 14–15" / "Line 14": what the suggestion replaces, as the new
    /// version numbers them.
    pub(super) fn suggest_label(&self) -> String {
        let Some((k, first, last, _)) = self.suggest_lines() else {
            return String::new();
        };
        let no = |j: usize| self.s.hunks[k].lines[j].new_no.unwrap_or(0);
        if first == last {
            format!("line {}", no(first))
        } else {
            format!("lines {}–{}", no(first), no(last))
        }
    }

    /// "Suggest with AI": the agent writes the replacement for the lines,
    /// following the comment when there is one; its code fills the box.
    pub(super) fn suggest_with_ai(&mut self, cx: &mut Context<Self>) {
        if self.suggest_busy {
            return;
        }
        if !self.agent_available() {
            return self.show_toast("Set up an agent in Settings to suggest with AI".into(), cx);
        }
        if !self.suggesting {
            self.suggest(cx);
            if !self.suggesting {
                return;
            }
        }
        let Some((k, _, _, code)) = self.suggest_lines() else {
            return;
        };
        let note = self
            .comment_field
            .as_ref()
            .map(|f| f.read(cx).value().trim().to_string())
            .unwrap_or_default();
        let path = self.s.hunks[k].path.clone();
        let prompt = ai_suggest_prompt(&path, &self.suggest_label(), &code.join("\n"), &note);
        let (key, cwd) = (self.s.key.clone(), self.s.repo.clone());
        let agent_slot = self.ask_agent.clone();
        self.suggest_busy = true;
        let job = cx.background_executor().spawn(async move {
            let client = {
                let mut slot = agent_slot.lock().map_err(|_| "agent lock".to_string())?;
                match slot.as_ref() {
                    Some((k, c, _)) if *k == key => c.clone(),
                    _ => {
                        let c = Arc::new(
                            agent::acp::AcpClient::spawn(
                                &crate::settings::agent_cmd(),
                                &cwd,
                                login_path(),
                                crate::permits::policy(&cwd),
                            )
                            .map_err(|e| e.0)?,
                        );
                        let s = c.new_session(&cwd).map_err(|e| e.0)?;
                        *slot = Some((key.clone(), c.clone(), s));
                        c
                    }
                }
            };
            // Its own session: the request stays out of the Ask history.
            let session = client.new_session(&cwd).map_err(|e| e.0)?;
            let mut answer = String::new();
            client
                .prompt(&session, &prompt, |u| {
                    if let agent::acp::Update::Text(t) = u {
                        answer.push_str(&t);
                    }
                })
                .map_err(|e| e.0)?;
            Ok::<String, String>(answer)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                view.suggest_busy = false;
                match result.map(|a| extract_code(&a)) {
                    Ok(Some(code)) if view.suggesting => {
                        view.suggest_rows = view.code_rows(&code);
                        view.fill_suggest = Some(code);
                    }
                    Ok(_) => view.show_toast("The agent wrote no code to suggest".into(), cx),
                    Err(e) => view.show_toast(
                        format!("Could not suggest with AI: {}", ask::tidy_error(&e)),
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// What the agent is asked for "Suggest with AI".
pub(super) fn ai_suggest_prompt(path: &str, place: &str, code: &str, note: &str) -> String {
    let goal = if note.is_empty() {
        "Improve them if something is wrong or unclear; if they are fine, return them unchanged."
            .to_string()
    } else {
        format!("The reviewer's comment says what to change:\n{note}")
    };
    format!(
        "You help review a pull request. Rewrite {place} of `{path}`:\n\n```\n{code}\n```\n\n\
         {goal}\n\nReply with only the replacement lines in one fenced code block, \
         keeping the indentation. No explanation."
    )
}

/// The first fenced code block of `answer`, or all of it when it has none.
/// The fence can follow a sentence on the same line: agents write
/// "Checking the store.```csharp" (omp, 2026-12-14).
pub(super) fn extract_code(answer: &str) -> Option<String> {
    let code = match answer.find("```") {
        Some(start) => {
            // The rest of the fence's line is its language tag.
            let body = answer[start + 3..].split_once('\n').map_or("", |(_, b)| b);
            let mut body = &body[..body.find("```").unwrap_or(body.len())];
            // The closing fence's own indentation is not code.
            match body.rfind('\n') {
                Some(i) if body[i + 1..].trim().is_empty() => body = &body[..i],
                None if body.trim().is_empty() => body = "",
                _ => {}
            }
            body.to_string()
        }
        None => answer.trim_matches('\n').to_string(),
    };
    (!code.trim().is_empty()).then_some(code)
}

/// A GitHub suggestion of `lines` (the code the commented lines become).
pub(super) fn suggestion_block(lines: &[&str]) -> String {
    format!("```suggestion\n{}\n```", lines.join("\n"))
}

/// Rows `text` takes in a field `cols` characters wide (3 to 14): wrapped
/// lines count, and one more for the cursor.
pub(super) fn text_rows(text: &str, cols: usize) -> u8 {
    let cols = cols.max(20);
    let rows: usize = text
        .lines()
        .map(|l| l.chars().count().div_ceil(cols).max(1))
        .sum();
    (rows + 1).clamp(3, 14) as u8
}

impl AppView {
    /// Rows of the suggestion's code box for `code` (1 to 12, wrapped lines
    /// counted).
    pub(super) fn code_rows(&self, code: &str) -> u8 {
        let width = f32::from(self.scroll.bounds().size.width);
        let cols = (((width - 100.) / 9.).max(20.)) as usize;
        let rows: usize = code
            .lines()
            .map(|l| l.chars().count().div_ceil(cols).max(1))
            .sum();
        rows.clamp(1, 12) as u8
    }

    /// The composer's height: the comment, the suggestion box when open and
    /// a second button row when the window is narrow.
    pub(super) fn composer_height(&self) -> f32 {
        rows::composer_h(self.composer_lines)
            + if self.suggesting {
                rows::suggest_box_h(self.suggest_rows)
            } else {
                0.
            }
            + if self.composer_two_rows() {
                rows::COMPOSER_BUTTONS_H
            } else {
                0.
            }
    }

    /// The composer's buttons do not fit on one row in the diff's width
    /// (user, 2026-12-13: they ran out of the card).
    pub(super) fn composer_two_rows(&self) -> bool {
        let width = f32::from(self.scroll.bounds().size.width);
        // Card margins and padding; then each button at about 9 px a
        // character of label and key, its padding and the gaps.
        let room = width - 28. - 22.;
        let button = |label: &str, key: &str| {
            (label.chars().count() + key.chars().count()) as f32 * 9. + 2. * 10. + 18. + 10.
        };
        let mut need = button("Cancel", "esc") + button("Add to review", "⌘↵");
        if self.s.pr.is_some() {
            need += button("Comment now", "⌥⌘↵");
        }
        need += if self.suggesting {
            0.
        } else {
            button("Suggest a change", "^G")
        };
        if self.agent_available() && !self.suggesting {
            need += button("Suggest with AI", "^⇧G");
        }
        width > 0. && need > room
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_is_the_first_fenced_block_or_the_whole_answer() {
        let a = "Here:\n```rust\n    let x = 1;\n    let y = 2;\n```\nDone.";
        assert_eq!(
            extract_code(a).as_deref(),
            Some("    let x = 1;\n    let y = 2;")
        );
        assert_eq!(
            extract_code("\nlet x = 1;\n").as_deref(),
            Some("let x = 1;")
        );
        assert_eq!(extract_code("```\n```"), None);
        // omp puts the fence right after its sentence.
        let omp = "Checking the store.```csharp\n        var id = ++_nextId;\n```";
        assert_eq!(
            extract_code(omp).as_deref(),
            Some("        var id = ++_nextId;")
        );
        let indented = "```\n    a\n    b\n    ```";
        assert_eq!(extract_code(indented).as_deref(), Some("    a\n    b"));
    }

    #[test]
    fn the_prompt_carries_the_lines_and_the_comment() {
        let p = ai_suggest_prompt("src/a.rs", "lines 3–4", "a\nb", "use a lock");
        assert!(p.contains("lines 3–4 of `src/a.rs`"));
        assert!(p.contains("```\na\nb\n```"));
        assert!(p.contains("use a lock"));
        assert!(ai_suggest_prompt("x", "line 1", "a", "").contains("unchanged"));
    }
}
