use super::*;

impl AppView {
    /// Completion status and next action below the reviewed changes.
    pub(super) fn render_step_done(
        &self,
        step: usize,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let t = &self.theme;
        let (done, total) = self.step_done(step);
        if total == 0 || done != total {
            return None;
        }
        let complete = self.progress().is_complete();
        let action = |id: &'static str, label: &'static str, key: KeyAction| {
            div()
                .id(id)
                .cursor_pointer()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(7.))
                .rounded(px(crate::settings::rr(8.)))
                .bg(rgb(t.colors.ink))
                .text_color(rgb(t.colors.surface))
                .hover(|d| d.opacity(0.9))
                .text_size(components::fs(13.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(components::icon(Icon::ArrowRight, 15., t.colors.surface))
                .child(label)
                .child(
                    components::keycap_in(t, self.kl(key), t.colors.surface)
                        .bg(rgba(components::with_alpha(t.colors.surface, 0x18))),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.dispatch(key, cx);
                }))
        };
        let go = if complete {
            Some(if self.s.pr.is_some() {
                action("step-done-finish", "Finish review…", KeyAction::VerdictTab)
            } else {
                components::button(
                    t,
                    "step-done-queue",
                    ButtonKind::Secondary,
                    None,
                    "Back to queue",
                    // `q` goes back one level now (the description), not here.
                    None,
                )
                .on_click(cx.listener(|this, _, _, cx| this.go_to_queue(cx)))
            })
        } else {
            self.next_unreviewed_step(step)
                .map(|_| action("step-done-next", "Next unreviewed", KeyAction::NextStep))
        };
        Some(
            div()
                .flex_none()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(20.))
                .py(px(18.))
                .border_t_1()
                .border_color(rgba(t.colors.hairline))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(components::icon(Icon::CircleCheck, 18., t.colors.success))
                        .child(
                            div()
                                .text_size(crate::components::fs(16.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(if complete {
                                    "All steps reviewed".to_string()
                                } else {
                                    format!("Step {} done", step + 1)
                                }),
                        ),
                )
                .when_some(go, |d, go| d.child(go)),
        )
    }
}
