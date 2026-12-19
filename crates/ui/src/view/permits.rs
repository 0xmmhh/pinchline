//! The agent's questions ("may I open …?", `crate::permits`) as a card in
//! the top-right corner, above the other corner cards: it waits for an
//! answer, so it comes first.

use super::*;
use crate::permits::{self, Answer};

impl AppView {
    /// Redraw when a question comes or goes; the agents ask from their own
    /// threads.
    pub(super) fn start_permit_watch(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let v = permits::version();
                let gone = this
                    .update(cx, |view, cx| {
                        if view.permit_version != v {
                            view.permit_version = v;
                            cx.notify();
                        }
                    })
                    .is_err();
                if gone {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn render_permit_card(&self) -> Option<gpui::Div> {
        let waiting = permits::pending();
        let (id, ask) = waiting.first()?.clone();
        let t = &self.theme;
        let c = &t.colors;
        let more = waiting.len() - 1;
        let is_url = ask.host.is_some();
        let answer = move |a: Answer| {
            move |_: &gpui::ClickEvent, window: &mut gpui::Window, _: &mut gpui::App| {
                permits::answer(id, a);
                window.refresh();
            }
        };
        // Refuse is the highlighted one: the page may be where a pull
        // request wants the agent to send what it read.
        let mut buttons = div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .child(
                components::button(
                    t,
                    "permit-refuse",
                    ButtonKind::Primary,
                    None,
                    "Refuse",
                    None,
                )
                .on_click(answer(Answer::Refuse)),
            )
            .child(
                components::button(
                    t,
                    "permit-once",
                    ButtonKind::Secondary,
                    None,
                    "Allow once",
                    None,
                )
                .on_click(answer(Answer::Once)),
            );
        if let Some(host) = &ask.host {
            buttons = buttons.child(
                components::button(
                    t,
                    "permit-site",
                    ButtonKind::Ghost,
                    None,
                    &format!("Always allow {host}"),
                    None,
                )
                .on_click(answer(Answer::AlwaysSite)),
            );
        }
        Some(
            div().child(
                self.card()
                    .id("permit-card")
                    .occlude()
                    .w(px(360.))
                    .p(px(14.))
                    .shadow_lg()
                    .border_color(rgb(c.brand))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .text_size(components::fs(13.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(components::agent_icon(t, &agent_name(), 16.))
                            .child(
                                div()
                                    .text_color(rgb(c.ink))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(if is_url {
                                        "The agent wants to open a page"
                                    } else {
                                        "The agent wants to search the web"
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(6.))
                            .rounded(px(crate::settings::rr(6.)))
                            .bg(rgb(c.sunken2))
                            .text_color(rgb(c.ink))
                            .font_family(crate::settings::code_font())
                            .text_size(components::fs(12.))
                            .line_clamp(4)
                            .child(ask.target.clone()),
                    )
                    .child(div().text_color(rgb(c.muted)).child(
                        "Text in a pull request can tell the agent to send what it read to \
                         a site. Allow only pages you expect.",
                    ))
                    .child(buttons)
                    .when(more > 0, |d| {
                        d.child(
                            div()
                                .text_color(rgb(c.faint))
                                .child(format!("{more} more waiting")),
                        )
                    }),
            ),
        )
    }
}
