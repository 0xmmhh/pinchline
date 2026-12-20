//! First-run setup (T-111): what a new user needs before the queue works —
//! the GitHub CLI, signed in, and an ACP agent — checked in the background,
//! shown as a short checklist with the fix for each missing piece. Signing
//! in runs `gh auth login --web`: the app shows the one-time code and opens
//! GitHub's device page.

use crate::components::{self, ButtonKind};
use gpui::{FontWeight, div, prelude::*, px, rgb, rgba};
use shell::Theme;
use std::io::{BufRead, BufReader};
use std::process::Stdio;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What the checks found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Check {
    /// The git that runs (`git 2.47.1`): pull requests are checked out
    /// with it.
    pub git: Option<String>,
    /// `gh` runs.
    pub gh: bool,
    /// The GitHub login `gh` is signed in as.
    pub user: Option<String>,
    /// GitHub could not be reached, with `gh`'s message: the account is
    /// unknown, not missing, so signing in again would not help.
    pub offline: Option<String>,
    /// The configured agent's program is installed.
    pub agent_ok: bool,
    /// Installed agents to switch to: (name, command).
    pub agents: Vec<(&'static str, &'static str)>,
}

impl Check {
    pub fn all_good(&self) -> bool {
        self.git.is_some() && self.gh && self.user.is_some() && self.agent_ok
    }
}

fn path() -> String {
    agent::acp::login_path().unwrap_or_else(|| std::env::var("PATH").unwrap_or_default())
}

/// The program a command starts, without its folder or flags:
/// `omp --mode acp` → `omp`, `/opt/x/bin/claude-code-acp` → `claude-code-acp`.
fn program_name(cmd: &str) -> &str {
    let prog = cmd.split_whitespace().next().unwrap_or(cmd);
    prog.rsplit(['/', '\\']).next().unwrap_or(prog)
}

/// Whether the configured agent's program is installed (T-167).
pub fn agent_installed() -> bool {
    program_found(&crate::settings::agent_cmd())
}

fn program_found(cmd: &str) -> bool {
    let Some(prog) = cmd.split_whitespace().next() else {
        return false;
    };
    shell::platform::find_program(prog, path().as_ref()).is_some()
}

/// Run the checks (blocking: a few `gh` calls; run it in the background).
pub fn run_checks() -> Check {
    let git = git_version();
    let gh = program_found("gh");
    let out = gh
        .then(|| {
            shell::platform::command("gh")
                .args(["api", "user", "--jq", ".login"])
                .env("PATH", path())
                .stdin(Stdio::null())
                .output()
                .ok()
        })
        .flatten();
    let user = out
        .as_ref()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|u| !u.is_empty());
    let offline = out
        .as_ref()
        .filter(|o| !o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_string())
        .filter(|e| crate::queue::is_network_error(e));
    Check {
        git,
        offline,
        gh,
        user,
        agent_ok: program_found(&crate::settings::agent_cmd()),
        agents: crate::settings::installed_agents(),
    }
}

/// `git 2.47.1` from `git --version` ("git version 2.39.5 (Apple Git-154)").
fn git_version() -> Option<String> {
    let out = shell::platform::command("git")
        .arg("--version")
        .env("PATH", path())
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(git_label(&String::from_utf8_lossy(&out.stdout)))
}

fn git_label(version: &str) -> String {
    match version.split_whitespace().nth(2) {
        Some(v) => format!("git {v}"),
        None => "git".into(),
    }
}

/// How to get git where it is missing.
const INSTALL_GIT: &str = if cfg!(target_os = "macos") {
    "xcode-select --install"
} else if cfg!(windows) {
    "winget install --id Git.Git"
} else {
    "sudo apt install git"
};

