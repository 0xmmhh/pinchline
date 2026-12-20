use super::*;

impl AppView {
    /// "Copy as AI prompt": what to fix, as plain text for a coding agent.
    /// Line comments (`path:line — text`) join this with T-080.
    pub(super) fn agent_handoff(&self, cx: &Context<Self>) -> String {
        let what = match &self.s.pr {
            Some(d) => format!("{} — {}", d.pr.key(), d.title),
            None => format!("{} ({})", self.s.branch, self.s.target),
        };
        let verdict = self
            .verdict_text
            .as_ref()
            .map(|v| v.read(cx).value().trim().to_string())
            .unwrap_or_default();
        let p = self.progress();
        let mut out = format!(
            "Review of {what}\n{} of {} changes reviewed.\n",
            p.approved, p.total
        );
        if !verdict.is_empty() {
            out.push_str(&format!("\n{verdict}\n"));
        }
        let comments: Vec<String> = self
            .s
            .drafts()
            .iter()
            .filter_map(|d| {
                let (i, _) = self.s.draft_pos(d)?;
                Some(format!("{}:{} — {}", self.s.hunks[i].path, d.line, d.text))
            })
            .collect();
        if !comments.is_empty() {
            out.push_str("\nLine comments:\n");
            for c in comments {
                out.push_str(&format!("- {c}\n"));
            }
        }
        out
    }

    /// What the Submit tab says was sent: the review just sent from here,
    /// else your latest one on GitHub (T-117), unless you chose to write
    /// another.
    pub(super) fn sent_view(&self) -> Option<Submitted> {
        let pr = &self.s.pr.as_ref()?.pr;
        if self.again.as_ref() == Some(pr) {
            return None;
        }
        // A review left unsent on github.com is not finished: the form,
        // which says it goes out with the next verdict (user, 2026-12-13).
        if self.unsent_comments().is_some() {
            return None;
        }
        let round = self.round.as_ref().filter(|r| r.pr == *pr);
        // You went through everything pushed since your review: the old
        // verdict card steps aside for the form, to give a new one (T-144).
        if round
            .is_some_and(|r| !r.new.is_empty() && r.new.iter().all(|id| self.approved.contains(id)))
        {
            return None;
        }
        let local = self.submitted.as_ref().filter(|x| x.pr == *pr);
        match (local, round) {
            (Some(x), r) => Some(Submitted {
                commits: r.map_or(0, |r| r.commits),
                new: r.map_or(0, |r| r.new.len()),
                ..x.clone()
            }),
            (None, Some(r)) => Some(Submitted {
                pr: pr.clone(),
                event: match r.review.state.as_str() {
                    "APPROVED" => "APPROVE",
                    "CHANGES_REQUESTED" => "REQUEST_CHANGES",
                    _ => "COMMENT",
                }
                .to_string(),
                comments: None,
                notice: None,
                at: Some(r.review.submitted_at.clone()),
                commits: r.commits,
                new: r.new.len(),
            }),
            (None, None) => None,
        }
    }

