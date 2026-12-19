use super::*;

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.render_frame(window, cx).into_any_element();
        if components::take_spinner_seen() {
            window.request_animation_frame();
        }
        frame
    }
}

impl AppView {
    /// The empty space between the app mark and the actions remains draggable.
    fn toolbar(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let workspace = matches!(self.nav.screen, Screen::Workspace { .. });
        let wide = self.win_w >= 820.;
        let action = |id: &'static str, icon, label: &'static str, key| {
            chrome::no_drag(
                components::icon_button(t, id, icon, false)
                    .tooltip(components::tooltip(t, label, Some(&self.kl(key))))
                    .on_click(cx.listener(move |this, _, _, cx| this.dispatch(key, cx))),
            )
        };
        let left = if cfg!(target_os = "macos") && !chrome::pc_chrome() {
            82.
        } else {
            14.
        };
        let right = if chrome::pc_chrome() {
            3. * chrome::CAPTION_BUTTON_W + 10.
        } else {
            16.
        };
        if workspace && self.compact_review() {
            let step = self.nav.step;
            let total = self.s.steps.len();
            let disabled = self.composing.is_some();
            let name = self.s.pr.as_ref().map_or_else(
                || self.s.repo_name.clone(),
                |d| format!("{} #{}", d.pr.repo, d.pr.number),
            );
            let steps =
                |id: &'static str, icon: Icon, label: &'static str, delta: isize, enabled: bool| {
                    chrome::no_drag(
                        components::icon_button(t, id, icon, false)
                            .tooltip(components::tooltip(t, label, None))
                            .when(!enabled || disabled, |d| d.opacity(0.35))
                            .when(enabled && !disabled, |d| {
                                d.on_click(cx.listener(move |v, _, _, cx| {
                                    v.close_overlay_ask();
                                    v.go_step(delta);
                                    cx.notify()
                                }))
                            }),
                    )
                };
            return div()
                .absolute()
                .top_0()
                .left(px(left))
                .right(px(right))
                .h(px(self.workspace_top_inset() - 2.))
                .flex()
                .items_center()
                .gap(px(4.))
                .child(chrome::no_drag(
                    div()
                        .id("compact-home")
                        .cursor_pointer()
                        .tooltip(components::tooltip(t, "Review queue", None))
                        .child(gpui::img("AppIcon.svg").size(px(28.)))
                        .when(!disabled, |d| {
                            d.on_click(cx.listener(|v, _, _, cx| v.go_to_queue(cx)))
                        }),
                ))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .font_family("OpenMono")
                        .text_size(components::fs(12.))
                        .text_color(rgb(t.colors.muted))
                        .child(name),
                )
                .when(
                    !matches!(
                        self.nav.screen,
                        Screen::Workspace {
                            tab: Tab::Changes,
                            ..
                        }
                    ),
                    |d| {
                        d.child(action(
                            "compact-code",
                            Icon::ArrowLeft,
                            "Back to code",
                            KeyAction::Cancel,
                        ))
                    },
                )
                .when(total > 0, |d| {
                    d.child(chrome::no_drag(
                        div()
                            .id("compact-steps")
                            .flex_none()
                            .flex()
                            .gap(px(6.))
                            .items_center()
                            .cursor_pointer()
                            .px(px(7.))
                            .py(px(5.))
                            .rounded(px(7.))
                            .hover(|s| s.bg(rgba(t.colors.glass_hover)))
                            .child(components::icon(Icon::List, 15., t.colors.muted))
                            .text_size(components::fs(13.))
                            .child(format!("Steps {}/{}", step + 1, total))
                            .when(!disabled, |d| {
                                d.on_click(cx.listener(|v, _, _, cx| {
                                    v.toggle_picker(picker::PickerMode::Steps, cx);
                                    cx.notify()
                                }))
                            }),
                    ))
                })
                .child(steps(
                    "previous-step",
                    Icon::ChevronLeft,
                    "Previous step",
                    -1,
                    step > 0,
                ))
                .child(steps(
                    "next-step",
                    Icon::ChevronRight,
                    "Next step",
                    1,
                    step + 1 < total,
                ))
                .child(chrome::no_drag(
                    div()
                        .id("compact-menu")
                        .cursor_pointer()
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(7.))
                        .hover(|s| s.bg(rgba(t.colors.glass_hover)))
                        .tooltip(components::tooltip(t, "Review actions", None))
                        .child("•••")
                        .when(!disabled, |d| {
                            d.on_click(cx.listener(|v, _, _, cx| {
                                v.toggle_picker(picker::PickerMode::Review, cx);
                                cx.notify()
                            }))
                        }),
                ));
        }
        if workspace && self.sidebar_shown() {
            return div()
                .absolute()
                .top_0()
                .left(px(left))
                .right(px(right))
                .h(px(self.workspace_top_inset() - 4.))
                .flex()
                .items_center()
                .gap(px(5.))
                .child(action(
                    "title-sidebar",
                    Icon::PanelLeft,
                    "Toggle sidebar",
                    KeyAction::ToggleSidebar,
                ))
                .child(div().flex_1())
                .child(self.history_button(
                    "title-back",
                    Icon::ArrowLeft,
                    self.history.target(-1, &self.open).is_some(),
                    -1,
                    cx,
                ))
                .child(self.history_button(
                    "title-forward",
                    Icon::ArrowRight,
                    self.history.target(1, &self.open).is_some(),
                    1,
                    cx,
                ))
                .child(action(
                    "title-commands",
                    Icon::Command,
                    "Command palette",
                    KeyAction::CommandPalette,
                ))
                .child(action(
                    "title-help",
                    Icon::Help,
                    "All keys",
                    KeyAction::Help,
                ));
        }
        div()
            .absolute()
            .top_0()
            .left(px(left))
            .right(px(right))
            .h(px(self.workspace_top_inset() - 4.))
            .flex()
            .items_center()
            .gap(px(5.))
            .child(chrome::no_drag(
                div()
                    .id("home-logo")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(7.))
                    .child(gpui::img("AppIcon.svg").size(px(32.)))
                    .when(wide || !workspace, |d| {
                        d.child(
                            div()
                                .text_size(components::fs(15.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("Pinchline"),
                        )
                    })
                    .when(workspace, |d| {
                        d.cursor_pointer()
                            .tooltip(components::tooltip(t, "Review queue", None))
                            .on_click(cx.listener(|this, _, _, cx| this.go_to_queue(cx)))
                    }),
            ))
            .when(workspace && wide, |d| {
                d.child(self.history_button(
                    "title-back",
                    Icon::ArrowLeft,
                    self.history.target(-1, &self.open).is_some(),
                    -1,
                    cx,
                ))
                .child(self.history_button(
                    "title-forward",
                    Icon::ArrowRight,
                    self.history.target(1, &self.open).is_some(),
                    1,
                    cx,
                ))
                .child(action(
                    "title-sidebar",
                    Icon::PanelLeft,
                    "Toggle sidebar",
                    KeyAction::ToggleSidebar,
                ))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_center()
                    .when(workspace && wide, |d| {
                        let title = self.s.pr.as_ref().map_or_else(
                            || self.s.repo_name.clone(),
                            |d| format!("{} #{}", d.pr.repo, d.pr.number),
                        );
                        d.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_family("OpenMono")
                                .text_size(components::fs(12.))
                                .text_color(rgb(t.colors.muted))
                                .child(title),
                        )
                    }),
            )
            .when(workspace, |d| {
                d.child(action(
                    "title-search",
                    Icon::Search,
                    "Find in review",
                    KeyAction::Filter,
                ))
                .child(action(
                    "title-files",
                    Icon::Inbox,
                    "Go to a file",
                    KeyAction::FindFile,
                ))
            })
            .child(action(
                "title-commands",
                Icon::Command,
                "Command palette",
                KeyAction::CommandPalette,
            ))
            .child(action(
                "title-help",
                Icon::Help,
                "All keys",
                KeyAction::Help,
            ))
            .child(action(
                "title-settings",
                Icon::Settings,
                "Settings",
                KeyAction::Settings,
            ))
            .when_some(self.viewer.as_ref().filter(|_| wide), |d, login| {
                d.child(
                    div()
                        .ml(px(10.))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(self.user_avatar(login, 24.))
                        .child(
                            div()
                                .max_w(px(104.))
                                .truncate()
                                .text_size(components::fs(12.))
                                .text_color(rgb(t.colors.muted))
                                .child(login.clone()),
                        ),
                )
            })
    }

    fn render_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame_start = Instant::now();
        diffview::load_fonts();
        // text_xs / text_sm follow the interface size too (T-156).
        window.set_rem_size(px(16. * crate::settings::ui_scale()));
        // A palette picked in Settings applies at once (T-131).
        // The command palette shows a theme before it is picked.
        let wanted = (self.theme_preview.clone()).unwrap_or_else(crate::settings::palette_id);
        if wanted != self.palette {
            self.theme = crate::settings::theme_of(&wanted);
            self.palette = wanted;
            chrome::apply_appearance(self.theme.appearance, cx);
        }
        // State only changes between frames: the cards are rebuilt once per frame.
        self.frame_cards.get_mut().clear();
        self.sync_layout(window);
        if std::mem::take(&mut self.round_refresh) {
            self.load_round(cx);
        }
        if matches!(self.nav.screen, Screen::Queue) {
            self.preview_follow(cx);
        }
        // T-115: a narrow window shows the step rail instead of the sidebar.
        let viewport = window.viewport_size();
        if self.in_composer()
            && (self.win_w != f32::from(viewport.width) || self.win_h != f32::from(viewport.height))
        {
            self.center_note = 4;
        }
        self.win_w = f32::from(viewport.width);
        self.win_h = f32::from(viewport.height);
        self.narrow = self.win_w < NARROW_W;
        if self.suggesting
            && self.fill_suggest.is_none()
            && let Some(field) = &self.suggest_field
        {
            let code = field.read(cx).value();
            self.suggest_rows = self.code_rows(&code);
            self.suggest_changed =
                !code.trim().is_empty() && code.as_ref() != self.suggest_original;
        }
        if self.sidebar_room() || !matches!(self.nav.screen, Screen::Workspace { .. }) {
            self.side_overlay = false;
        }
        self.sync_reply(window, cx);
        let t = &self.theme;
        let body = match self.nav.screen.clone() {
            Screen::Queue => self.render_queue(cx),
            Screen::Description { .. } if self.start_when_ready => {
                if let Some((pr, err)) = self.checkout_error() {
                    self.render_open_error(pr, err, cx)
                } else {
                    self.render_queue(cx).relative().child(
                        div()
                            .absolute()
                            .inset_0()
                            .occlude()
                            .flex()
                            .items_end()
                            .justify_center()
                            .pb(px(10.))
                            .when(!self.queue_split() || self.queue.target().is_none(), |d| {
                                d.child(
                                    components::glass_bar(t)
                                        .py(px(8.))
                                        .child(components::spinner())
                                        .child("Opening review…")
                                        .child(self.act_btn(
                                            "cancel-opening",
                                            "esc",
                                            "Cancel",
                                            || Box::new(CancelAct),
                                        )),
                                )
                            })
                            .when(self.queue_split() && self.queue.target().is_some(), |d| {
                                d.child(div().absolute().bottom(px(10.)).right(px(24.)).child(
                                    self.act_btn("cancel-opening", "esc", "Cancel", || {
                                        Box::new(CancelAct)
                                    }),
                                ))
                            }),
                    )
                }
            }
            Screen::Description { .. } => self.render_description(cx),
            Screen::Workspace { tab, .. } => self.render_workspace(tab, cx),
        };
        // ... and dropped after it, so code between frames never sees stale ones.
        self.frame_cards.get_mut().clear();
        self.fetch_avatars(cx);
        // PINCHLINE_PROFILE=1 logs slow frames (building the element tree).
        if std::env::var_os("PINCHLINE_PROFILE").is_some() {
            let ms = frame_start.elapsed().as_secs_f32() * 1000.;
            let gap = self
                .last_frame
                .replace(frame_start)
                .map_or(0., |l| (frame_start - l).as_secs_f32() * 1000.);
            eprintln!("pinchline: frame built in {ms:.1} ms, {gap:.1} ms since the last");
        }
        div()
            .id("root")
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &NextTabKey, _w, cx| {
                if this.composing.is_none() && !this.overlay_open() {
                    this.dispatch(KeyAction::NextTab, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PrevTabKey, _w, cx| {
                if this.composing.is_none() && !this.overlay_open() {
                    this.dispatch(KeyAction::PrevTab, cx);
                }
            }))
            .when_some(crate::settings::ui_font(), |d, f| d.font_family(f))
            .track_focus(&self.focus)
            // The composer's text field handles keys itself, so ⌘↵ and esc
            // are taken in the capture phase, before it sees them.
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                // Typing goes to the field whenever it has focus, also after
                // a mouse click into it (keymap `Insert` mode then).
                this.composing = [
                    Field::Reply,
                    Field::Verdict,
                    Field::Comment,
                    Field::Suggest,
                    Field::Ask,
                    Field::Description,
                    Field::Filter,
                ]
                .into_iter()
                .find(|&f| {
                    this.field(f)
                        .is_some_and(|r| r.focus_handle(cx).is_focused(window))
                });
                let ev = &*this.pc_keys(ev);
                if this.composing.is_some() && this.composer_key(ev, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|this, ev, _w, cx| this.on_key(ev, cx)))
            .on_action(cx.listener(|this, _: &chrome::BackToQueue, _w, cx| this.go_to_queue(cx)))
            .on_action(
                cx.listener(|this, _: &diffview::AddToReview, _w, cx| this.add_to_review(cx)),
            )
            .on_action(cx.listener(|this, _: &diffview::CommentNow, _w, cx| this.comment_now(cx)))
            .on_action(
                cx.listener(|this, _: &diffview::SuggestChange, _w, cx| this.insert_suggestion(cx)),
            )
            .on_action(
                cx.listener(|this, _: &diffview::SuggestWithAi, _w, cx| this.suggest_with_ai(cx)),
            )
            .on_action(
                cx.listener(|this, _: &diffview::ApplySuggestion, _, cx| this.apply_suggestion(cx)),
            )
            .on_action(cx.listener(|this, _: &diffview::DismissSuggestion, _, cx| {
                this.suggest_proposal = None;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &diffview::CancelComment, _w, cx| {
                this.cancel_inline(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleErrorDetails, _, cx| {
                this.error_expanded = !this.error_expanded;
                cx.notify();
            }))
            .on_action(cx.listener(|this, a: &CopyText, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(a.0.clone()));
                this.toast_error = false;
                this.toast = Some(("Copied the error".into(), Instant::now()));
                cx.notify();
            }))
            .on_action(cx.listener(|this, a: &ToggleThread, _, cx| this.toggle_thread(a.0, cx)))
            .on_action(cx.listener(|this, a: &AskDeleteComment, _, cx| {
                this.confirm_delete = Some(a.0);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CancelDeleteComment, _, cx| {
                this.confirm_delete = None;
                cx.notify();
            }))
            .on_action(cx.listener(|this, a: &DeleteComment, _, cx| {
                this.delete_comment(a.0, a.1, cx);
            }))
            .on_action(cx.listener(|this, action: &OpenAiNote, _, cx| {
                this.open_ai_note(action.0, cx);
            }))
            // Buttons that do what ↵, esc and ]t do (T-216: whatever has a
            // key can be clicked).
            .on_action(cx.listener(|this, _: &ConfirmAct, _w, cx| {
                this.dispatch(KeyAction::Confirm, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CancelAct, _w, cx| {
                this.dispatch(KeyAction::Cancel, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NextThreadAct, _w, cx| {
                this.dispatch(KeyAction::NextThread, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &RetryAct, _w, cx| {
                this.retry_agent(cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &AskBackAct, _w, cx| {
                this.dispatch(KeyAction::Cancel, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &VisualYankAct, _w, cx| {
                this.dispatch(KeyAction::Yank, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &VisualEscAct, _w, cx| {
                this.dispatch(KeyAction::Cancel, cx);
                cx.notify();
            }))
            // The sidebar's overview row opens the summary pane (D1).
            .on_action(cx.listener(|this, _: &ReadDescriptionAct, _w, cx| {
                if matches!(this.nav.screen, Screen::Workspace { .. }) {
                    this.side_overlay = false;
                    this.nav.set_tab(Tab::Changes);
                    this.toggle_summary();
                } else {
                    this.nav.read_description();
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenAsk, _w, cx| {
                this.open_ask(cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SubmitAsk, _w, cx| this.submit_ask(cx)))
            .on_action(cx.listener(|this, _: &SendReply, _w, cx| this.post_reply(cx)))
            .on_action(cx.listener(|this, _: &StopAsk, _w, _cx| this.stop_ask()))
            .on_action(cx.listener(|this, _: &DraftDesc, _w, cx| {
                this.draft_description(cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SaveDesc, _w, cx| {
                this.save_description(cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &DescWrite, _w, cx| {
                this.desc_to_write();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &DescPreview, _w, cx| {
                this.desc_to_preview(cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &DiscardDesc, _w, cx| {
                this.discard_description();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FirstUnreviewed, _w, cx| {
                let first = this.s.steps.iter().enumerate().find_map(|(step, s)| {
                    s.hunks
                        .iter()
                        .position(|&k| !this.approved.contains(&this.s.hunks[k].id))
                        .map(|h| (step, h))
                });
                if let Some((step, h)) = first {
                    this.composing = None;
                    this.focus_field = Some(None);
                    this.select_tab(Tab::Changes);
                    this.jump_to_note(step, h, 0);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &SubmitApprove, _w, cx| {
                this.submit_review(git::Verdict::Approve, cx)
            }))
            .on_action(cx.listener(|this, _: &SubmitRequestChanges, _w, cx| {
                this.submit_review(git::Verdict::RequestChanges, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenGithubBtn, _w, cx| {
                this.dispatch(KeyAction::OpenOnGithub, cx);
            }))
            .on_action(cx.listener(|this, _: &ReviewAgainBtn, _w, cx| {
                if this.sent_view().is_some_and(|x| x.new > 0) {
                    this.go_first_new();
                } else {
                    this.review_again();
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CopyForAgentBtn, _w, cx| {
                this.dispatch(KeyAction::CopyForAgent, cx);
            }))
            .on_action(cx.listener(|this, _: &SubmitComment, _w, cx| {
                this.submit_review(git::Verdict::Comment, cx)
            }))
            .size_full()
            .relative()
            .text_color(rgb(t.colors.ink))
            .child(chrome::chrome(t, body.into_any_element()))
            .when(
                matches!(self.nav.screen, Screen::Queue | Screen::Workspace { .. }),
                |d| d.child(self.toolbar(cx)),
            )
            // The top-right corner, in the title bar as in Zed: the agent's
            // questions, work in the background, then updates. It is not a
            // drag area, and stays left of the Windows caption buttons.
            .child(
                chrome::no_drag(div())
                    .absolute()
                    .top(px(self.workspace_top_inset()))
                    .right(px(if chrome::pc_chrome() {
                        3. * chrome::CAPTION_BUTTON_W + 8.
                    } else {
                        12.
                    }))
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(8.))
                    .children(self.render_permit_card())
                    .children(self.render_background_ai())
                    .children(self.render_update_corner(cx)),
            )
            .when(self.help, |d| d.child(self.render_help(cx)))
            .children(self.render_picker(cx))
            .children(self.render_update_notes(cx))
            .when_some(self.setup.as_ref(), |d, st| {
                d.child(crate::setup::render(
                    t,
                    st,
                    self.setup_handler.as_ref().expect("set in new"),
                ))
            })
            .when_some(self.settings.as_ref(), |d, panel| {
                let field = self
                    .agent_field
                    .as_ref()
                    .filter(|_| self.composing == Some(Field::Agent))
                    .map(|f| Textarea::new(f).into_any_element());
                d.child(crate::settings_panel::render(
                    t,
                    panel,
                    &crate::settings::get(),
                    field,
                    &self.settings_scroll,
                    self.settings_handler.as_ref().expect("set in new"),
                ))
            })
    }
}