/// The one-time code in a line of `gh auth login --web` output
/// ("! First copy your one-time code: ABCD-1234").
pub fn device_code(line: &str) -> Option<String> {
    let rest = &line[line.find("one-time code:")? + "one-time code:".len()..];
    let code = rest.split_whitespace().next()?;
    let ok = code.len() == 9
        && code.char_indices().all(|(i, c)| {
            if i == 4 {
                c == '-'
            } else {
                c.is_ascii_alphanumeric()
            }
        });
    ok.then(|| code.to_string())
}

/// GitHub's device sign-in page.
pub const DEVICE_URL: &str = "https://github.com/login/device";

/// What the sign-in reports while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginMsg {
    Code(String),
    Done(Result<(), String>),
}

/// Start `gh auth login --web` and report the code, then the outcome.
pub fn start_login() -> mpsc::Receiver<LoginMsg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let child = shell::platform::command("gh")
            .args([
                "auth",
                "login",
                "--hostname",
                "github.com",
                "--git-protocol",
                "https",
                "--web",
                "--clipboard",
                "--skip-ssh-key",
            ])
            .env("PATH", path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(LoginMsg::Done(Err(e.to_string())));
                return;
            }
        };
        let mut last = String::new();
        if let Some(err) = child.stderr.take() {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if let Some(code) = device_code(&line) {
                    let _ = tx.send(LoginMsg::Code(code));
                }
                if !line.trim().is_empty() {
                    last = line.trim().to_string();
                }
            }
        }
        let ok = child.wait().is_ok_and(|s| s.success());
        let _ = tx.send(LoginMsg::Done(if ok { Ok(()) } else { Err(last) }));
    });
    rx
}

/// Where the sign-in stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Login {
    #[default]
    Idle,
    Starting,
    Code(String),
    Failed(String),
}

/// Where the agent connection test stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Test {
    #[default]
    Idle,
    Running,
    Ok(String),
    Failed(String),
}

#[derive(Debug, Clone, Default)]
pub struct State {
    /// `None` until the first check is done; a recheck keeps the old one on
    /// screen.
    pub check: Option<Check>,
    pub login: Login,
    pub test: Test,
    /// When the checks in the background started; `None` when idle.
    pub checking_since: Option<Instant>,
    /// When the connection test started.
    pub testing_since: Option<Instant>,
}

impl State {
    /// Something runs in the background (the screen must keep repainting).
    pub fn busy(&self) -> bool {
        self.checking_since.is_some() || self.testing_since.is_some()
    }
}

/// What a click in the setup panel asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    SignIn,
    OpenDevicePage,
    Copy(String),
    UseAgent(&'static str),
    Recheck,
    TestAgent,
    /// Settings, where the agent is chosen.
    Settings,
    Close,
}

pub type Handler = Rc<dyn Fn(Event, &mut gpui::App)>;

/// Commands that install an ACP agent, offered when none is installed.
/// The first is the default agent.
const INSTALL: &[(&str, &str)] = &[
    ("omp", "npm install -g @oh-my-pi/pi-coding-agent"),
    (
        "Claude Code",
        "npm install -g @zed-industries/claude-code-acp",
    ),
    ("Gemini", "npm install -g @google/gemini-cli"),
    ("Codex", "npm install -g @agentclientprotocol/codex-acp"),
    ("OpenCode", "npm install -g opencode-ai"),
];

/// Start the configured agent and complete the ACP handshake: the proof that
/// it runs, not just that its program is on the PATH. Returns what the agent
/// calls itself ("omp 19.4.4"). Blocking: run it in the background.
/// The file that remembers which agent command last passed the test.
fn tested_file() -> Option<std::path::PathBuf> {
    Some(crate::session::app_support_dir()?.join("agent-tested"))
}

/// Whether the configured agent command already passed a connection test
/// here, so the launch check does not start the agent every time (T-189).
pub fn agent_tested() -> bool {
    let cmd = crate::settings::agent_cmd();
    tested_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .is_some_and(|saved| saved.trim() == cmd.trim())
}

