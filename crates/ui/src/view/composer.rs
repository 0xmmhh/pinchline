use super::*;

impl AppView {
    pub(super) fn can_comment_line(&self) -> bool {
        self.cursor_reveal().is_none()
            && self.step_hunks().get(self.hunk_cur).is_some_and(|&k| {
                let h = &self.s.hunks[k];
                !self.collapsed(k)
                    && !self.approved.contains(&h.id)
                    && h.lines
                        .get(self.line_cur)
                        .and_then(crate::session::draft_anchor)
                        .is_some()
            })
    }

    /// `m`: a comment composer under the cursor line (T-080, v1-05).
    pub(super) fn open_composer(&mut self) {
        self.open_composer_from(None);
    }

    /// The composer under the cursor line, for the lines from `from` (in the
    /// same change) down to it: `V` then `m` (T-224).
    pub(super) fn open_composer_from(&mut self, from: Option<usize>) {
        if !self.can_comment_line() {
            return;
        }
        self.annotation = None;
        self.composer_at = Some((self.nav.step, self.hunk_cur, self.line_cur));
        self.center_note = 4;
        self.composer_from = from.filter(|&f| f < self.line_cur);
        self.composer_lines = 0;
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
            if self.suggest_busy || code.trim().is_empty() || code.as_ref() == self.suggest_original
            {
                return None;
            }
            let restored = restore_indent(&code, &self.suggest_indent);
            let code: Vec<&str> = restored.lines().collect();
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
        self.close_composer();
    }

    pub(super) fn close_composer(&mut self) {
        // An answer "Ask omp" is still writing goes nowhere now.
        self.suggest_gen += 1;
        self.suggest_busy = false;
        self.suggesting = false;
        self.suggest_rows = 0;
        self.suggest_proposal = None;
        self.suggest_changed = false;
        self.fill_suggest = None;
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
                Err(e) => return self.show_toast(format!("Could not save your draft: {e}"), cx),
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
            self.suggest_proposal = None;
            self.suggest_gen += 1;
            self.suggest_busy = false;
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
        let (indent, text) = editor_code(&code);
        self.suggest_original = text.clone();
        self.suggest_indent = indent;
        self.suggest_proposal = None;
        self.suggest_changed = false;
        self.set_stop(i, rows::Stop::Body(last));
        self.composer_at = Some((step, i, last));
        self.center_note = 4;
        self.composer_from = (first < last).then_some(first);
        self.suggesting = true;
        self.suggest_rows = self.code_rows(&text);
        self.fill_suggest = Some(text);
        self.composing = Some(Field::Suggest);
        self.focus_field = Some(Some(Field::Suggest));
        cx.notify();
    }

