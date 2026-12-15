//! Updates the way Zed and VS Code do them (user, 2026-12-14: "Download
//! and check the update in the background is the best. Instead of that
//! popup, there can be restart to update, then after opening the app there
//! can be a indicator of whats new").
//!
//! Once a day (`git::update::due`) the app asks GitHub for a newer release.
//! When there is one, it downloads this computer's zip, checks it against
//! the release's SHA256SUMS and, when gh can, its attestation, and unpacks
//! it, all in the background and silently. Then a small "Restart to update"
//! button shows in the top-right corner. Pressing it puts the new copy in
//! place and restarts; quitting puts it in place without restarting. After
//! the restart a "What's new in vX" button opens the release notes.
//!
//! A copy that cannot replace itself (a build folder, a disk image) shows
//! "vX is available" instead, which opens the download page.
//!
//! Never in tests, never when Settings → Update automatically is off or
//! `PINCHLINE_NO_UPDATES` is set (the palette's "Check for updates" still
//! works). `PINCHLINE_UPDATE_API` points the check at another release list
//! (tests, forks); `PINCHLINE_UPDATE_FAKE=0.9.0` shows the button for a
//! made-up release without asking GitHub (screenshots).

use std::path::PathBuf;

use super::*;
use git::update::{self, Install, Release, Version};

/// The app's own version.
pub(super) fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate version is a version")
}

/// Where a newer release is.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum UpdateStage {
    /// Downloading and checking in the background; nothing shows.
    Downloading,
    /// Checked and unpacked: "Restart to update" shows.
    Ready {
        install: Install,
        work: PathBuf,
        unpacked: PathBuf,
    },
    /// Being put in place.
    Installing,
    /// Putting it in place failed after "Restart to update".
    Failed(String),
    /// This copy cannot replace itself (the reason): "vX is available"
    /// opens the download page.
    Manual(String),
    /// A made-up release (`PINCHLINE_UPDATE_FAKE`).
    Fake,
}

/// A newer release.
pub(super) struct UpdateOffer {
    pub release: Release,
    pub stage: UpdateStage,
}

/// Release notes for the "What's new" sheet.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Notes {
    pub version: String,
    pub notes: String,
    pub page: String,
}

impl Notes {
    fn of(r: &Release) -> Self {
        Self {
            version: r.version.to_string(),
            notes: r.notes.clone(),
            page: r.page.clone(),
        }
    }
}

/// `update.json` in the app folder.
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    /// The last check that found nothing new, or got a release ready.
    checked_at: Option<u64>,
    /// The release just put in place: its notes wait for the next start.
    installed: Option<Notes>,
}

fn saved_path() -> Option<PathBuf> {
    crate::session::app_support_dir().map(|d| d.join("update.json"))
}

