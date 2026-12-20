use super::*;

fn pr_from_queue_link(input: &str) -> Option<git::PrRef> {
    let path = input.trim().strip_prefix("https://github.com/")?;
    let path = path.split(['?', '#']).next()?.trim_end_matches('/');
    let mut parts = path.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    if parts.next()? != "pull" {
        return None;
    }
    let number = parts.next()?.parse().ok()?;
    let valid = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    if number == 0
        || !valid(owner)
        || !valid(repo)
        || !matches!(parts.next(), None | Some("files" | "commits" | "checks"))
        || parts.next().is_some()
    {
        return None;
    }
    Some(git::PrRef::new(owner, repo, number))
}

#[test]
fn queue_link_opens_the_pr_from_a_files_url() {
    assert_eq!(
        pr_from_queue_link(" https://github.com/octo/my-repo/pull/42/files?x=1#diff-example "),
        Some(git::PrRef::new("octo", "my-repo", 42)),
    );
    assert!(pr_from_queue_link("https://github.com.example/octo/my-repo/pull/42").is_none());
    assert!(pr_from_queue_link("https://github.com/octo/my-repo/issues/42").is_none());
    assert!(pr_from_queue_link("#42").is_none());
}

impl AppView {
    /// Threads on lines in the Comments timeline: (item index, the id to
    /// reply to, "path:line").
    pub(super) fn thread_places(&self) -> Vec<(usize, Option<u64>, String)> {
        let Some((_, entries)) = &self.conversation else {
            return Vec::new();
        };
        crate::timeline::timeline(entries)
            .iter()
            .enumerate()
            .filter_map(|(i, item)| match item {
                crate::timeline::Item::Thread {
                    path,
                    line,
                    entries,
                } => {
                    let id = entries.iter().find_map(|e| match &e.kind {
                        git::EntryKind::Inline { id, .. } => *id,
                        _ => None,
                    });
                    let place = line.map_or(path.to_string(), |l| format!("{path}:{l}"));
                    Some((i, id, place))
                }
                _ => None,
            })
            .collect()
    }

    /// The conversation of the PR under review: from the cache at once,
    /// then from GitHub in the background.
    pub(super) fn load_conversation(&mut self, cx: &mut Context<Self>) {
        self.fetch_conversation(false, cx);
    }

