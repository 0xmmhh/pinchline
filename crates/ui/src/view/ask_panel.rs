use super::*;

impl AppView {
    /// `⌘I`: dock the Ask panel and put the cursor in its field.
    pub(super) fn open_ask(&mut self, cx: &mut Context<Self>) {
        if !self.agent_available() {
            let keys = shell::platform::key_text(&self.keymap.label(KeyAction::Settings));
            self.show_toast(format!("No agent set up. {keys} opens Settings."), cx);
            return;
        }
        self.summary_keys = false;
        self.ask_open = true;
        self.composing = Some(Field::Ask);
        self.focus_field = Some(Some(Field::Ask));
    }

    /// What a question is about now: the chip label and the code. The
    /// visual selection if there is one, else the cursor line with a few
    /// lines around it.
    pub(super) fn ask_context(&self) -> Option<(String, String)> {
        let &k = self.step_hunks().get(self.hunk_cur)?;
        let h = &self.s.hunks[k];
        if self.cursor_reveal().is_some() {
            return None;
        }
        let line_no = |l: &diff::Line| l.new_no.or(l.old_no);
        if let Some(a) = self.visual {
            let hunks: Vec<&Hunk> = self
                .step_hunks()
                .iter()
                .map(|&k| &self.s.hunks[k])
                .collect();
            let text = yank::yank(&hunks, a, (self.hunk_cur, self.line_cur));
            let label = yank::label(&text).to_string();
            let name = label.rsplit('/').next().unwrap_or(&label).to_string();
            return Some((name, text));
        }
        let l = h.lines.get(self.line_cur)?;
        let lo = self.line_cur.saturating_sub(3);
        let hi = (self.line_cur + 4).min(h.lines.len());
        let code = h.lines[lo..hi]
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        // The chip shows the file and line only (user, 2026-12-06); the
        // code around it still goes to the agent with the question.
        Some((ask::anchor_label(&h.path, line_no(l), ""), code))
    }

    /// Whether an answer is streaming.
    pub(super) fn ask_running(&self) -> bool {
        matches!(
            self.ask_msgs.last(),
            Some(ask::Msg::Agent { running: true, .. })
        )
    }

    /// `↵` in the Ask field: send the question with its anchor; the answer
    /// streams in while the reviewer keeps working (non-blocking).
    pub(super) fn submit_ask(&mut self, cx: &mut Context<Self>) {
        let Some(field) = &self.ask_field else {
            return;
        };
        let question = field.read(cx).value().trim().to_string();
        self.ask_question(question, cx);
        self.clear_ask = true;
    }