fn load_saved() -> Saved {
    saved_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn store_saved(s: &Saved) {
    if let (Some(p), Ok(json)) = (saved_path(), serde_json::to_string_pretty(s)) {
        let _ = std::fs::write(p, json);
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Where this running copy can be replaced.
fn this_install() -> Result<Install, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.canonicalize().unwrap_or(exe);
    update::install_of(&exe)
}

/// Whether the app looks for updates by itself.
fn auto_checks_on() -> bool {
    !cfg!(test)
        && std::env::var_os("PINCHLINE_NO_UPDATES").is_none()
        && crate::settings::get().check_updates != Some(false)
}

/// Put the unpacked release in place, noting its notes for the next start
/// first. Blocks (renames, and removing the old copy).
fn put_in_place(
    release: &Release,
    install: &Install,
    work: &std::path::Path,
    unpacked: &std::path::Path,
) -> Result<PathBuf, String> {
    let mut saved = load_saved();
    saved.installed = Some(Notes::of(release));
    store_saved(&saved);
    let result = update::swap(install, unpacked);
    let _ = std::fs::remove_dir_all(work);
    if result.is_err() {
        let mut saved = load_saved();
        saved.installed = None;
        store_saved(&saved);
    }
    result
}

impl AppView {
    /// At start: clear what an earlier update left behind, show "What's
    /// new" after an update, put a ready update in place on quit, and look
    /// for a release now and then (the first look a few seconds in, so
    /// start-up stays quick).
    pub(super) fn start_update_checks(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        if let Ok(install) = this_install() {
            cx.background_executor()
                .spawn(async move { update::clean_leftovers(&install) })
                .detach();
        }
        let mut saved = load_saved();
        if let Some(n) = saved.installed.take() {
            if Version::parse(&n.version).as_ref() == Some(&current_version()) {
                self.whats_new = Some(n);
            } else {
                store_saved(&saved);
            }
        }
        self.update_quit = Some(cx.on_app_quit(|view, _cx| {
            view.install_on_quit();
            async {}
        }));
        if let Ok(v) = std::env::var("PINCHLINE_UPDATE_FAKE") {
            self.offer_fake_update(&v);
        }
        // PINCHLINE_SHOW_NOTES=1 opens the notes at launch (screenshots).
        if std::env::var_os("PINCHLINE_SHOW_NOTES").is_some() {
            self.open_update_notes();
        }
        if std::env::var_os("PINCHLINE_UPDATE_FAKE").is_some() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            loop {
                let go = auto_checks_on() && update::due(load_saved().checked_at, now_secs());
                if go
                    && this
                        .update(cx, |v, cx| v.check_for_update(false, cx))
                        .is_err()
                {
                    break;
                }
                // Hourly, so a Mac that slept through the day still checks.
                cx.background_executor()
                    .timer(Duration::from_secs(60 * 60))
                    .await;
            }
        })
        .detach();
    }

    /// Quitting with an update ready: put it in place, without restarting.
    fn install_on_quit(&mut self) {
        let Some(offer) = self.update.as_mut() else {
            return;
        };
        let UpdateStage::Ready {
            install,
            work,
            unpacked,
        } = offer.stage.clone()
        else {
            return;
        };
        offer.stage = UpdateStage::Installing;
        match put_in_place(&offer.release, &install, &work, &unpacked) {
            Ok(_) => eprintln!("pinchline: v{} put in place on quit", offer.release.version),
            Err(e) => eprintln!("pinchline: update on quit failed: {e}"),
        }
    }

    /// A made-up release for screenshots (`PINCHLINE_UPDATE_FAKE=0.9.0`).
    fn offer_fake_update(&mut self, version: &str) {
        let Some(v) = Version::parse(version) else {
            return;
        };
        self.update = Some(UpdateOffer {
            release: Release {
                tag: format!("v{v}"),
                version: v,
                notes: "## What's new\n\n- Pinchline tells you when a new version is out, and updates itself.\n- The agent may only read files of the pull request.\n\n## Fixes\n\n- Long error messages wrap.".into(),
                page: format!("https://github.com/{}/releases", update::REPO),
                assets: Vec::new(),
            },
            stage: UpdateStage::Fake,
        });
    }

    /// Ask GitHub for the newest release, and get a newer one ready.
    /// `manual` (the palette's "Check for updates") also says what it found.
    pub(super) fn check_for_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.update_checking {
            return;
        }
        if let Some(o) = &self.update {
            match &o.stage {
                UpdateStage::Downloading | UpdateStage::Installing => return,
                UpdateStage::Ready { .. } | UpdateStage::Fake if manual => {
                    let v = o.release.version.clone();
                    return self.show_update_note(
                        format!("v{v} is ready: restart to update"),
                        false,
                        cx,
                    );
                }
                UpdateStage::Ready { .. } | UpdateStage::Fake => return,
                UpdateStage::Failed(_) | UpdateStage::Manual(_) => {}
            }
        }
        self.update_checking = true;
        let current = current_version();
        let include_pre = current.is_pre();
        let job = cx.background_executor().spawn(async move {
            update::fetch_releases(&SystemRunner).map(|r| update::newer(&r, &current, include_pre))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |v, cx| {
                v.update_checking = false;
                v.update_checked(result, manual, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn update_checked(
        &mut self,
        result: Result<Option<Release>, String>,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Some(r)) => {
                if !manual && self.update_closed.as_ref() == Some(&r.version) {
                    return;
                }
                eprintln!("pinchline: v{} is out", r.version);
                match this_install() {
                    Ok(install) => {
                        if manual {
                            self.show_update_note(
                                format!("Downloading v{}…", r.version),
                                false,
                                cx,
                            );
                        }
                        self.get_ready(r, install, manual, cx);
                    }
                    Err(why) => {
                        self.update = Some(UpdateOffer {
                            release: r,
                            stage: UpdateStage::Manual(why),
                        });
                    }
                }
            }
            Ok(None) => {
                let mut saved = load_saved();
                saved.checked_at = Some(now_secs());
                store_saved(&saved);
                if manual {
                    self.show_update_note(
                        format!("v{} is the newest version", current_version()),
                        false,
                        cx,
                    );
                }
            }
            Err(e) => {
                eprintln!("pinchline: could not check for updates: {e}");
                if manual {
                    self.show_update_note(format!("Could not check for updates: {e}"), true, cx);
                }
            }
        }
    }

    /// Download, check and unpack `release` in the background. A failure
    /// is only logged (a manual check says it); the next hourly look tries
    /// again, since the day's check is not counted.
    fn get_ready(
        &mut self,
        release: Release,
        install: Install,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        self.update = Some(UpdateOffer {
            release: release.clone(),
            stage: UpdateStage::Downloading,
        });
        let work = update::work_dir(&install);
        cx.spawn(async move |this, cx| {
            let w = work.clone();
            let r = release.clone();
            let ready = cx
                .background_executor()
                .spawn(async move {
                    let checked = update::download(&SystemRunner, &r, &w)?;
                    let unpacked = w.join("unpacked");
                    update::unpack(&SystemRunner, &checked.zip, &unpacked)?;
                    let _ = std::fs::remove_file(&checked.zip);
                    Ok::<_, String>((unpacked, checked.attested))
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                match ready {
                    Ok((unpacked, attested)) => {
                        eprintln!(
                            "pinchline: v{} ready ({})",
                            release.version,
                            if attested.is_some() {
                                "checksum and attestation"
                            } else {
                                "checksum"
                            }
                        );
                        let mut saved = load_saved();
                        saved.checked_at = Some(now_secs());
                        store_saved(&saved);
                        v.update = Some(UpdateOffer {
                            release,
                            stage: UpdateStage::Ready {
                                install,
                                work,
                                unpacked,
                            },
                        });
                    }
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(&work);
                        eprintln!("pinchline: could not get v{} ready: {e}", release.version);
                        v.update = None;
                        if manual {
                            v.show_update_note(
                                format!("Could not download v{}: {e}", release.version),
                                true,
                                cx,
                            );
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A short answer in the corner, gone after a few seconds.
    fn show_update_note(&mut self, text: String, error: bool, cx: &mut Context<Self>) {
        self.update_note = Some((text.clone(), error));
        let wait = if error { 8 } else { 4 };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(wait))
                .await;
            let _ = this.update(cx, |v, cx| {
                if v.update_note.as_ref().is_some_and(|(t, _)| *t == text) {
                    v.update_note = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn open_release_page(&mut self, cx: &mut Context<Self>) {
        let url = self
            .update
            .as_ref()
            .map(|o| o.release.page.clone())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| format!("https://github.com/{}/releases/latest", update::REPO));
        cx.open_url(&url);
    }

    /// "Restart to update": put the ready copy in place and restart. A copy
    /// that cannot replace itself opens the download page instead.
    pub(super) fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = self.update.as_mut() else {
            return;
        };
        let (install, work, unpacked) = match &offer.stage {
            UpdateStage::Ready {
                install,
                work,
                unpacked,
            } => (install.clone(), work.clone(), unpacked.clone()),
            UpdateStage::Manual(_) => return self.open_release_page(cx),
            UpdateStage::Fake => {
                offer.stage = UpdateStage::Failed(format!(
                    "v{} is made up (PINCHLINE_UPDATE_FAKE): there is nothing to install.",
                    offer.release.version
                ));
                return cx.notify();
            }
            // A failed one is downloaded again.
            UpdateStage::Failed(_) => {
                let release = offer.release.clone();
                if let Ok(install) = this_install() {
                    self.show_update_note(format!("Downloading v{}…", release.version), false, cx);
                    self.get_ready(release, install, true, cx);
                }
                return;
            }
            UpdateStage::Downloading | UpdateStage::Installing => return,
        };
        if !matches!(self.composing, None | Some(Field::Filter)) {
            self.show_update_note(
                "Send or cancel what you are writing first, then restart".into(),
                true,
                cx,
            );
            return;
        }
        let release = offer.release.clone();
        offer.stage = UpdateStage::Installing;
        self.update_notes = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = release.clone();
            let placed = cx
                .background_executor()
                .spawn(async move { put_in_place(&r, &install, &work, &unpacked) })
                .await;
            let fail = |this: &gpui::WeakEntity<AppView>, cx: &mut gpui::AsyncApp, msg: String| {
                eprintln!("pinchline: update failed: {msg}");
                let _ = this.update(cx, |v, cx| {
                    if let Some(o) = v.update.as_mut() {
                        o.stage = UpdateStage::Failed(msg);
                    }
                    cx.notify();
                });
            };
            let target = match placed {
                Ok(t) => t,
                Err(e) => return fail(&this, cx, e),
            };
            eprintln!("pinchline: updated to v{}, restarting", release.version);
            if let Err(e) = update::relaunch_after_exit(&target, std::process::id()) {
                return fail(
                    &this,
                    cx,
                    format!(
                        "v{} is installed; open Pinchline again yourself ({e})",
                        release.version
                    ),
                );
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    /// Open the notes: of the release ready to install, or of the one just
    /// installed.
    pub(super) fn open_update_notes(&mut self) {
        self.update_notes = self
            .update
            .as_ref()
            .map(|o| Notes::of(&o.release))
            .or_else(|| self.whats_new.clone());
        if self.update_notes.is_some() && self.whats_new.is_some() {
            self.whats_new_seen();
        }
    }

    /// The "What's new" button after an update goes away for good.
    fn whats_new_seen(&mut self) {
        if self.whats_new.is_some() {
            let mut saved = load_saved();
            saved.installed = None;
            store_saved(&saved);
        }
    }

    /// The top-right corner: a manual check's answer, "What's new" after
    /// an update, and "Restart to update".
    pub(super) fn render_update_corner(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let t = &self.theme;
        let c = &t.colors;
        let mut out = Vec::new();
        if let Some((text, error)) = self.update_note.as_ref() {
            let (icon, color) = if *error {
                (Icon::X, c.deletion)
            } else {
                (Icon::Check, c.success)
            };
            out.push(
                self.card()
                    .max_w(px(340.))
                    .px(px(12.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(components::fs(13.))
                    .child(components::icon(icon, 14., color))
                    .child(div().text_color(rgb(c.ink)).child(text.clone()))
                    .into_any_element(),
            );
        }
        if let Some(n) = &self.whats_new {
            out.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        components::button(
                            t,
                            "whats-new",
                            ButtonKind::Secondary,
                            Some(Icon::Sparkles),
                            &format!("What's new in v{}", n.version),
                            None,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_update_notes();
                            this.whats_new = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        components::button(
                            t,
                            "whats-new-close",
                            ButtonKind::Ghost,
                            Some(Icon::X),
                            "",
                            None,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.whats_new_seen();
                            this.whats_new = None;
                            cx.notify();
                        })),
                    )
                    .into_any_element(),
            );
        }
        let Some(offer) = self.update.as_ref() else {
            return out;
        };
        let version = offer.release.version.to_string();
        let restart = |label: String| {
            components::button(
                t,
                "restart-to-update",
                ButtonKind::Secondary,
                Some(Icon::Sparkles),
                &label,
                None,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.restart_to_update(cx);
                cx.notify();
            }))
            .into_any_element()
        };
        match &offer.stage {
            UpdateStage::Downloading => {}
            UpdateStage::Ready { .. } | UpdateStage::Fake => {
                out.push(restart("Restart to update".into()))
            }
            UpdateStage::Manual(_) => out.push(restart(format!("v{version} is available"))),
            UpdateStage::Installing => out.push(
                self.card()
                    .px(px(12.))
                    .py(px(8.))
                    .text_size(components::fs(13.))
                    .child(self.ai_activity("Restarting…"))
                    .into_any_element(),
            ),
            UpdateStage::Failed(msg) => {
                let btn = |id: &'static str, kind: ButtonKind, label: &str| {
                    components::button(t, id, kind, None, label, None)
                };
                out.push(
                    self.card()
                        .id("update-card")
                        .occlude()
                        .w(px(340.))
                        .p(px(14.))
                        .shadow_lg()
                        .text_size(components::fs(13.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_color(rgb(c.ink))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(format!("Version v{version} was not installed")),
                        )
                        .child(self.error_details("update-error", msg))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .child(
                                    btn("update-retry", ButtonKind::Primary, "Try again").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.restart_to_update(cx);
                                            cx.notify();
                                        }),
                                    ),
                                )
                                .child(
                                    btn("update-page", ButtonKind::Secondary, "Download page")
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.open_release_page(cx)
                                            }),
                                        ),
                                )
                                .child(btn("update-close", ButtonKind::Ghost, "Close").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(o) = this.update.take() {
                                            this.update_closed = Some(o.release.version);
                                        }
                                        cx.notify();
                                    }),
                                )),
                        )
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// "What's new": the release notes over the screen.
    pub(super) fn render_update_notes(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let n = self.update_notes.as_ref()?;
        let t = &self.theme;
        let notes = notes_body(&n.notes);
        let blocks = markdown::parse(&notes);
        let can_restart = self.update.as_ref().is_some_and(|o| {
            o.release.version.to_string() == n.version
                && matches!(o.stage, UpdateStage::Ready { .. } | UpdateStage::Fake)
        });
        let page = n.page.clone();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(components::with_alpha(t.colors.sunken, 0xb3)))
                .occlude()
                .child(
                    div()
                        .w(gpui::relative(0.92))
                        .max_w(px(720.))
                        .max_h(gpui::relative(0.84))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .p(px(20.))
                        .rounded(px(crate::settings::rr(14.)))
                        .border_1()
                        .border_color(rgba(t.colors.hairline_strong))
                        .bg(rgb(t.colors.surface))
                        .shadow_lg()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(components::fs(22.))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(format!("What's new in v{}", n.version)),
                                )
                                .child(
                                    div()
                                        .id("notes-close")
                                        .cursor_pointer()
                                        .rounded(px(crate::settings::rr(6.)))
                                        .hover(|d| d.bg(rgba(t.colors.glass_hover)))
                                        .child(components::hint(t, "esc", "close"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.update_notes = None;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .id("notes-body")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(self.render_markdown(&blocks)),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .when(can_restart, |d| {
                                    d.child(
                                        components::button(
                                            t,
                                            "notes-update",
                                            ButtonKind::Primary,
                                            None,
                                            "Restart to update",
                                            Some("↵"),
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.restart_to_update(cx);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                })
                                .when(!page.is_empty(), |d| {
                                    d.child(
                                        components::button(
                                            t,
                                            "notes-page",
                                            ButtonKind::Secondary,
                                            None,
                                            "Open on GitHub",
                                            None,
                                        )
                                        .on_click(move |_, _, cx| cx.open_url(&page)),
                                    )
                                }),
                        ),
                ),
        )
    }

    /// Keys while "What's new" is open: esc closes, ↵ restarts to update.
    pub(super) fn update_notes_key(&mut self, action: KeyAction, cx: &mut Context<Self>) {
        match action {
            KeyAction::Cancel => self.update_notes = None,
            KeyAction::Confirm => self.restart_to_update(cx),
            _ => {}
        }
        cx.notify();
    }
}

/// The notes to show under "What's new in vX": without a first heading
/// that says the same ("What's new", GitHub's "What's Changed", …).
fn notes_body(notes: &str) -> String {
    let notes = notes.trim();
    let (first, rest) = notes.split_once('\n').unwrap_or((notes, ""));
    let heading = first.trim_start_matches('#').trim().to_lowercase();
    let same = first.starts_with('#')
        && [
            "what's new",
            "what’s new",
            "what's changed",
            "what’s changed",
            "changes",
            "changelog",
            "release notes",
        ]
        .contains(&heading.trim_end_matches(':'));
    let body = if same { rest.trim() } else { notes };
    if body.is_empty() {
        "This release has no notes.".to_string()
    } else {
        body.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_do_not_repeat_the_title() {
        assert_eq!(
            notes_body("## What's new\n\n- a\n\n## Fixes\n- b"),
            "- a\n\n## Fixes\n- b"
        );
        assert_eq!(notes_body("## What's Changed\n* x by @y"), "* x by @y");
        assert_eq!(notes_body("## Fixes\n- b"), "## Fixes\n- b");
        assert_eq!(notes_body("- a"), "- a");
        assert_eq!(notes_body("## What's new"), "This release has no notes.");
        assert_eq!(notes_body("  "), "This release has no notes.");
    }

    #[test]
    fn the_crate_version_parses() {
        assert!(!current_version().to_string().is_empty());
    }
}