/// Remember that the configured agent command passed the test.
pub fn mark_agent_tested() {
    if let Some(f) = tested_file() {
        let _ = std::fs::write(f, crate::settings::agent_cmd());
    }
}

pub fn test_agent() -> Result<String, String> {
    let cmd = crate::settings::agent_cmd();
    let cwd = std::env::temp_dir();
    let path = path();
    let (client, info) = agent::acp::AcpClient::spawn_within(
        &cmd,
        &cwd,
        Some(&path),
        Duration::from_secs(15),
        agent::permissions::Policy::reading(&cwd),
    )
    .map_err(|e| e.0)?;
    Ok(crate::settings::agent_model()
        .or_else(|| crate::settings::model_of(&cmd))
        .or_else(|| client.default_model(&info, &cwd))
        .unwrap_or_else(|| "Default model".into()))
}

/// What a key does in the checklist (T-113): `↵` the next thing to do,
/// `1`–`9` picks an agent (or copies its install command), `r` checks
/// again, `esc` / `q` closes.
pub fn key(st: &State, key: &str) -> Option<Event> {
    let check = st.check.as_ref();
    match key {
        "escape" | "q" => Some(Event::Close),
        "r" => Some(Event::Recheck),
        "t" if check.is_some_and(|c| c.agent_ok) => Some(Event::TestAgent),
        "enter" => Some(match (check, &st.login) {
            (Some(c), _) if c.git.is_none() => Event::Copy(INSTALL_GIT.into()),
            (Some(c), _) if !c.gh => Event::Copy(INSTALL_GH.into()),
            (Some(c), _) if c.offline.is_some() => Event::Recheck,
            (Some(c), Login::Idle | Login::Failed(_)) if c.user.is_none() => Event::SignIn,
            (Some(c), Login::Code(_)) if c.user.is_none() => Event::OpenDevicePage,
            _ => Event::Close,
        }),
        digit => {
            let n = digit.parse::<usize>().ok()?.checked_sub(1)?;
            let c = check.filter(|c| !c.agent_ok)?;
            if c.agents.is_empty() {
                INSTALL.get(n).map(|&(_, cmd)| Event::Copy(cmd.into()))
            } else {
                c.agents.get(n).map(|&(_, cmd)| Event::UseAgent(cmd))
            }
        }
    }
}

const INSTALL_GH: &str = shell::platform::INSTALL_GH;

fn button(
    t: &Theme,
    id: &'static str,
    kind: ButtonKind,
    label: &str,
    key: &str,
    ev: Event,
    on: &Handler,
) -> gpui::Stateful<gpui::Div> {
    let on = on.clone();
    components::button(t, id, kind, None, label, Some(key))
        .on_click(move |_, _, cx| on(ev.clone(), cx))
}

fn command(
    t: &Theme,
    id: (&'static str, usize),
    cmd: &str,
    key: Option<&str>,
    on: &Handler,
) -> gpui::Div {
    let on = on.clone();
    let text = cmd.to_string();
    // One line at any width: a command too long for it ends in "…" (Copy
    // still copies all of it), so every row of the list looks the same.
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_x(px(8.))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .px(px(8.))
                .py(px(3.))
                .rounded(px(crate::settings::rr(6.)))
                .bg(rgba(t.colors.glass_hover))
                .font_family(crate::diffview::mono())
                .text_size(crate::components::fs(13.))
                .whitespace_nowrap()
                .child(cmd.to_string()),
        )
        .child(
            div()
                .id(id)
                .flex_none()
                .cursor_pointer()
                .text_size(crate::components::fs(13.))
                .text_color(rgb(t.colors.ink))
                .on_click(move |_, _, cx| on(Event::Copy(text.clone()), cx))
                .child("Copy"),
        )
        .children(key.map(|k| components::keycap(t, k.to_string())))
}