    /// Reload the open PR's comments and reviews. With `announce`, what
    /// others added since the last load is said in a toast (T-121).
    pub(super) fn fetch_conversation(&mut self, announce: bool, cx: &mut Context<Self>) {
        let Some(pr) = self.s.pr.as_ref().map(|d| d.pr.clone()) else {
            return;
        };
        // Dev: a long made-up conversation instead of GitHub's (T-115).
        if crate::worst::enabled() {
            self.conversation = Some((pr, crate::worst::conversation()));
            self.conversation_error = None;
            return;
        }
        if let Some(n) = std::env::var("PINCHLINE_MOCK_COMMENTS")
            .ok()
            .and_then(|n| n.parse().ok())
        {
            self.conversation = Some((pr, crate::timeline::mock(n)));
            self.conversation_error = None;
            return;
        }
        if self.conversation.as_ref().is_none_or(|(p, _)| *p != pr) {
            self.conversation = JsonCache::new(JsonCache::default_dir())
                .load::<Vec<git::Entry>>(&git::conversation_key(&pr))
                .map(|c| (pr.clone(), c.value));
        }
        // The threads' states as last seen, so a resolved one does not
        // first draw open and then fold (UI review 2026-12-15, I).
        if self.threads.as_ref().is_none_or(|(p, _)| *p != pr) {
            self.threads = JsonCache::new(JsonCache::default_dir())
                .load::<HashMap<u64, git::ReviewThread>>(&git::threads::threads_key(&pr))
                .map(|c| (pr.clone(), c.value));
        }
        self.conversation_error = None;
        let fetch_pr = pr.clone();
        let asked = Instant::now();
        let fetch = cx.background_executor().spawn(async move {
            let gh = GithubRest::new(SystemRunner);
            let me = if announce { my_login(&gh) } else { None };
            // Resolved or not comes from GraphQL; without it the comments
            // still show (T-225).
            let threads = gh.review_threads(&fetch_pr).ok();
            // A review you started on github.com and left unsent goes out
            // with Finish review: say so there (user, 2026-12-13).
            let unsent = gh.pending_review(&fetch_pr).ok().flatten();
            gh.conversation(&fetch_pr).map(|e| (e, me, threads, unsent))
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |view, cx| {
                if view.s.pr.as_ref().is_none_or(|d| d.pr != pr) {
                    return;
                }
                match result {
                    Ok((mut entries, me, threads, unsent)) => {
                        // GitHub's list leaves your unsent comments out:
                        // the diff shows them, marked Pending (not cached).
                        let unsent_entries = unsent
                            .as_ref()
                            .map(|u| u.entries.clone())
                            .unwrap_or_default();
                        view.unsent = unsent.map(|u| (pr.clone(), u.comments));
                        if let Some(mut threads) = threads {
                            if let Some((p, old)) = &view.threads
                                && *p == pr
                            {
                                for (id, at) in &view.threads_changed {
                                    if *at > asked
                                        && let Some(t) = old.get(id)
                                    {
                                        threads.insert(*id, t.clone());
                                    }
                                }
                            }
                            let _ = JsonCache::new(JsonCache::default_dir())
                                .save(&git::threads::threads_key(&pr), &threads);
                            view.threads = Some((pr.clone(), threads));
                            view.frame_cards.borrow_mut().clear();
                        }
                        let _ = JsonCache::new(JsonCache::default_dir())
                            .save(&git::conversation_key(&pr), &entries);
                        if !unsent_entries.is_empty() {
                            entries.extend(unsent_entries);
                            entries.sort_by(|a, b| a.created_at.cmp(&b.created_at));
                        }
                        let before = view
                            .conversation
                            .as_ref()
                            .filter(|(p, _)| *p == pr)
                            .map(|(_, e)| e.clone());
                        if let (true, Some(before)) = (announce, before)
                            && let Some(msg) = activity_toast(&before, &entries, me.as_deref())
                        {
                            view.show_toast(msg, cx);
                        }
                        view.conversation = Some((pr, entries));
                    }
                    Err(err) => view.conversation_error = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The review thread that comment `id` starts, for the open PR.
    pub(super) fn thread_of(&self, id: u64) -> Option<&git::ReviewThread> {
        let (pr, threads) = self.threads.as_ref()?;
        (self.s.pr.as_ref().map(|d| &d.pr) == Some(pr))
            .then(|| threads.get(&id))
            .flatten()
    }

    /// `⇧X`: the thread on the cursor line (Code) or the one picked with
    /// `]t` (Conversation).
    pub(super) fn resolve_key(&mut self, cx: &mut Context<Self>) {
        let id = match self.nav.screen {
            Screen::Workspace {
                tab: Tab::Conversation,
                ..
            } => {
                let places = self.thread_places();
                // Nothing picked: the first thread in view, picked now so
                // you see which one changed (user, 2026-12-13).
                let pick = self.thread_sel.or_else(|| {
                    let offset = usize::from(self.conversation_error.is_some());
                    let top = self.conv_scroll.top_item().saturating_sub(offset);
                    places
                        .iter()
                        .position(|(item, ..)| *item >= top)
                        .or_else(|| places.len().checked_sub(1))
                });
                let Some(i) = pick else {
                    return self.show_toast("No comment threads on this pull request".into(), cx);
                };
                self.thread_sel = Some(i);
                places.get(i).and_then(|(_, id, _)| *id)
            }
            _ => match self.comment_at_cursor() {
                Some((key, _)) if key.starts_with("draft") => {
                    return self.show_toast(
                        "A held comment is not on GitHub yet: it has no thread to resolve".into(),
                        cx,
                    );
                }
                Some((key, _)) => key.strip_prefix("gh").and_then(|id| id.parse().ok()),
                None => {
                    return self.show_toast("No comment thread on this line".into(), cx);
                }
            },
        };
        match id {
            Some(id) => self.toggle_thread(id, cx),
            None => self.show_toast("This thread is not on GitHub yet".into(), cx),
        }
    }

    /// `⇧X` / "Resolve": resolve the thread that comment `id` starts, or
    /// open it again (T-225). Shown at once; put back if GitHub says no.
    pub(super) fn toggle_thread(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(t) = self.thread_of(id).cloned() else {
            return self.show_toast("This comment's thread is not loaded yet".into(), cx);
        };
        let resolve = !t.resolved;
        if !(if resolve {
            t.can_resolve
        } else {
            t.can_unresolve
        }) {
            return self.show_toast(
                "Only the author and people who can write to the repository resolve threads".into(),
                cx,
            );
        }
        let me = self.viewer.clone();
        let set = move |view: &mut Self, resolved: bool, by: Option<String>| {
            if let Some((_, threads)) = view.threads.as_mut()
                && let Some(t) = threads.get_mut(&id)
            {
                t.resolved = resolved;
                t.resolved_by = by;
                t.can_resolve = !resolved;
                t.can_unresolve = resolved;
            }
            view.frame_cards.borrow_mut().clear();
        };
        set(self, resolve, if resolve { me } else { None });
        self.threads_changed.insert(id, Instant::now());
        let node = t.id.clone();
        // Dev: `PINCHLINE_THREADS_DRY=1` changes it here only, GitHub is not
        // asked (to try the key on a real PR without resolving anything).
        let dry = std::env::var_os("PINCHLINE_THREADS_DRY").is_some();
        let job = cx.background_executor().spawn(async move {
            if dry {
                return Ok(resolve);
            }
            GithubRest::new(SystemRunner).set_thread_resolved(&node, resolve)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(now) => {
                        if now != resolve {
                            set(view, t.resolved, t.resolved_by.clone());
                        }
                        let msg = if now {
                            "Resolved on GitHub"
                        } else {
                            "Reopened on GitHub"
                        };
                        view.show_toast(msg.into(), cx);
                    }
                    Err(e) => {
                        set(view, t.resolved, t.resolved_by.clone());
                        view.show_toast(format!("Could not change the thread: {e}"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Post the composer's text as a PR comment (the user pressed ⌘↵), then
    /// reload the conversation.
    pub(super) fn post_reply(&mut self, cx: &mut Context<Self>) {
        let (Some(reply), Some(pr)) = (&self.reply, self.s.pr.as_ref().map(|d| d.pr.clone()))
        else {
            return;
        };
        let body = reply.read(cx).value().to_string();
        if body.trim().is_empty() || self.posting {
            return;
        }
        self.posting = true;
        self.reply_error = None;
        let job_pr = pr.clone();
        // A selected thread gets the reply in it (T-117).
        let thread = self
            .thread_sel
            .and_then(|i| self.thread_places().get(i).and_then(|(_, id, _)| *id));
        let job = cx.background_executor().spawn(async move {
            let gh = GithubRest::new(SystemRunner);
            match thread {
                Some(id) => gh.reply_inline(&job_pr, id, &body),
                None => gh.add_comment(&job_pr, &body),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                view.posting = false;
                if view.s.pr.as_ref().map(|d| &d.pr) != Some(&pr) {
                    return;
                }
                match result {
                    Ok(()) => {
                        view.clear_reply = true;
                        view.composing = None;
                        view.focus_field = Some(None);
                        view.toast = Some((format!("Commented on {}", pr.key()), Instant::now()));
                        view.load_conversation(cx);
                    }
                    Err(err) => view.reply_error = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Composer focus and clearing need the window: done at the start of a frame.
    pub(super) fn sync_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.s.pr.is_some() && self.reply.is_none() {
            self.reply = Some(cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(2, 8)
                    .placeholder("Reply to the conversation…")
            }));
        }
        if self.verdict_text.is_none() {
            self.verdict_text = Some(cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(3, 10)
                    .placeholder("Add a note")
            }));
        }
        if self.ask_field.is_none() {
            let field = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, 6)
                    // ↵ asks, ⇧↵ is a new line (v1-10). The field's own
                    // binding takes ↵ before the view sees it.
                    .submit_on_enter(true)
                    .placeholder("Ask about this line…")
            });
            cx.subscribe(&field, |this, _, ev: &InputEvent, cx| {
                if let InputEvent::PressEnter { shift: false, .. } = ev {
                    this.submit_ask(cx);
                    cx.notify();
                }
            })
            .detach();
            self.ask_field = Some(field);
        }
        if self.ask_draft_anchor.is_some()
            && self
                .ask_field
                .as_ref()
                .is_some_and(|f| f.read(cx).value().trim().is_empty())
        {
            self.ask_draft_anchor = None;
        }
        if let Some(a) = self.ask_field.clone()
            && std::mem::take(&mut self.clear_ask)
        {
            a.update(cx, |r, cx| r.set_value("", window, cx));
        }
        if let Some(question) = self.note_question.take()
            && let Some(field) = self.ask_field.clone()
            && field.read(cx).value().trim().is_empty()
        {
            field.update(cx, |r, cx| r.set_value(question, window, cx));
        }
        if self.agent_field.is_none() {
            let field = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .submit_on_enter(true)
                    .placeholder(agent::acp::DEFAULT_AGENT_CMD)
            });
            cx.subscribe(&field, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.save_agent_cmd(cx);
                    cx.notify();
                }
            })
            .detach();
            self.agent_field = Some(field);
        }
        if let Some(a) = self.agent_field.clone()
            && let Some(text) = self.fill_agent.take()
        {
            a.update(cx, |r, cx| r.set_value(text, window, cx));
        }
        if self.filter_field.is_none() {
            let field = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .submit_on_enter(true)
                    .placeholder("Filter the queue or paste a GitHub PR link")
            });
            cx.subscribe(&field, |this, f, ev: &InputEvent, cx| match ev {
                InputEvent::Change => {
                    let v = f.read(cx).value().to_string();
                    this.queue.set_filter(&v);
                    cx.notify();
                }
                // Enter opens a PR link or returns focus to the filtered list.
                InputEvent::PressEnter { .. } => {
                    this.composing = None;
                    this.focus_field = Some(None);
                    if this.github
                        && let Some(pr) = pr_from_queue_link(f.read(cx).value().as_ref())
                    {
                        this.drop_filter();
                        this.open_and_start(Target::Pr(pr), cx);
                    }
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            self.filter_field = Some(field);
        }
        if let Some(f) = self.filter_field.clone()
            && std::mem::take(&mut self.clear_filter)
        {
            f.update(cx, |r, cx| r.set_value("", window, cx));
        }
        if self.desc_field.is_none() {
            self.desc_field = Some(cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(8, 28)
                    .placeholder("The description of your pull request")
            }));
        }
        if let Some(f) = self.desc_field.clone()
            && let Some(text) = self.fill_desc.take()
        {
            f.update(cx, |r, cx| r.set_value(text, window, cx));
        }
        if self.comment_field.is_none() {
            let field = cx.new(|cx| TextareaState::new(window, cx).placeholder("Write a comment…"));
            // The composer grows with its text, for a suggestion's code (T-224).
            cx.subscribe(&field, |this, f, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let rows = this.composer_rows(f.read(cx).value().as_ref());
                    this.composer_lines = rows;
                    cx.notify();
                }
            })
            .detach();
            self.comment_field = Some(field);
        }
        if self.suggest_field.is_none() {
            let field =
                cx.new(|cx| TextareaState::new(window, cx).placeholder("The code you suggest"));
            cx.subscribe(&field, |this, f, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let text = f.read(cx).value();
                    if this.suggest_proposal.take().is_some() {
                        cx.notify();
                    }
                    let changed = !text.trim().is_empty() && text.as_ref() != this.suggest_original;
                    if changed != this.suggest_changed {
                        this.suggest_changed = changed;
                        cx.notify()
                    }
                    let rows = this.code_rows(text.as_ref());
                    if rows != this.suggest_rows {
                        this.suggest_rows = rows;
                        this.center_note = 4;
                        cx.notify();
                    }
                }
            })
            .detach();
            self.suggest_field = Some(field);
        }
        // With a suggestion the comment is the optional reason for it.
        if self.in_composer()
            && let Some(c) = self.comment_field.clone()
        {
            let range = self.composer_at.and_then(|(step, h, last)| {
                let lines = &self.s.hunks[*self.s.steps.get(step)?.hunks.get(h)?].lines;
                let number = |i: usize| lines.get(i).and_then(|l| l.new_no.or(l.old_no));
                Some(format!(
                    "lines {}–{}",
                    number(self.composer_from?)?,
                    number(last)?
                ))
            });
            let hint = if self.suggesting {
                "Comment (optional)".to_string()
            } else {
                range.map_or_else(|| "Write a comment…".into(), |r| format!("Comment on {r}…"))
            };
            if self.comment_hint != hint {
                self.comment_hint = hint.clone();
                c.update(cx, |r, cx| r.set_placeholder(hint, window, cx));
            }
        }
        if let Some(f) = self.suggest_field.clone()
            && let Some(code) = self.fill_suggest.take()
        {
            self.suggest_changed = !code.trim().is_empty() && code != self.suggest_original;
            f.update(cx, |r, cx| r.set_value(code, window, cx));
            self.center_note = 4;
        }
        if let Some(c) = self.comment_field.clone()
            && let Some(text) = self.fill_comment.take()
        {
            // The text replaces the field's: a clear asked for with it is done.
            self.clear_comment = false;
            c.update(cx, |r, cx| r.set_value(text, window, cx));
        }
        if let Some(reply) = self.reply.clone()
            && std::mem::take(&mut self.clear_reply)
        {
            reply.update(cx, |r, cx| r.set_value("", window, cx));
        }
        if let Some(c) = self.comment_field.clone()
            && std::mem::take(&mut self.clear_comment)
        {
            c.update(cx, |r, cx| r.set_value("", window, cx));
        }
        if let Some(v) = self.verdict_text.clone()
            && std::mem::take(&mut self.clear_verdict)
        {
            v.update(cx, |r, cx| r.set_value("", window, cx));
        }
        // Typed by a PINCHLINE_SCRIPT step (dev); `set_value` sends no Change
        // event, so the queue filter is applied here.
        if let Some(text) = self.script_type.take()
            && let Some(f) = self.composing.and_then(|f| self.field(f).cloned())
        {
            if self.composing == Some(Field::Filter) {
                self.queue.set_filter(&text);
            }
            f.update(cx, |r, cx| r.set_value(text, window, cx));
        }
        match self.focus_field.take() {
            Some(Some(f)) => {
                if let Some(field) = self.field(f).cloned() {
                    field.update(cx, |r, cx| r.focus(window, cx));
                }
            }
            Some(None) => window.focus(&self.focus, cx),
            None => {}
        }
    }

    /// Delete your comment `id` on GitHub (asked first in the app), then
    /// drop it here and read the conversation again.
    pub(super) fn delete_comment(&mut self, id: u64, inline: bool, cx: &mut Context<Self>) {
        self.confirm_delete = None;
        let Some(pr) = self.s.pr.as_ref().map(|d| d.pr.clone()) else {
            return;
        };
        let job = cx
            .background_executor()
            .spawn(async move { GithubRest::new(SystemRunner).delete_comment(&pr, id, inline) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(()) => {
                        if let Some((_, entries)) = view.conversation.as_mut() {
                            entries.retain(|e| e.id != Some(id));
                        }
                        view.frame_cards.borrow_mut().clear();
                        view.show_toast("Comment deleted".into(), cx);
                    }
                    Err(e) => view.show_toast(format!("Could not delete: {e}"), cx),
                }
                view.load_conversation(cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// "Delete" on your own comment, or, once pressed, the question with
    /// "Delete" and "Cancel" (no system dialog).
    fn delete_control(&self, e: &git::Entry) -> Option<gpui::Div> {
        let t = &self.theme;
        let id = e.id?;
        if self.viewer.as_deref() != Some(e.author.as_str()) || self.s.pr.is_none() {
            return None;
        }
        let inline = matches!(e.kind, git::EntryKind::Inline { .. });
        let small =
            |b: gpui::Stateful<gpui::Div>| b.h(px(24.)).text_size(crate::components::fs(13.));
        Some(if self.confirm_delete == Some(id) {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(crate::components::fs(13.))
                        .text_color(rgb(t.colors.deletion))
                        .child("Delete on GitHub?"),
                )
                .child(
                    small(components::button(
                        t,
                        gpui::ElementId::Name(format!("del-yes-{id}").into()),
                        ButtonKind::Danger,
                        None,
                        "Delete",
                        None,
                    ))
                    .on_click(move |_, w, cx| {
                        crate::chrome::send(w, Box::new(DeleteComment(id, inline)), cx)
                    }),
                )
                .child(
                    small(components::button(
                        t,
                        gpui::ElementId::Name(format!("del-no-{id}").into()),
                        ButtonKind::Ghost,
                        None,
                        "Cancel",
                        None,
                    ))
                    .on_click(|_, w, cx| crate::chrome::send(w, Box::new(CancelDeleteComment), cx)),
                )
        } else {
            div().child(
                small(components::button(
                    t,
                    gpui::ElementId::Name(format!("del-{id}").into()),
                    ButtonKind::Ghost,
                    None,
                    "Delete",
                    None,
                ))
                .hover(|d| {
                    d.bg(rgba(components::with_alpha(t.colors.deletion, 0x22)))
                        .text_color(rgb(t.colors.deletion))
                })
                .on_click(move |_, w, cx| {
                    crate::chrome::send(w, Box::new(AskDeleteComment(id)), cx)
                }),
            )
        })
    }

    /// The Conversation tab (T-062): the PR's comments and reviews, oldest
    /// first, and a reply composer at the bottom.
    /// One timeline item of the Comments tab (T-115): a comment bubble, a
    /// review event, or a thread of inline comments on one line.
    pub(super) fn timeline_item(
        &self,
        item: &crate::timeline::Item,
        now: i64,
        selected: bool,
    ) -> gpui::Div {
        use crate::timeline::Item;
        let t = &self.theme;
        let when = |e: &git::Entry| {
            div()
                .flex_none()
                .text_size(crate::components::fs(13.))
                .text_color(rgb(t.colors.muted))
                .child(queue::relative_time(&e.created_at, now))
        };
        let body = |e: &git::Entry| {
            div()
                .min_w_0()
                .child(self.render_markdown_with(&markdown::parse(&e.body), t.colors.ink))
        };
        // The left column: a 32 px marker over the timeline's thread.
        let marker = |inner: gpui::Div| {
            div()
                .flex_none()
                .w(px(32.))
                .flex()
                .justify_center()
                .child(inner)
        };
        let dot = |icon: Icon, color: u32| {
            div()
                .size(px(28.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(t.colors.surface))
                .border_1()
                .border_color(rgba(components::with_alpha(color, 0x66)))
                .child(components::icon(icon, 14., color))
        };
        let bubble = || {
            div()
                .flex_1()
                .min_w_0()
                .rounded(px(crate::settings::rr(10.)))
                .border_1()
                .border_color(rgba(t.colors.hairline_strong))
                .bg(rgba(t.colors.glass_subtle))
                .overflow_hidden()
        };
        let bubble_head = |color| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(14.))
                .py(px(7.))
                .bg(rgba(components::with_alpha(color, 0x19)))
                .border_b_1()
                .border_color(rgba(t.colors.hairline))
                .text_size(crate::components::fs(14.))
        };
        let name = |who: &str| {
            div()
                .id(gpui::ElementId::Name(format!("author-{who}").into()))
                .min_w_0()
                .truncate()
                .tooltip(components::tooltip(t, who, None))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(t.colors.ink))
                .child(who.to_string())
        };
        // Each item draws its piece of the timeline's thread behind the
        // markers, so the items stay direct children of the scroll view
        // (T-117: `]t` scrolls to a thread by index).
        let row = || {
            div().relative().flex().items_start().gap(px(12.)).child(
                div()
                    .absolute()
                    .top(px(14.))
                    .bottom(px(-18.))
                    .left(px(15.))
                    .w(px(2.))
                    .bg(rgba(t.colors.hairline)),
            )
        };
        match item {
            Item::Comment(e) => row().child(marker(self.user_avatar(&e.author, 28.))).child(
                bubble()
                    .child(
                        bubble_head(t.colors.brand)
                            .child(name(&e.author))
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(rgb(t.colors.muted))
                                    .child("commented"),
                            )
                            .child(div().flex_1())
                            .child(when(e))
                            .children(self.delete_control(e)),
                    )
                    .child(div().px(px(17.)).py(px(13.)).child(body(e))),
            ),
            Item::Review(e) => {
                let state = match &e.kind {
                    git::EntryKind::Review { state } => state.as_str(),
                    _ => "",
                };
                let (icon, color, what) = match state {
                    "APPROVED" => (Icon::Check, t.colors.success, "approved these changes"),
                    "CHANGES_REQUESTED" => (Icon::X, t.colors.deletion, "requested changes"),
                    "DISMISSED" => (Icon::Undo2, t.colors.faint, "had a review dismissed"),
                    _ => (Icon::MessageSquare, t.colors.muted, "reviewed"),
                };
                row().child(marker(dot(icon, color))).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .h(px(28.))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(crate::components::fs(14.))
                                .child(self.user_avatar(&e.author, 18.))
                                .child(name(&e.author))
                                .child(div().flex_none().text_color(rgb(color)).child(what))
                                .child(when(e)),
                        )
                        .when(!e.body.trim().is_empty(), |d| {
                            d.child(bubble().child(div().px(px(17.)).py(px(13.)).child(body(e))))
                        }),
                )
            }
            Item::Thread {
                path,
                line,
                entries,
            } => {
                // Paths differ at both ends: cut in the middle (T-123).
                let compact = self.win_w < 860. || self.ask_open;
                let short = if compact {
                    queue::middle(path.rsplit('/').next().unwrap_or(path), 24)
                } else {
                    queue::middle(path, 52)
                };
                let place = match line {
                    Some(l) => format!("{short}:{l}"),
                    None => short,
                };
                let color = if line.is_some() {
                    t.colors.ink
                } else {
                    t.colors.note_fg
                };
                // Its state on GitHub (T-225), by the id of its first comment.
                let root = entries.first().and_then(|e| match &e.kind {
                    git::EntryKind::Inline { id, .. } => *id,
                    _ => None,
                });
                let thread = root.and_then(|id| self.thread_of(id));
                // A resolved thread folds to its head, unless picked with `]t`.
                let resolved = thread.is_some_and(|t| t.resolved);
                let folded = resolved && !selected;
                row().child(marker(dot(Icon::MessageSquare, color))).child(
                    bubble()
                        .when(selected, |d| {
                            d.border_color(rgba(components::with_alpha(color, 0x99)))
                        })
                        .child(
                            bubble_head(color)
                                .flex_wrap()
                                .when(selected, |d| {
                                    d.bg(rgba(components::with_alpha(color, 0x2e)))
                                })
                                .child(
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .font_family(diffview::mono())
                                        .text_size(crate::components::fs(13.))
                                        .text_color(rgb(color))
                                        .child(place),
                                )
                                .when(line.is_none(), |d| {
                                    d.child(components::badge(t, "Outdated"))
                                })
                                .when(resolved, |d| {
                                    d.child(
                                        components::badge(t, "Resolved")
                                            .bg(rgba(components::with_alpha(
                                                t.colors.success,
                                                0x26,
                                            )))
                                            .text_color(rgb(t.colors.success)),
                                    )
                                })
                                .child(div().flex_1())
                                .children(
                                    root.zip(thread)
                                        .filter(|(_, th)| {
                                            if th.resolved {
                                                th.can_unresolve
                                            } else {
                                                th.can_resolve
                                            }
                                        })
                                        .map(|(id, th)| {
                                            self.act_btn(
                                                ("thread-resolve", id as usize),
                                                &self.kl(KeyAction::ResolveThread),
                                                if th.resolved { "Reopen" } else { "Resolve" },
                                                move || Box::new(ToggleThread(id)),
                                            )
                                        }),
                                )
                                .when(!compact, |d| {
                                    d.child(
                                        div()
                                            .text_size(crate::components::fs(13.))
                                            .text_color(rgb(t.colors.muted))
                                            .child(match entries.len() {
                                                1 => "1 comment".to_string(),
                                                n => format!("{n} comments"),
                                            }),
                                    )
                                }),
                        )
                        // The end of the diff the thread is on, coloured as the
                        // diff is (as GitHub shows it); without it (an older
                        // cache) the lines from the PR's head, the commented
                        // one marked (T-116).
                        // A resolved thread is its head only: its badge and
                        // "Reopen" say all (user, 2026-12-15: who resolved it
                        // and how to open it were noise).
                        .children(
                            (!folded)
                                .then_some(())
                                .and_then(|()| entries.first())
                                .and_then(|e| match &e.kind {
                                    git::EntryKind::Inline {
                                        diff_hunk: Some(h), ..
                                    } => self.thread_hunk(path, h),
                                    _ => None,
                                })
                                .or_else(|| line.and_then(|l| self.thread_snippet(path, l)))
                                .filter(|_| !folded),
                        )
                        .children(
                            entries
                                .iter()
                                .filter(|_| !folded)
                                .enumerate()
                                .map(|(i, e)| {
                                    div()
                                        .px(px(14.))
                                        .py(px(10.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.))
                                        .when(i > 0, |d| {
                                            d.pl(px(24.))
                                                .bg(rgba(components::with_alpha(color, 0x0d)))
                                                .border_t_1()
                                                .border_color(rgba(t.colors.hairline_strong))
                                        })
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .text_size(crate::components::fs(14.))
                                                .child(self.user_avatar(&e.author, 20.))
                                                .child(name(&e.author))
                                                .child(when(e))
                                                .child(div().flex_1())
                                                .children(self.delete_control(e)),
                                        )
                                        .child(body(e))
                                }),
                        ),
                )
            }
        }
    }

    /// The last four lines of the diff hunk a thread is on, numbered and
    /// coloured like the diff: added green, removed red, with the diff's
    /// syntax colours (T-201).
    pub(super) fn thread_hunk(&self, path: &str, hunk: &str) -> Option<gpui::Div> {
        let t = &self.theme;
        let lines = crate::timeline::hunk_tail(hunk, 4).filter(|l| !l.is_empty())?;
        // Syntax: from the PR's files when the line is still there as is,
        // else from the few lines on their own (an outdated thread).
        let snippet = diff::Lang::from_path(path).and_then(|lang| {
            let text: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
            diff::ParsedFile::parse(lang, &(text.join("\n") + "\n"))
        });
        let syntax = |i: usize, l: &crate::timeline::HunkLine| {
            let line = diff::Line {
                kind: match l.sign {
                    '+' => diff::LineKind::Add,
                    '-' => diff::LineKind::Del,
                    _ => diff::LineKind::Context,
                },
                old_no: l.old,
                new_no: l.new,
                text: l.text.clone(),
                dim: false,
            };
            let from_pr = self.s.line_syntax(path, &line);
            if !from_pr.is_empty() {
                return from_pr;
            }
            snippet
                .as_ref()
                .and_then(|f| f.highlights().get(i).cloned())
                .map(|spans| spans.iter().map(|s| (s.start..s.end, s.role)).collect())
                .unwrap_or_default()
        };
        let num = |n: Option<u32>| {
            div()
                .w(px(40.))
                .flex_none()
                .pr(px(8.))
                .text_right()
                .text_color(rgb(t.diff.faint))
                .child(n.map(|n| n.to_string()).unwrap_or_default())
        };
        Some(
            div()
                .bg(rgb(t.colors.sunken))
                .border_b_1()
                .border_color(rgba(t.colors.hairline))
                .font_family(diffview::mono())
                .text_size(diffview::code_px())
                .line_height(crate::components::fs(20.))
                .children(lines.iter().enumerate().map(|(i, l)| {
                    let text = l.text.replace('\t', "    ");
                    // Tabs became four spaces: shift the spans after them.
                    let spans = if l.text.contains('\t') {
                        Vec::new()
                    } else {
                        syntax(i, l)
                    };
                    let highlights: Vec<_> =
                        rows::runs(&text, &spans, &[], None, &rows::Found::default())
                            .into_iter()
                            .map(|r| {
                                let style = gpui::HighlightStyle {
                                    color: r.role.map(|role| rgb(t.syntax(role)).into()),
                                    ..Default::default()
                                };
                                (r.range, style)
                            })
                            .collect();
                    let (bg, rail) = match l.sign {
                        '+' => (Some(t.diff.add_bg), t.diff.add_rail),
                        '-' => (Some(t.diff.del_bg), t.diff.del_rail),
                        _ => (None, 0),
                    };
                    div()
                        .flex()
                        .when_some(bg, |d, bg| d.bg(rgb(bg)))
                        .child(num(l.old))
                        .child(num(l.new))
                        .child(
                            div()
                                .w(px(3.))
                                .flex_none()
                                .when(bg.is_some(), |d| d.bg(rgb(rail))),
                        )
                        .child(
                            div()
                                .w(px(20.))
                                .flex_none()
                                .text_center()
                                .text_color(rgb(t.diff.muted))
                                .child(if l.sign == ' ' {
                                    String::new()
                                } else {
                                    l.sign.to_string()
                                }),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_color(rgb(t.diff.text))
                                .child(gpui::StyledText::new(text).with_highlights(highlights)),
                        )
                })),
        )
    }

    /// Up to three lines of `path` ending at `line`, for a comment thread.
    pub(super) fn thread_snippet(&self, path: &str, line: u32) -> Option<gpui::Div> {
        let t = &self.theme;
        let file = self.s.file(path);
        let l = line as usize;
        if l == 0 || l > file.len() {
            return None;
        }
        let from = l.saturating_sub(2).max(1);
        Some(
            div()
                .py(px(6.))
                .bg(rgba(t.colors.sunken))
                .border_b_1()
                .border_color(rgba(t.colors.hairline))
                .font_family(diffview::mono())
                .text_size(diffview::code_px())
                .line_height(crate::components::fs(20.))
                .children((from..=l).map(|n| {
                    let here = n == l;
                    div()
                        .flex()
                        .px(px(14.))
                        .when(here, |d| {
                            d.bg(rgba(components::with_alpha(t.colors.brand, 0x2e)))
                        })
                        .child(
                            div()
                                .w(px(40.))
                                .flex_none()
                                .text_color(rgb(if here { t.colors.ink } else { t.colors.faint }))
                                .child(n.to_string()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_color(rgb(if here { t.colors.ink } else { t.colors.muted }))
                                .child(file[n - 1].replace('\t', "    ")),
                        )
                })),
        )
    }

    pub(super) fn render_conversation(&self) -> gpui::Div {
        let t = &self.theme;
        let Some(detail) = &self.s.pr else {
            return self
                .card()
                .p_4()
                .text_color(rgb(t.colors.muted))
                .child("A local review has no conversation. Open a GitHub PR to see one.");
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let entries = self
            .conversation
            .as_ref()
            .filter(|(p, _)| *p == detail.pr)
            .map(|(_, e)| e.as_slice());
        let list: Vec<gpui::Div> = match entries {
            None if self.conversation_error.is_none() => {
                vec![div().text_color(rgb(t.colors.faint)).child(format!(
                    "{} Loading the conversation…",
                    components::spinner()
                ))]
            }
            None => Vec::new(),
            Some([]) => vec![
                div()
                    .text_color(rgb(t.colors.faint))
                    .child("No comments yet."),
            ],
            Some(entries) => {
                let mut thread = 0;
                crate::timeline::timeline(entries)
                    .into_iter()
                    .map(|item| {
                        let selected = matches!(item, crate::timeline::Item::Thread { .. })
                            && self.thread_sel == Some(thread);
                        if matches!(item, crate::timeline::Item::Thread { .. }) {
                            thread += 1;
                        }
                        self.timeline_item(&item, now, selected)
                    })
                    .collect()
            }
        };
        // No box of its own and no "Conversation" heading: the tab's box
        // holds the timeline, the open tab names it (T-209).
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("conversation")
                    .track_scroll(&self.conv_scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(if self.win_w > 1000. { 32. } else { 16. }))
                    .py(px(22.))
                    .text_size(crate::components::fs(15.))
                    .line_height(crate::components::fs(22.))
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .when_some(self.conversation_error.clone(), |d, err| {
                        d.child(div().text_color(rgb(t.colors.deletion)).child(
                            if self.conversation.is_some() {
                                format!("Showing cached conversation. Refresh failed: {err}")
                            } else {
                                err
                            },
                        ))
                    })
                    .children(list),
            )
            .child(
                div()
                    .px(px(16.))
                    .py(px(12.))
                    .border_t_1()
                    .border_color(rgba(t.colors.hairline))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .when_some(self.reply_error.as_ref(), |d, err| {
                        d.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.))
                                .text_size(crate::components::fs(13.))
                                .text_color(rgb(t.colors.deletion))
                                .child("Could not post. Draft kept.")
                                .child(
                                    div()
                                        .id("reply-error")
                                        .text_color(rgb(t.colors.muted))
                                        .child("Details")
                                        .tooltip(components::tooltip(t, err, None)),
                                ),
                        )
                    })
                    .when_some(self.reply.as_ref(), |d, reply| {
                        d.child(Textarea::new(reply))
                    })
                    .when(
                        self.posting
                            || self.composing == Some(Field::Reply)
                            || crate::settings::show_shortcuts(),
                        |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(8.))
                                    .flex_wrap()
                                    .text_size(crate::components::fs(14.))
                                    .text_color(rgb(t.colors.muted))
                                    .map(|d| {
                                        if self.posting {
                                            d.child(format!("{} Posting…", components::spinner()))
                                        } else {
                                            // T-117: replies go into a picked thread.
                                            let place = self.thread_sel.and_then(|i| {
                                                self.thread_places()
                                                    .get(i)
                                                    .map(|(_, _, p)| p.clone())
                                            });
                                            let target = match &place {
                                                Some(p) => format!(
                                                    "reply on {}",
                                                    queue::middle(
                                                        p,
                                                        if self.win_w < 720. { 15 } else { 36 }
                                                    )
                                                ),
                                                None => "comment on GitHub".to_string(),
                                            };
                                            if self.composing == Some(Field::Reply) {
                                                d.child(
                                                    components::button(
                                                        t,
                                                        "reply-cancel",
                                                        ButtonKind::Secondary,
                                                        None,
                                                        "Cancel",
                                                        Some("esc"),
                                                    )
                                                    .on_click(|_, w, cx| {
                                                        crate::chrome::send(
                                                            w,
                                                            Box::new(CancelAct),
                                                            cx,
                                                        )
                                                    }),
                                                )
                                                .child(
                                                    components::button(
                                                        t,
                                                        "reply-send",
                                                        ButtonKind::Primary,
                                                        None,
                                                        &format!(
                                                            "{} {target}",
                                                            if self.reply_error.is_some() {
                                                                "Retry"
                                                            } else {
                                                                "Send"
                                                            }
                                                        ),
                                                        Some("⌘↵"),
                                                    )
                                                    .on_click(|_, w, cx| {
                                                        crate::chrome::send(
                                                            w,
                                                            Box::new(SendReply),
                                                            cx,
                                                        )
                                                    }),
                                                )
                                            } else {
                                                d.child(self.act_btn(
                                                    "reply-start",
                                                    "↵",
                                                    if place.is_some() {
                                                        "reply in thread"
                                                    } else {
                                                        "reply"
                                                    },
                                                    || Box::new(ConfirmAct),
                                                ))
                                                .child(self.act_btn(
                                                    "next-thread",
                                                    &self.kl2(
                                                        KeyAction::NextThread,
                                                        KeyAction::PrevThread,
                                                    ),
                                                    "threads",
                                                    || Box::new(NextThreadAct),
                                                ))
                                                .when(place.is_some(), |d| {
                                                    d.child(self.act_btn(
                                                        "whole-conversation",
                                                        "esc",
                                                        "whole conversation",
                                                        || Box::new(CancelAct),
                                                    ))
                                                })
                                                .child(self.hint(
                                                    &self.kl2(
                                                        KeyAction::MoveDown,
                                                        KeyAction::MoveUp,
                                                    ),
                                                    "scroll",
                                                ))
                                            }
                                        }
                                    }),
                            )
                        },
                    ),
            )
    }
}