    /// Submit the verdict text and every held comment as one GitHub review
    /// (T-082). The own-PR rule turns an approval into a comment.
    pub(super) fn submit_review(&mut self, verdict: git::Verdict, cx: &mut Context<Self>) {
        let Some(d) = self.s.pr.clone() else {
            return;
        };
        if self.submitting.is_some() {
            return;
        }
        if self.detail.as_ref().is_some_and(|latest| {
            latest.pr == d.pr && (latest.head_sha != d.head_sha || latest.base_sha != d.base_sha)
        }) {
            self.show_toast(
                "The PR changed. Review the latest diff before submitting.".into(),
                cx,
            );
            return;
        }
        let body = self
            .verdict_text
            .as_ref()
            .map(|v| v.read(cx).value().trim().to_string())
            .unwrap_or_default();
        let drafts = match &self.s.store {
            Some(store) => match store.drafts(&self.s.key) {
                Ok(drafts) => drafts,
                Err(err) => {
                    self.show_toast(format!("Could not load drafts: {err}"), cx);
                    return;
                }
            },
            None => Vec::new(),
        };
        let mut comments = Vec::with_capacity(drafts.len());
        let mut sent_ids = Vec::with_capacity(drafts.len());
        for draft in drafts {
            let Some((i, _)) = self.s.draft_pos(&draft) else {
                self.nav.set_tab(Tab::Verdict);
                self.show_toast("Resolve unmatched drafts before submitting.".into(), cx);
                return;
            };
            sent_ids.extend(draft.id);
            comments.push(git::ReviewComment {
                path: self.s.hunks[i].path.clone(),
                side: if draft.side == "old" {
                    git::Side::Old
                } else {
                    git::Side::New
                },
                line: draft.line,
                body: draft.text,
                start: draft.start.map(|(side, line)| {
                    let side = if side == "old" {
                        git::Side::Old
                    } else {
                        git::Side::New
                    };
                    (side, line)
                }),
            });
        }
        let store = self.s.store.clone();
        let key = self.s.key.clone();
        self.submitting = Some(verdict);
        self.composing = None;
        self.focus_field = Some(None);
        let sent_pr = d.pr.clone();
        // Dev: `PINCHLINE_SUBMIT_DRY=1` acts as if GitHub took the review and
        // sends nothing (demo recordings of the whole review on a real PR).
        let dry = std::env::var_os("PINCHLINE_SUBMIT_DRY").is_some();
        let job = cx.background_executor().spawn(async move {
            if dry {
                std::thread::sleep(std::time::Duration::from_millis(600));
                let (effective, notice) = git::resolve_verdict(d.viewer_is_author, verdict);
                return Ok(git::SubmittedReview {
                    event: match effective {
                        git::EffectiveVerdict::Approve => "APPROVE",
                        git::EffectiveVerdict::RequestChanges => "REQUEST_CHANGES",
                        git::EffectiveVerdict::Comment => "COMMENT",
                    }
                    .to_string(),
                    notice: notice.map(str::to_string),
                    comment_count: comments.len(),
                    joined: 0,
                });
            }
            GithubRest::new(SystemRunner).submit_review(
                &d.pr,
                &d.head_sha,
                d.viewer_is_author,
                verdict,
                &body,
                &comments,
            )
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                view.submitting = None;
                let msg = match result {
                    Ok(done) => {
                        if let Some(store) = &store {
                            for id in sent_ids {
                                if let Err(err) = store.delete_draft(&key, id) {
                                    view.show_toast(
                                        format!(
                                            "Review sent, but a draft could not be cleared: {err}"
                                        ),
                                        cx,
                                    );
                                    return;
                                }
                            }
                        }
                        if view.s.key == key {
                            view.clear_verdict = true;
                        }
                        view.submitted = Some(Submitted {
                            pr: sent_pr,
                            event: done.event.clone(),
                            comments: Some(done.comment_count),
                            notice: done.notice.clone(),
                            at: None,
                            commits: 0,
                            new: 0,
                        });
                        view.again = None;
                        view.round_refresh = true;
                        // It leaves "Waiting for you" on GitHub's side.
                        view.refresh_queue(cx);
                        let mut m = format!(
                            "Review submitted: {} with {} comment{}",
                            done.event.to_lowercase().replace('_', " "),
                            done.comment_count,
                            if done.comment_count == 1 { "" } else { "s" }
                        );
                        if done.joined > 0 {
                            m.push_str(&format!(
                                ", {} of them from your unsent review on github.com",
                                done.joined
                            ));
                        }
                        view.unsent = None;
                        if let Some(n) = done.notice {
                            m.push_str(&format!(" ({n})"));
                        }
                        view.load_conversation(cx);
                        m
                    }
                    Err(e) => format!("Could not submit: {e}"),
                };
                view.show_toast(msg, cx);
            });
        })
        .detach();
    }

    /// The Verdict tab (T-081, v1-15/v1-16): hunks to go, what you went
    /// through (donut + Looks good / Read / Not seen), CI checks, and the
    /// verdict text with "Copy as AI prompt".
    /// The Submit tab after the review went out (T-116): what was sent,
    /// and where to go next.
    pub(super) fn render_sent(&self, x: &Submitted) -> gpui::Div {
        let t = &self.theme;
        let author = self
            .s
            .pr
            .as_ref()
            .map_or(String::new(), |d| d.author.clone());
        let (icon, color, title) = match x.event.as_str() {
            "APPROVE" => (Icon::Check, t.colors.success, "Review approved"),
            "REQUEST_CHANGES" => (Icon::X, t.colors.deletion, "Changes requested"),
            _ => (Icon::MessageSquare, t.colors.ink, "Comment posted"),
        };
        let with = match x.comments {
            None | Some(0) => String::new(),
            Some(1) => " with 1 line comment".to_string(),
            Some(n) => format!(" with {n} line comments"),
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let sent_line = match &x.at {
            Some(at) => format!("Sent {}{with}.", queue::relative_time(at, now)),
            None => format!("Sent{with}. GitHub lets {author} know."),
        };
        // T-117: the author pushed after your review.
        let news = (x.commits > 0).then(|| {
            let commits = match x.commits {
                1 => "1 commit".to_string(),
                n => format!("{n} commits"),
            };
            let changes = match x.new {
                0 => "none of the changes you saw".to_string(),
                1 => "1 change".to_string(),
                n => format!("{n} changes"),
            };
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(14.))
                .py(px(10.))
                .rounded(px(crate::settings::rr(10.)))
                .bg(rgba(components::with_alpha(t.colors.brand, 0x1a)))
                .border_1()
                .border_color(rgba(components::with_alpha(t.colors.brand, 0x55)))
                .text_size(crate::components::fs(15.))
                .child(components::icon(Icon::RefreshCw, 16., t.colors.brand))
                .child(format!(
                    "{author} pushed {commits} since your review, touching {changes}."
                ))
        });
        self.card()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(
                        div()
                            .size(px(44.))
                            .flex_none()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgba(components::with_alpha(color, 0x26)))
                            .child(components::icon(icon, 22., color)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(crate::components::fs(22.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(crate::components::fs(15.))
                                    .text_color(rgb(t.colors.muted))
                                    .child(sent_line),
                            )
                            .children(x.notice.as_ref().map(|n| {
                                div()
                                    .text_size(crate::components::fs(14.))
                                    .text_color(rgb(t.colors.faint))
                                    .child(n.clone())
                            })),
                    ),
            )
            .children(news)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(10.))
                    // With new changes, reviewing them is the next thing.
                    .when(x.new > 0, |d| {
                        d.child(
                            components::button(
                                t,
                                "sent-new",
                                ButtonKind::Primary,
                                Some(Icon::ArrowRight),
                                "Review the new changes",
                                Some("↵"),
                            )
                            .on_click(|_, w, cx| {
                                crate::chrome::send(w, Box::new(ReviewAgainBtn), cx)
                            }),
                        )
                    })
                    .child(
                        components::button(
                            t,
                            "sent-queue",
                            if x.new > 0 {
                                ButtonKind::Secondary
                            } else {
                                ButtonKind::Primary
                            },
                            Some(Icon::Inbox),
                            "Back to the queue",
                            // `q` goes back one level (the code), not here.
                            None,
                        )
                        .on_click(chrome::back_to_queue),
                    )
                    .child(
                        components::button(
                            t,
                            "sent-github",
                            ButtonKind::Secondary,
                            Some(Icon::Github),
                            "Open on GitHub",
                            Some(&self.kl(KeyAction::OpenOnGithub)),
                        )
                        .on_click(|_, w, cx| crate::chrome::send(w, Box::new(OpenGithubBtn), cx)),
                    )
                    .when(x.new == 0, |d| {
                        d.child(
                            components::button(
                                t,
                                "sent-again",
                                ButtonKind::Ghost,
                                None,
                                "Write another review",
                                Some("↵"),
                            )
                            .on_click(|_, w, cx| {
                                crate::chrome::send(w, Box::new(ReviewAgainBtn), cx)
                            }),
                        )
                    }),
            )
    }

    /// The comments of your unsent review on github.com, if you have one.
    pub(super) fn unsent_comments(&self) -> Option<usize> {
        let (pr, n) = self.unsent.as_ref()?;
        (self.s.pr.as_ref()?.pr == *pr).then_some(*n)
    }

    fn review_draft(
        &self,
        i: usize,
        draft: &store::Draft,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let t = &self.theme;
        let (k, line) = self.s.draft_pos(draft)?;
        let h = &self.s.hunks[k];
        let file = h.path.rsplit('/').next().unwrap_or(&h.path);
        let no = h.lines.get(line).and_then(|l| l.new_no.or(l.old_no));
        let at = match no {
            Some(n) => match &draft.start {
                Some((_, first)) if *first != n => format!("{file}:{first}–{n}"),
                _ => format!("{file}:{n}"),
            },
            None => file.to_string(),
        };
        let draft_id = draft.id;
        let blocks = markdown::parse(&self.draft_body(draft, k, line));
        let is_suggestion = blocks
            .iter()
            .any(|b| matches!(b, markdown::Block::Suggestion { .. }));
        let target = self.s.steps.iter().enumerate().find_map(|(step, st)| {
            st.hunks
                .iter()
                .position(|&id| id == k)
                .map(|pos| (step, pos))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(6.))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(crate::settings::rr(8.)))
                .bg(rgba(t.colors.glass_subtle))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(components::fs(13.))
                        .text_color(rgb(t.colors.muted))
                        .child(if is_suggestion {
                            "Suggestion"
                        } else {
                            "Comment"
                        })
                        .child(div().flex_1())
                        .child(
                            div()
                                .id(("review-draft", i))
                                .min_w_0()
                                .truncate()
                                .when_some(target, |d, (step, pos)| {
                                    d.cursor_pointer()
                                        .text_color(rgb(t.colors.ink))
                                        .tooltip(components::tooltip(
                                            t,
                                            &format!("Open {}", h.path),
                                            None,
                                        ))
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            if v.composing == Some(Field::Verdict) {
                                                v.composing = None;
                                                v.focus_field = Some(None);
                                            }
                                            v.jump_to_note(step, pos, line);
                                            if let Some(id) = draft_id {
                                                let key = format!("draft{id}");
                                                v.hidden_comments.remove(&key);
                                                v.expanded_comments
                                                    .insert(rows::earlier_key(k, line));
                                                v.annotation = Some(key);
                                                v.frame_cards.borrow_mut().clear();
                                            }
                                            cx.notify();
                                        }))
                                })
                                .child(at),
                        ),
                )
                .child(self.render_markdown_with(&blocks, t.colors.ink)),
        )
    }

    pub(super) fn render_verdict(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let p = self.progress();
        let drafts = self.s.drafts();
        let held = drafts.len();
        let unmatched = drafts
            .iter()
            .filter(|draft| self.s.draft_pos(draft).is_none());
        let included = held - unmatched.clone().count();
        let label = |text: &str| {
            div()
                .text_size(crate::components::fs(13.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(t.colors.faint))
                .child(text.to_owned())
        };
        let short = self.win_h < 560.;
        let own = self.s.pr.as_ref().is_some_and(|d| d.viewer_is_author);
        let notes = match held {
            0 => "no line comments".to_string(),
            1 => "your 1 line comment".to_string(),
            n => format!("your {n} line comments"),
        };
        let (verdict_title, verdict_about) = if own {
            (
                "Your own pull request",
                format!(
                    "GitHub does not let you approve your own pull request. Post {notes} as a \
                     comment, or copy them as a prompt and let your coding agent fix them."
                ),
            )
        } else {
            ("Finish your review", String::new())
        };
        // Subtract the workspace inset, frame, inner padding and action bar.
        let room = self.review_width() - 52.;
        let label_width = |text| {
            components::text_width(
                cx,
                text,
                components::fs(scale::text("md").0),
                gpui::FontWeight::MEDIUM,
            ) + 2. * scale::CONTROL_PADDING
        };
        let buttons = [
            ("Comment", "⌥⌘↵"),
            ("Request changes", "⇧⌘↵"),
            ("Approve", "⌘↵"),
        ];
        let row_width = buttons
            .iter()
            .map(|(label, key)| {
                label_width(label) + components::keycap_width(cx, key) + scale::spacing(1.5)
            })
            .sum::<f32>()
            + 24.;
        let stacked = !own && room < row_width;
        let vertical = stacked && room < label_width("Request changes") * 2. + 12.;
        let submit = |id: &'static str, kind, text: &str, key: &str| {
            components::button(t, id, kind, None, text, (!stacked).then_some(key))
                .justify_center()
                .when(stacked, |d| d.w_full())
        };
        let actions = self.s.pr.as_ref().map(|_| {
            if let Some(verdict) = self.submitting {
                let label = match verdict {
                    git::Verdict::Approve => "Sending approval…",
                    git::Verdict::RequestChanges => "Requesting changes…",
                    git::Verdict::Comment => "Posting comment…",
                };
                return div()
                    .h(px(if stacked { 66. } else { 36. }))
                    .flex()
                    .items_center()
                    .text_color(rgb(t.colors.muted))
                    .child(format!("{} {label}", components::spinner()));
            }
            let comment = submit(
                "submit-comment",
                ButtonKind::Secondary,
                "Comment",
                if own { "⌘↵" } else { "⌥⌘↵" },
            )
            .on_click(|_, w, cx| crate::chrome::send(w, Box::new(SubmitComment), cx));
            if own {
                return div().flex().justify_end().child(comment);
            }
            let changes = submit(
                "submit-changes",
                ButtonKind::Danger,
                "Request changes",
                "⇧⌘↵",
            )
            .on_click(|_, w, cx| crate::chrome::send(w, Box::new(SubmitRequestChanges), cx));
            let approve = div()
                .id("submit-approve")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap(px(scale::spacing(1.5)))
                .h(px(scale::CONTROL_MD))
                .px(px(scale::CONTROL_PADDING))
                .rounded(px(crate::settings::rr(8.)))
                .cursor_pointer()
                .text_size(components::fs(scale::text("md").0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .bg(rgb(t.colors.ink))
                .text_color(rgb(t.colors.surface))
                .hover(|d| d.opacity(0.9))
                .child("Approve")
                .when(!stacked, |d| {
                    d.child(
                        components::keycap_in(t, "⌘↵", t.colors.surface)
                            .bg(rgba(components::with_alpha(t.colors.surface, 0x18))),
                    )
                })
                .on_click(|_, w, cx| crate::chrome::send(w, Box::new(SubmitApprove), cx));
            div()
                .flex()
                .w_full()
                .justify_end()
                .gap(px(8.))
                .when(stacked, |d| d.flex_col())
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .when(stacked, |d| d.w_full())
                        .when(vertical, |d| d.flex_col())
                        .child(
                            div()
                                .when(stacked && !vertical, |d| d.flex_1())
                                .child(comment),
                        )
                        .child(
                            div()
                                .when(stacked && !vertical, |d| d.flex_1())
                                .child(changes),
                        ),
                )
                .child(approve)
        });
        let verdict_form = div().flex().flex_col().p(px(if short { 5. } else { 14. }))
            .gap(px(if short { 4. } else { 12. }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(components::fs(21.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(verdict_title),
                    )
                    .when(!verdict_about.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(crate::components::fs(14.))
                                .text_color(rgb(t.colors.muted))
                                .child(verdict_about),
                        )
                    }),
            )
            // A review started on github.com and left unsent goes out with
            // this one: GitHub keeps one per person (user, 2026-12-13).
            .when_some(self.unsent_comments(), |d, n| {
                d.child(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(crate::settings::rr(8.)))
                        .bg(rgba(components::with_alpha(t.colors.note_fg, 0x1f)))
                        .text_size(crate::components::fs(14.))
                        .text_color(rgb(t.colors.ink))
                        .child(format!(
                            "You started a review on github.com and left it unsent ({}). \
                             It goes out together with this one.",
                            match n {
                                0 => "no comments yet".to_string(),
                                1 => "1 comment".to_string(),
                                n => format!("{n} comments"),
                            }
                        )),
                )
            })
            // What goes out with it, before you press anything (UI review
            // 2026-12-15, J): the held comments, each with its line, and
            // the changes not marked reviewed yet.
            .when(!p.is_complete(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(crate::settings::rr(8.)))
                        .bg(rgba(components::with_alpha(t.colors.note_fg, 0x1f)))
                        .text_size(crate::components::fs(14.))
                        .text_color(rgb(t.colors.ink))
                        .child(div().size(px(7.)).rounded_full().bg(rgb(t.colors.note_fg)))
                        .flex_wrap()
                        .child(match p.total.saturating_sub(p.approved){1=>"1 change left".into(),n=>format!("{n} changes left")})
                        .child(div().id("remaining").cursor_pointer().text_color(rgb(t.colors.ink)).child("Review first →").on_click(|_,w,cx|crate::chrome::send(w,Box::new(FirstUnreviewed),cx))),
                )
            })
            .when(included > 0, |d| {
                d.child(label(&format!("Included in this review ({included})")))
                    .child(div().flex().flex_none().flex_col().gap(px(8.))
                    .children(drafts.iter().enumerate().filter_map(|(i, draft)| {
                        self.review_draft(i, draft, cx)
                    })))
            })
            .child(div().flex().items_center().justify_between()
                .child(label("Message (optional)"))
                .child(if self.composing == Some(Field::Verdict) {
                    self.act_btn("verdict-cancel", "esc", "cancel writing", || Box::new(CancelAct))
                } else {
                    self.shortcut_button("verdict-write", "↵", "write").on_click(cx.listener(|this,_,_,cx| {
                        this.composing = Some(Field::Verdict);
                        this.focus_field = Some(Some(Field::Verdict));
                        cx.notify();
                    }))
                }))
            .when_some(self.verdict_text.as_ref(), |d, v| d.child(Textarea::new(v)))
            .children(unmatched.map(|draft| {
                div().flex().flex_col().gap(px(6.)).child(
                    "Unmatched draft — its original line is no longer in this diff. This review cannot be submitted while the draft is unmatched.",
                 ).child(self.render_markdown(&markdown::parse(&draft.text)))
            }));
        // Keep the entire verdict row reachable even with many drafts.
        let controls = div()
            .flex()
            .when(own && room < 430., |d| d.flex_col())
            .items_center()
            .gap(px(8.))
            // Your own PR: hand what reviewers asked for to a coding
            // agent. On someone else's PR it has no use (T-116).
            .when(own, |d| {
                d.child(
                    components::button(
                        t,
                        "copy-for-agent",
                        ButtonKind::Ghost,
                        Some(Icon::Bot),
                        "Copy as AI prompt",
                        Some(&self.kl(KeyAction::CopyForAgent)),
                    )
                    .on_click(|_, w, cx| crate::chrome::send(w, Box::new(CopyForAgentBtn), cx)),
                )
            })
            .when_some(actions, |d, a| {
                d.child(a.min_w_0().when(own && room >= 430., |d| d.flex_1()))
            });
        let sent = self.sent_view();
        let (verdict, footer) = match &sent {
            Some(x) if held == 0 => (self.render_sent(x), None),
            _ => (
                verdict_form,
                Some(
                    controls
                        .flex_none()
                        .py(px(8.))
                        .px(px(6.))
                        .border_t_1()
                        .border_color(rgba(t.colors.hairline)),
                ),
            ),
        };
        // A scroll container in a flex column needs `min_h_0`, and its cards
        // must not shrink, or nothing overflows and nothing scrolls.
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("verdict")
                    .track_scroll(&self.verdict_scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .pb(px(24.))
                    .child(verdict.flex_none()),
            )
            .children(footer)
    }
}