/// One line of the list (user, 2026-12-15, the setup in
/// `popups-mock.html`): its state as a small round mark, the name, what was
/// found or what to do, and an action on the right.
fn row(
    t: &Theme,
    state: Option<bool>,
    name: &str,
    body: gpui::Div,
    right: Option<gpui::AnyElement>,
) -> gpui::Div {
    let mark = match state {
        Some(true) => div()
            .bg(rgba(components::with_alpha(t.colors.success, 0x22)))
            .text_color(rgb(t.colors.success))
            .child("✓"),
        Some(false) => div()
            .bg(rgba(components::with_alpha(t.colors.deletion, 0x22)))
            .text_color(rgb(t.colors.deletion))
            .child("!"),
        None => div()
            .text_color(rgb(t.colors.ink))
            .child(components::spinner()),
    };
    // Completed checks fit on a single line. Keep instructions and errors free to wrap.
    if state == Some(true) {
        return div()
            .min_h(px(52.))
            .px(px(14.))
            .py(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                mark.size(px(22.))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(components::fs(12.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name.to_string()),
            )
            .child(div().flex_1().min_w_0())
            .child(
                body.min_w_0()
                    .text_size(components::fs(13.))
                    .text_color(rgb(t.colors.muted)),
            )
            .children(right);
    }
    div()
        .min_h(px(58.))
        .px(px(14.))
        .py(px(10.))
        .flex()
        .items_start()
        .gap(px(12.))
        .child(
            mark.size(px(22.))
                .mt(px(8.))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(crate::components::fs(12.))
                .font_weight(FontWeight::BOLD),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.to_string()),
                )
                .child(
                    body.text_size(crate::components::fs(13.))
                        .text_color(rgb(t.colors.muted)),
                ),
        )
        .children(right.map(|r| div().flex_none().mt(px(6.)).child(r)))
}

/// A quiet link on the right of a row: its words and its key.
fn link(
    t: &Theme,
    id: &'static str,
    label: &str,
    key: &str,
    ev: Event,
    on: &Handler,
) -> gpui::AnyElement {
    let on = on.clone();
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(crate::components::fs(13.))
        .text_color(rgb(t.colors.muted))
        .px(px(8.))
        .min_h(px(30.))
        .rounded(px(7.))
        .hover(|d| {
            d.bg(rgba(t.colors.glass_hover))
                .text_color(rgb(t.colors.ink))
        })
        .child(label.to_string())
        .child(components::keycap(t, key.to_string()))
        .on_click(move |_, _, cx| on(ev.clone(), cx))
        .into_any_element()
}

fn git_row(t: &Theme, check: Option<&Check>, on: &Handler) -> gpui::Div {
    match check {
        None => row(t, None, "Git", div().child("Looking for git…"), None),
        Some(Check { git: Some(v), .. }) => row(t, Some(true), "Git", div().child(v.clone()), None),
        Some(_) => row(
            t,
            Some(false),
            "Git",
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child("Pull requests are checked out with git. Install it:")
                .child(command(t, ("copy-git", 0), INSTALL_GIT, Some("↵"), on)),
            None,
        ),
    }
}