    /// Ask the agent `question` about the current context.
    pub(super) fn ask_question(&mut self, question: String, cx: &mut Context<Self>) {
        if question.is_empty() || self.ask_running() {
            return;
        }
        let (label, code, path) = self.ask_draft_anchor.take().unwrap_or_else(|| {
            let (label, code) = self
                .ask_context()
                .unwrap_or_else(|| (self.s.repo_name.clone(), String::new()));
            (
                label,
                code,
                self.current_hunk()
                    .map(|h| h.path.clone())
                    .unwrap_or_default(),
            )
        });
        let rules = self.s.review_style().answer_rules();
        let full_anchor = if path.is_empty() {
            label.clone()
        } else {
            format!("{path} ({label})")
        };
        self.last_question = Some(question.clone());
        self.ask_msgs.push(ask::Msg::User {
            anchor: label,
            text: question.clone(),
        });
        self.ask_msgs.push(ask::Msg::answer());
        self.ask_scroll.scroll_to_bottom();
        let pr = match &self.s.pr {
            Some(d) => format!("{} \"{}\"", d.pr.key(), d.title),
            None => format!("on branch {}", self.s.branch),
        };
        let (key, cwd) = (self.s.key.clone(), self.s.repo.clone());
        let (agent_slot, cancel) = (self.ask_agent.clone(), self.ask_cancel.clone());
        let updates: Arc<Mutex<Vec<agent::acp::Update>>> = Arc::default();
        let done: Arc<Mutex<Option<Result<String, String>>>> = Arc::default();
        let (up, fin) = (updates.clone(), done.clone());
        std::thread::spawn(move || {
            let run = || -> Result<String, String> {
                let (client, session, first) = {
                    let mut slot = agent_slot.lock().map_err(|_| "agent lock".to_string())?;
                    match slot.as_ref() {
                        Some((k, c, s)) if *k == key => (c.clone(), s.clone(), false),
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
                            *slot = Some((key.clone(), c.clone(), s.clone()));
                            (c, s, true)
                        }
                    }
                };
                if let Ok(mut c) = cancel.lock() {
                    *c = Some(client.canceller(&session));
                }
                let prompt =
                    ask::question_prompt(first, &pr, &rules, &full_anchor, &code, &question);
                client
                    .prompt(&session, &prompt, |u| {
                        if let Ok(mut v) = up.lock() {
                            v.push(u);
                        }
                    })
                    .map_err(|e| e.0)
            };
            let result = run();
            if let Ok(mut d) = fin.lock() {
                *d = Some(result);
            }
        });
        // Fold the streamed updates into the answer, 20 times a second.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let finished = this.update(cx, |view, cx| {
                    let fresh: Vec<_> = updates
                        .lock()
                        .map(|mut v| v.drain(..).collect())
                        .unwrap_or_default();
                    let result = done.lock().ok().and_then(|mut d| d.take());
                    let Some(msg) = view.ask_msgs.last_mut() else {
                        return true;
                    };
                    let grew = !fresh.is_empty();
                    for u in fresh {
                        ask::apply(msg, u);
                    }
                    let finished = result.is_some();
                    if let (Some(r), ask::Msg::Agent { running, error, .. }) = (result, msg) {
                        *running = false;
                        match r {
                            Ok(stop) if stop == "cancelled" => *error = Some("Stopped".into()),
                            Ok(_) => {}
                            Err(e) => *error = Some(e),
                        }
                    }
                    if grew || finished {
                        view.ask_scroll.scroll_to_bottom();
                        cx.notify();
                    }
                    finished
                });
                if finished.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// "✕ Stop": cancel the running answer.
    pub(super) fn stop_ask(&mut self) {
        if let Some(c) = self.ask_cancel.lock().ok().and_then(|c| c.clone()) {
            c.cancel();
        }
    }

    pub(super) fn close_ask(&mut self) {
        self.ask_open = false;
        if self.composing == Some(Field::Ask) {
            self.composing = None;
            self.focus_field = Some(None);
        }
    }

    pub(super) fn render_ask(&self) -> gpui::Div {
        let t = &self.theme;
        let name = agent_name();
        let running = self.ask_running();
        let tight = self.ask_width() < 325. * crate::settings::ui_scale();
        let msgs: Vec<gpui::Div> = self
            .ask_msgs
            .iter()
            .enumerate()
            .map(|(i, m)| match m {
                ask::Msg::User { anchor, text } => div().flex().justify_end().child(
                    div()
                        .max_w(px(360.))
                        .rounded(px(crate::settings::rr(12.)))
                        .bg(rgba(components::with_alpha(t.colors.brand, 0x24)))
                        .px(px(14.))
                        .py(px(11.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .font_family(diffview::mono())
                                .text_size(crate::components::fs(13.))
                                .text_color(rgb(t.colors.ink))
                                .child(anchor.clone()),
                        )
                        .child(
                            div()
                                .text_size(crate::components::fs(15.))
                                .child(text.clone()),
                        ),
                ),
                ask::Msg::Agent { parts, error, .. } => div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(parts.iter().map(|p| {
                        match p {
                            ask::Part::Text(text) => self
                                .render_markdown(&markdown::parse(text))
                                .text_size(crate::components::fs(15.)),
                            ask::Part::Tool(tool) => {
                                let (icon, color) = match tool.done {
                                    Some(true) => ("✓", t.colors.success),
                                    Some(false) => ("✕", t.colors.deletion),
                                    None => ("…", t.colors.muted),
                                };
                                div().child(
                                    div()
                                        .id(gpui::ElementId::Name(
                                            format!("tool-{}", tool.id).into(),
                                        ))
                                        .when(can_be_cut(&tool.title), |d| {
                                            d.tooltip(components::tooltip(t, &tool.title, None))
                                        })
                                        .flex()
                                        .gap(px(8.))
                                        .px(px(10.))
                                        .py(px(4.))
                                        .rounded(px(crate::settings::rr(8.)))
                                        .bg(rgba(t.colors.glass_subtle))
                                        .font_family(diffview::mono())
                                        .text_size(crate::components::fs(13.))
                                        .child(div().text_color(rgb(color)).child(icon))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .text_color(rgb(t.colors.muted))
                                                .child(tool.title.clone()),
                                        ),
                                )
                            }
                        }
                    }))
                    .when_some(ask::status(m), |d, s| {
                        d.child(self.ai_activity(s).text_size(crate::components::fs(14.)))
                    })
                    .when_some(error.clone(), |d, e| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(self.error_details(&format!("ask-error-{i}"), &e))
                                // A way out: ask the same question again (T-136).
                                .child(
                                    div()
                                        .id("ask-retry")
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .cursor_pointer()
                                        .text_size(crate::components::fs(13.))
                                        .text_color(rgb(t.colors.muted))
                                        .hover(|d| d.text_color(rgb(t.colors.ink)))
                                        .on_click(|_, w, cx| {
                                            crate::chrome::send(w, Box::new(RetryAct), cx)
                                        })
                                        .child(if self.agent_available() {
                                            "Try again"
                                        } else {
                                            "Set up agent"
                                        })
                                        .child(
                                            self.keycap(&self.keymap.label(KeyAction::RetryAgent)),
                                        ),
                                ),
                        )
                    }),
            })
            .collect();
        let context = self
            .ask_draft_anchor
            .as_ref()
            .map(|(label, _, _)| (label.clone(), String::new()))
            .or_else(|| self.ask_context());
        div()
            .flex_none()
            .map(|d| {
                if self.stack_ask() {
                    d.w_full().h(px((self.win_h * 0.34).clamp(182., 250.)))
                } else {
                    d.w(px(self.ask_width() - 10.)).h_full()
                }
            })
            .child(
                self.card()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_none()
                            .px(px(if tight { 10. } else {16.}))
                            .py(px(if self.win_h < 550. { 6. } else {12.}))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(components::agent_icon(t, &name, 22.))
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .min_w_0().truncate()
                                    .child(name.clone()),
                            )
                            .child(self.act_btn("ask-back", "esc", "Close", || Box::new(AskBackAct))),
                    )
                    .child(
                        div()
                            .id("ask-messages")
                            .track_scroll(&self.ask_scroll)
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(16.)).py(px(14.))
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .when(self.ask_msgs.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(crate::components::fs(15.))
                                        .text_color(rgb(t.colors.muted))
                                        .child(
                                            "Ask what a line does, why it changed, who calls it, or anything else about this pull request.",
                                        ),
                                )
                            })
                            .children(msgs.into_iter().map(|m| m.flex_none())),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(12.))
                            .pb(px(12.))
                            .pt(px(8.))
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .when_some(context, |d, (label, _)| {
                                d.child(
                                    div()
                                        .px(px(10.))
                                        .py(px(5.))
                                        .rounded(px(crate::settings::rr(8.)))
                                        .bg(rgba(t.colors.glass_subtle))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .font_family(diffview::mono())
                                        .text_size(crate::components::fs(13.))
                                        .text_color(rgb(t.colors.ink))
                                        .child(label),
                                )
                            })
                            .when_some(self.ask_field.as_ref(), |d, f| d.child(Textarea::new(f)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(crate::components::fs(13.))
                                    .text_color(rgb(t.colors.faint))
                                    .when(!tight,|d| d.child("⇧↵ for a new line"))
                                    .when(tight,|d| d.child(div().flex_1()))
                                    .child(if running {
                                        components::button(
                                            t,
                                            "ask-stop",
                                            ButtonKind::Secondary,
                                            Some(Icon::X),
                                            "Stop",
                                            Some(&self.kl(KeyAction::StopAsk)),
                                        )
                                        .on_click(|_, w, cx| crate::chrome::send(w, Box::new(StopAsk), cx))
                                    } else {
                                        components::button(
                                            t,
                                            "ask-send",
                                            ButtonKind::Secondary,
                                            None,
                                            &format!("Ask {name}"),
                                            Some("↵"),
                                        )
                                        .on_click(|_, w, cx| crate::chrome::send(w, Box::new(SubmitAsk), cx))
                                    }),
                            ),
                    ),
            )
    }
}