    pub(super) fn apply_suggestion(&mut self, cx: &mut Context<Self>) {
        if let Some((text, _)) = self.suggest_proposal.take() {
            self.suggest_rows = self.code_rows(&text);
            self.fill_suggest = Some(text);
            self.composing = Some(Field::Suggest);
            self.focus_field = Some(Some(Field::Suggest));
            cx.notify();
        }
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
    /// following the comment when there is one. Preview before applying.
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
        let Some((k, first, last, code)) = self.suggest_lines() else {
            return;
        };
        let note = self
            .comment_field
            .as_ref()
            .map(|f| f.read(cx).value().trim().to_string())
            .unwrap_or_default();
        let before = self
            .fill_suggest
            .clone()
            .or_else(|| {
                self.suggest_field
                    .as_ref()
                    .map(|f| f.read(cx).value().to_string())
            })
            .unwrap_or_default();
        let path = self.s.hunks[k].path.clone();
        let mut prompt = ai_suggest_prompt(&path, &self.suggest_label(), &code.join("\n"), &note);
        if before != self.suggest_original {
            prompt.push_str(&format!("\nReviewer's draft to refine:\n{before}"));
        }
        let lines = &self.s.hunks[k].lines;
        let context = lines[first.saturating_sub(24)..(last + 25).min(lines.len())]
            .iter()
            .filter(|l| l.new_no.is_some())
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        prompt.push_str(&format!(
            "\nSurrounding code for context only, do not replace these other lines:\n{context}"
        ));
        let (key, cwd) = (self.s.key.clone(), self.s.repo.clone());
        let agent_slot = self.ask_agent.clone();
        self.suggest_proposal = None;
        self.suggest_busy = true;
        let turn = self.suggest_gen;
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
                        let s = c
                            .session_with_model(&cwd, crate::settings::agent_model().as_deref())
                            .map_err(|e| e.0)?;
                        *slot = Some((key.clone(), c.clone(), s));
                        c
                    }
                }
            };
            // Its own session: the request stays out of the Ask history.
            let session = client
                .session_with_model(&cwd, crate::settings::agent_model().as_deref())
                .map_err(|e| e.0)?;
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
                // Stopped with esc, or the comment was closed.
                if view.suggest_gen != turn || view.composer_at.is_none() {
                    return;
                }
                view.suggest_busy = false;
                match result.map(|a| proposal(&a)) {
                    Ok(Some((code, why))) if view.suggesting => {
                        if view
                            .suggest_field
                            .as_ref()
                            .is_some_and(|f| f.read(cx).value().as_ref() != before)
                        {
                            view.show_toast(
                                "Your edits were kept. Request a new suggestion to try again."
                                    .into(),
                                cx,
                            );
                            return;
                        }
                        let code = strip_indent(&code, &view.suggest_indent);
                        if code == before || code == view.suggest_original {
                            view.show_toast("The agent proposed no change.".into(), cx);
                        } else {
                            view.suggest_proposal = Some((code, why));
                            view.center_note = 4;
                        }
                    }
                    Ok(_) => view.show_toast(
                        "No complete replacement code block was returned. Your draft is unchanged."
                            .into(),
                        cx,
                    ),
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

fn strip_indent(code: &str, indent: &str) -> String {
    code.split('\n')
        .map(|l| l.strip_prefix(indent).unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

fn editor_code(lines: &[String]) -> (String, String) {
    let mut prefix = lines.iter().find(|l| !l.trim().is_empty()).map_or("", |l| {
        &l[..l.len() - l.trim_start_matches([' ', '\t']).len()]
    });
    for l in lines.iter().filter(|l| !l.is_empty()) {
        while !l.starts_with(prefix) {
            prefix = &prefix[..prefix.len() - 1];
        }
    }
    (prefix.into(), strip_indent(&lines.join("\n"), prefix))
}

fn restore_indent(code: &str, indent: &str) -> String {
    code.lines()
        .map(|l| {
            if l.is_empty() {
                String::new()
            } else {
                format!("{indent}{l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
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
         {goal}\n\nExplain the proposed change in one short sentence, then give only the replacement lines in one fenced code block, keeping indentation."
    )
}

fn proposal(answer: &str) -> Option<(String, String)> {
    let (why, block) = answer.split_once("```")?;
    block.split_once("```")?;
    let code = extract_code(answer)?;
    Some((code, why.trim().to_owned()))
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

/// Count explicit and wrapped lines, including a new empty line under the caret.
fn text_rows(text: &str, cols: usize) -> u8 {
    let rows: usize = text
        .split('\n')
        .map(|line| line.chars().count().div_ceil(cols.max(20)).max(1))
        .sum();
    rows.min(12) as u8
}

impl AppView {
    /// Rows of the suggestion's code box for `code` (1 to 12, wrapped lines
    /// counted).
    pub(super) fn code_rows(&self, code: &str) -> u8 {
        let width = f32::from(self.scroll.bounds().size.width);
        // The field's text column: the composer's 14 px margin, the card's
        // 10 px padding, the field's 10 px padding and border on each side,
        // in the code font (monospace is ~0.6 em a character). The old guess
        // of 9 px a character and 100 px of padding gave a line that fits a
        // second, empty row (UI review 2026-12-16). Before the diff is laid
        // out there is no width: one row a line.
        let room = width - 2. * (14. + 10. + 10. + 1.);
        let cols = (room / (f32::from(diffview::code_px()) * 0.6)).floor() as usize;
        text_rows(code, if cols == 0 { usize::MAX } else { cols })
    }

    /// The composer's height: the comment and the suggestion box when open.
    pub(super) fn composer_height(&self) -> f32 {
        rows::composer_h(self.composer_lines)
            + if self.suggesting {
                rows::suggest_box_h(self.suggest_rows, self.suggest_original.lines().count())
                    + if let Some((code, _)) = &self.suggest_proposal {
                        rows::proposal_h(code)
                    } else {
                        0.
                    }
            } else {
                0.
            }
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
    fn comment_starts_small_and_grows_with_wraps_and_newlines() {
        assert_eq!(text_rows("", 40), 1);
        assert_eq!(text_rows("a\n", 40), 2);
        assert_eq!(text_rows(&"x".repeat(80), 40), 2);
        assert_eq!(text_rows(&"x\n".repeat(50), 40), 12);
    }

    #[test]
    fn draft_preview_keeps_the_reason_and_both_versions_of_the_code() {
        use crate::markdown::{Block, parse, show_replaced};
        let replacement = suggestion_block(&["    return 2;"]);
        for reason in ["", "Check the limit.\n\n"] {
            let body = format!("{reason}{replacement}");
            let shown = parse(&show_replaced(&body, &["    return 1;".to_string()]));
            assert_eq!(shown.len(), 1 + usize::from(!reason.is_empty()));
            assert!(matches!(shown.last(),Some(Block::Suggestion {old,new})
                if old==&["    return 1;"] && new==&["    return 2;"]));
        }
    }

    #[test]
    fn suggestion_keeps_relative_indent_and_blank_lines() {
        let src = "\tif ok {\n\t  run();\n\n\t}";
        let (indent, shown) = editor_code(&src.lines().map(str::to_string).collect::<Vec<_>>());
        assert_eq!(shown, "if ok {\n  run();\n\n}");
        assert_eq!(restore_indent(&shown, &indent), src);
        assert_eq!(strip_indent("    changed();", "    "), "changed();");
    }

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
    fn preview_requires_complete_code_and_keeps_reason_separate() {
        assert_eq!(
            proposal("Use a guard.\n```rs\nif ok {}\n```"),
            Some(("if ok {}".into(), "Use a guard.".into()))
        );
        assert!(proposal("No change needed.").is_none());
        assert!(proposal("```rs\npartial").is_none());
        assert_eq!(text_rows("one\n\n", 80), 3);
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