fn github_row(t: &Theme, st: &State, on: &Handler) -> gpui::Div {
    match &st.check {
        None => row(
            t,
            None,
            "GitHub",
            div().child("Asking gh who you are…"),
            None,
        ),
        Some(c) if !c.gh => row(
            t,
            Some(false),
            "GitHub",
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child("Pinchline talks to GitHub through its CLI. Install it:")
                .child(command(
                    t,
                    ("copy-gh", 0),
                    INSTALL_GH,
                    c.git.is_some().then_some("↵"),
                    on,
                )),
            None,
        ),
        Some(Check {
            offline: Some(e), ..
        }) => row(
            t,
            Some(false),
            "GitHub",
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child("GitHub can't be reached. Check the connection.")
                .child(
                    div()
                        .text_size(crate::components::fs(12.))
                        .text_color(rgb(t.colors.faint))
                        .child(e.lines().next().unwrap_or_default().to_string()),
                ),
            None,
        ),
        Some(Check { user: Some(u), .. }) => row(
            t,
            Some(true),
            "GitHub",
            div().child(format!("Signed in as {u}")),
            None,
        ),
        Some(_) => match &st.login {
            Login::Idle => row(
                t,
                Some(false),
                "GitHub",
                div().child("gh is installed but not signed in."),
                Some(
                    button(
                        t,
                        "sign-in",
                        ButtonKind::Primary,
                        "Sign in",
                        "↵",
                        Event::SignIn,
                        on,
                    )
                    .into_any_element(),
                ),
            ),
            Login::Starting => row(
                t,
                None,
                "GitHub",
                div().child("Starting the sign-in…"),
                None,
            ),
            Login::Code(code) => row(
                t,
                None,
                "GitHub",
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child("Enter this code on GitHub (it is on your clipboard):")
                    .child(
                        div()
                            .font_family(crate::diffview::mono())
                            .text_size(crate::components::fs(20.))
                            .text_color(rgb(t.colors.ink))
                            .child(code.clone()),
                    ),
                Some(
                    button(
                        t,
                        "device-page",
                        ButtonKind::Card,
                        "Open GitHub",
                        "↵",
                        Event::OpenDevicePage,
                        on,
                    )
                    .into_any_element(),
                ),
            ),
            Login::Failed(e) => row(
                t,
                Some(false),
                "GitHub",
                div()
                    .text_color(rgb(t.colors.deletion))
                    .child(format!("Sign-in failed: {e}")),
                Some(
                    button(
                        t,
                        "sign-in",
                        ButtonKind::Primary,
                        "Try again",
                        "↵",
                        Event::SignIn,
                        on,
                    )
                    .into_any_element(),
                ),
            ),
        },
    }
}

fn agent_row(t: &Theme, st: &State, on: &Handler) -> gpui::Div {
    let cmd_now = crate::settings::agent_cmd();
    match &st.check {
        None => row(
            t,
            None,
            "AI agent",
            div().child("Looking for the agent…"),
            None,
        ),
        Some(c) if c.agent_ok => match &st.test {
            Test::Idle | Test::Running => row(
                t,
                None,
                "AI agent",
                div().child(format!(
                    "Starting {} to check it answers…",
                    program_name(&cmd_now)
                )),
                None,
            ),
            Test::Ok(model) => row(
                t,
                Some(true),
                &crate::settings::agent_label(&cmd_now),
                div().child(model.clone()),
                Some(
                    components::icon_button(
                        t,
                        "agent-settings",
                        crate::assets::Icon::Settings,
                        false,
                    )
                    .tooltip(components::tooltip(
                        t,
                        "Change agent in Settings",
                        Some("⌘,"),
                    ))
                    .on_click({
                        let on = on.clone();
                        move |_, _, cx| on(Event::Settings, cx)
                    })
                    .into_any_element(),
                ),
            ),
            Test::Failed(e) => row(
                t,
                Some(false),
                "AI agent",
                div().text_color(rgb(t.colors.deletion)).child(format!(
                    "{} did not answer: {}",
                    program_name(&cmd_now),
                    crate::ask::tidy_error(e)
                )),
                Some(link(
                    t,
                    "agent-retest",
                    "Test again",
                    "t",
                    Event::TestAgent,
                    on,
                )),
            ),
        },
        Some(c) => {
            let installed = !c.agents.is_empty();
            row(
                t,
                Some(false),
                "AI agent",
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(format!(
                        "{} isn't installed on this Mac.",
                        program_name(&cmd_now)
                    ))
                    .when(installed, |d| {
                        d.child(div().flex().flex_wrap().gap(px(8.)).children(
                            c.agents.iter().enumerate().map(|(i, &(name, cmd))| {
                                let on = on.clone();
                                let key = (i + 1).to_string();
                                components::button(
                                    t,
                                    ("use-agent", i),
                                    ButtonKind::Card,
                                    None,
                                    &format!("Use {name}"),
                                    Some(&key),
                                )
                                .on_click(move |_, _, cx| on(Event::UseAgent(cmd), cx))
                            }),
                        ))
                    })
                    .when(!installed, |d| {
                        d.child("Install one; it uses your own account with that provider:")
                            .children(INSTALL.iter().enumerate().map(|(i, (name, cmd))| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_x(px(10.))
                                    .child(
                                        div()
                                            .w(px(96.))
                                            .flex_none()
                                            .text_color(rgb(t.colors.ink))
                                            .child(name.to_string()),
                                    )
                                    .child(command(
                                        t,
                                        ("copy-agent", i),
                                        cmd,
                                        Some(&(i + 1).to_string()),
                                        on,
                                    ))
                            }))
                    }),
                None,
            )
        }
    }
}

/// The checklist over a dimmed screen: one list, one line a check, the
/// checks (the agent's too) running by themselves.
pub fn render(t: &Theme, st: &State, on: &Handler) -> gpui::Div {
    let check = st.check.as_ref();
    let ready = check.is_some_and(Check::all_good) && matches!(st.test, Test::Ok(_) | Test::Idle);
    // GitHub works but no agent: reviewing without AI is fine.
    let no_ai = check.is_some_and(|c| c.git.is_some() && c.user.is_some() && !c.agent_ok)
        || matches!(st.test, Test::Failed(_));
    let busy = st.checking_since.is_some() || st.test == Test::Running;
    let rows = [
        git_row(t, check, on),
        github_row(t, st, on),
        agent_row(t, st, on),
    ];
    let list = div()
        .flex()
        .flex_col()
        .rounded(px(crate::settings::rr(10.)))
        .border_1()
        .border_color(rgba(t.colors.hairline_strong))
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(|(i, r)| {
            r.when(i > 0, |d| {
                d.border_t_1().border_color(rgba(t.colors.hairline))
            })
        }));
    let main = if ready && !busy {
        button(
            t,
            "setup-close",
            ButtonKind::Primary,
            "Start reviewing",
            "↵",
            Event::Close,
            on,
        )
    } else if no_ai && !busy {
        button(
            t,
            "setup-close",
            ButtonKind::Secondary,
            "Review without AI",
            "↵",
            Event::Close,
            on,
        )
    } else {
        button(
            t,
            "setup-close",
            ButtonKind::Secondary,
            "Later",
            "esc",
            Event::Close,
            on,
        )
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        // The screen behind is dimmed and out of reach: no hover, no click.
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(components::with_alpha(t.colors.sunken, 0xb3)))
        .child(
            div()
                .id("setup-card")
                .w(px(560.))
                .max_w_full()
                .max_h_full()
                .overflow_y_scroll()
                .rounded(px(crate::settings::rr(12.)))
                .border_1()
                .border_color(rgba(t.colors.hairline_strong))
                .bg(rgba(t.colors.glass_strong))
                .shadow_lg()
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(gpui::img("AppIcon.svg").size(px(38.)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(crate::components::fs(18.))
                                .font_weight(FontWeight::BOLD)
                                .child("Set up Pinchline"),
                        )
                        .child(
                            div()
                                .text_size(crate::components::fs(13.))
                                .text_color(rgb(t.colors.muted))
                                .child(if busy {
                                    "Checking this Mac…"
                                } else {
                                    "Checked on this Mac just now."
                                }),
                        ),
                )
                .child(list)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(link(
                            t,
                            "setup-recheck",
                            "Check again",
                            "r",
                            Event::Recheck,
                            on,
                        ))
                        .child(div().flex_1())
                        .child(main),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreachable_github_asks_to_check_again_not_to_sign_in() {
        let st = State {
            check: Some(Check {
                git: Some("git 2.47.1".into()),
                gh: true,
                offline: Some("dial tcp 140.82.121.4:443: i/o timeout".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(key(&st, "enter"), Some(Event::Recheck));
    }

    #[test]
    fn setup_shows_the_provider_name() {
        assert_eq!(crate::settings::agent_label("codex-acp"), "Codex");
        assert_eq!(
            crate::settings::agent_label("claude-code-acp --model=sonnet"),
            "Claude Code"
        );
    }
    #[test]
    fn the_message_names_the_program_not_the_command() {
        assert_eq!(program_name("omp --mode acp --model x/y:free"), "omp");
        assert_eq!(program_name("/opt/bin/claude-code-acp"), "claude-code-acp");
        assert_eq!(program_name("C:\\tools\\agent.exe --acp"), "agent.exe");
        assert_eq!(program_name("gemini"), "gemini");
    }

    #[test]
    fn keys_do_the_next_thing() {
        let mut st = State {
            check: Some(Check {
                git: Some("git 2.47.1".into()),
                gh: true,
                user: None,
                offline: None,
                agent_ok: false,
                agents: vec![("omp", "omp acp"), ("Claude Code", "claude-code-acp")],
            }),
            login: Login::Idle,
            ..State::default()
        };
        assert_eq!(key(&st, "t"), None);
        assert_eq!(key(&st, "enter"), Some(Event::SignIn));
        assert_eq!(key(&st, "2"), Some(Event::UseAgent("claude-code-acp")));
        assert_eq!(key(&st, "3"), None);
        st.login = Login::Code("ABCD-1234".into());
        assert_eq!(key(&st, "enter"), Some(Event::OpenDevicePage));
        st.check.as_mut().unwrap().user = Some("me".into());
        assert_eq!(key(&st, "enter"), Some(Event::Close));
        assert_eq!(key(&st, "r"), Some(Event::Recheck));
        st.check.as_mut().unwrap().agents.clear();
        assert_eq!(key(&st, "1"), Some(Event::Copy(INSTALL[0].1.into())));
    }

    #[test]
    fn test_key_needs_a_found_agent() {
        let mut st = State {
            check: Some(Check {
                git: Some("git 2.47.1".into()),
                gh: true,
                user: Some("me".into()),
                offline: None,
                agent_ok: true,
                agents: Vec::new(),
            }),
            ..State::default()
        };
        assert_eq!(key(&st, "t"), Some(Event::TestAgent));
        st.check.as_mut().unwrap().agent_ok = false;
        assert_eq!(key(&st, "t"), None);
        assert!(!st.busy());
        st.testing_since = Some(Instant::now());
        assert!(st.busy());
    }

    #[test]
    fn install_list_starts_with_the_default_agent() {
        assert_eq!(INSTALL[0].0, "omp");
        assert!(INSTALL.iter().any(|(n, _)| *n == "OpenCode"));
    }

    #[test]
    fn git_reads_as_its_version() {
        assert_eq!(
            git_label("git version 2.39.5 (Apple Git-154)\n"),
            "git 2.39.5"
        );
        assert_eq!(git_label("git version 2.47.1"), "git 2.47.1");
    }

    #[test]
    fn finds_the_device_code() {
        assert_eq!(
            device_code("! First copy your one-time code: AB12-CD34").as_deref(),
            Some("AB12-CD34")
        );
        assert_eq!(device_code("! First copy your one-time code: nope"), None);
        assert_eq!(device_code("Open this URL to continue"), None);
    }

    #[test]
    fn ready_needs_all_three() {
        let mut c = Check {
            git: Some("git 2.47.1".into()),
            gh: true,
            user: Some("me".into()),
            offline: None,
            agent_ok: true,
            agents: Vec::new(),
        };
        assert!(c.all_good());
        c.user = None;
        assert!(!c.all_good());
        c.user = Some("me".into());
        c.git = None;
        assert!(!c.all_good());
    }
}
