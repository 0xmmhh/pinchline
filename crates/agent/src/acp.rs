//! A minimal Agent Client Protocol client (T-070): JSON-RPC 2.0, one message
//! per line, over an agent subprocess's stdio (`omp --mode acp`,
//! `opencode acp`, …).
//!
//! The client is synchronous: a reader thread routes responses to whoever
//! waits on their id and `session/update` notifications to the running
//! prompt. Requests from the agent are answered so it never stalls:
//! permission prompts follow the client's [`Policy`] (`permissions.rs`),
//! file-system and terminal calls are refused (the client advertises
//! neither).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::AgentError;
use crate::permissions::{self, Policy, Verdict};

/// The agent the app starts unless `PINCHLINE_AGENT_CMD` names another ACP
/// agent (`opencode acp`, …). The user picked omp (2026-11-27).
pub const DEFAULT_AGENT_CMD: &str = "omp --mode acp";

/// The command to start the agent with.
pub fn agent_cmd() -> String {
    std::env::var("PINCHLINE_AGENT_CMD").unwrap_or_else(|_| DEFAULT_AGENT_CMD.to_string())
}

/// `PATH` as the user's login shell sets it. An app started from Finder or
/// the Dock gets a minimal `PATH` without `~/.local/bin`, Homebrew and the like.
pub fn login_path() -> Option<String> {
    // Windows apps get the full user PATH from Explorer; there is no login shell.
    if cfg!(windows) {
        return None;
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let out = shell::platform::command(shell)
        .args(["-lc", "printf %s \"$PATH\""])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let login = String::from_utf8(out.stdout).ok()?;
    if login.trim().is_empty() {
        return None;
    }
    // A login shell skips `~/.bashrc` and `~/.zshrc`, where installers often
    // add `~/.local/bin`: keep what this app was started with as well.
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&login).collect();
    if let Some(own) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&own) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    std::env::join_paths(dirs)
        .ok()
        .and_then(|p| p.into_string().ok())
}

/// One thing the agent reported while answering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// A piece of the answer text.
    Text(String),
    /// A piece of the agent's visible reasoning.
    Thought(String),
    /// A tool call started: `read: src/a.rs`.
    Tool {
        id: String,
        title: String,
        kind: String,
    },
    /// A tool call finished (`ok` = completed, not failed).
    ToolDone { id: String, ok: bool },
    /// The agent asked to do something and was allowed or refused
    /// (`permissions::decide`): `read src/a.rs`, `open https://…`.
    Permission { what: String, allowed: bool },
}

/// Decode a `session/update` notification's params.
pub fn parse_update(params: &Value) -> Option<Update> {
    let u = params.get("update")?;
    let text = |v: &Value| {
        v.get("content")
            .and_then(|c| c.get("text"))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let s = |k: &str| u.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match u.get("sessionUpdate")?.as_str()? {
        "agent_message_chunk" => text(u).map(Update::Text),
        "agent_thought_chunk" => text(u).map(Update::Thought),
        "tool_call" => Some(Update::Tool {
            id: s("toolCallId"),
            title: s("title"),
            kind: s("kind"),
        }),
        "tool_call_update" => match u.get("status").and_then(Value::as_str) {
            Some("completed") => Some(Update::ToolDone {
                id: s("toolCallId"),
                ok: true,
            }),
            Some("failed") => Some(Update::ToolDone {
                id: s("toolCallId"),
                ok: false,
            }),
            _ => None,
        },
        _ => None,
    }
}

enum Event {
    Update(Update),
    Response(Result<Value, String>),
}

type Pending = Arc<Mutex<HashMap<u64, Sender<Event>>>>;
/// Where each session's `session/update` notifications go while one of its
/// prompts runs (review 2026-12-06, CQ-5: one slot for all sessions mixed
/// two answers that ran at once).
type Updates = Arc<Mutex<HashMap<String, Sender<Event>>>>;

/// The longest line read from the agent; a longer one is skipped whole.
const MAX_LINE: u64 = 16 << 20;

/// The next line of `r` without its newline: `None` at the end, an empty
/// line for one longer than `MAX_LINE` (it is read past, not kept).
fn next_line<R: BufRead>(r: &mut R) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let n = std::io::Read::take(&mut *r, MAX_LINE)
        .read_until(b'\n', &mut buf)
        .ok()?;
    if n == 0 {
        return None;
    }
    if buf.last() != Some(&b'\n') && n as u64 == MAX_LINE {
        // Too long: drop the rest of it in pieces.
        loop {
            let mut rest = Vec::new();
            match std::io::Read::take(&mut *r, MAX_LINE).read_until(b'\n', &mut rest) {
                Ok(0) => return None,
                Ok(_) if rest.last() == Some(&b'\n') => return Some(Vec::new()),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }
    Some(buf)
}

/// A provider option. IDs are protocol data, never shell arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
}

fn model_config(response: &Value) -> Option<&Value> {
    response["configOptions"]
        .as_array()?
        .iter()
        .find(|c| (c["category"] == "model" || c["id"] == "model") && c["type"] == "select")
}

fn active_model(response: &Value) -> Option<String> {
    let id = model_config(response)
        .and_then(|c| c["currentValue"].as_str())
        .or_else(|| response["models"]["currentModelId"].as_str())?
        .trim();
    if id.is_empty() {
        return None;
    }
    Some(
        model_options(response)
            .1
            .into_iter()
            .find(|m| m.id == id)
            .map_or_else(|| id.to_owned(), |m| m.name),
    )
}

fn model_options(response: &Value) -> (Option<&str>, Vec<Model>) {
    let config = model_config(response);
    let (key, items, field) = match config {
        Some(c) => (c["id"].as_str(), &c["options"], "value"),
        None => (None, &response["models"]["availableModels"], "modelId"),
    };
    let mut models = vec![];
    for group in items.as_array().into_iter().flatten() {
        let options = group["options"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(group));
        for opt in options {
            if let Some(id) = opt[field].as_str().filter(|s| !s.is_empty()) {
                models.push(Model {
                    id: id.into(),
                    name: opt["name"].as_str().unwrap_or(id).into(),
                });
            }
        }
    }
    (key, models)
}

/// A running agent and its stdio.
pub struct AcpClient {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    next_id: AtomicU64,
    pending: Pending,
    /// Where `session/update` notifications go while a prompt runs.
    updates: Updates,
}

fn send_line(stdin: &Mutex<ChildStdin>, msg: &Value) -> Result<(), AgentError> {
    let mut w = stdin
        .lock()
        .map_err(|_| AgentError("stdin poisoned".into()))?;
    writeln!(w, "{msg}")
        .and_then(|_| w.flush())
        .map_err(|e| AgentError(format!("agent stdin: {e}")))
}

impl AcpClient {
    /// Start `cmd` (run by `/bin/sh -c`, `cmd /C` on Windows, with `path` as `PATH` when given)
    /// in `cwd` and complete the `initialize` handshake.
    pub fn spawn(
        cmd: &str,
        cwd: &Path,
        path: Option<&str>,
        policy: Policy,
    ) -> Result<Self, AgentError> {
        Self::spawn_within(cmd, cwd, path, Duration::from_secs(60), policy)
            .map(|(client, _)| client)
    }

    /// Start `cmd`, complete the handshake within `timeout` and return the
    /// agent's `initialize` answer too (its name and version are in
    /// `agentInfo`). The Setup screen's "Test connection" uses it.
    pub fn spawn_within(
        cmd: &str,
        cwd: &Path,
        path: Option<&str>,
        timeout: Duration,
        policy: Policy,
    ) -> Result<(Self, Value), AgentError> {
        let policy = Arc::new(policy);
        let mut command = shell::platform::shell_command(cmd);
        command
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(p) = path {
            command.env("PATH", p);
        }
        let mut child = command
            .spawn()
            .map_err(|e| AgentError(format!("could not start `{cmd}`: {e}")))?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().expect("piped stdin")));
        let stdout = child.stdout.take().expect("piped stdout");
        let pending: Pending = Arc::default();
        let updates: Updates = Arc::default();
        {
            let (pending, updates, stdin) = (pending.clone(), updates.clone(), stdin.clone());
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                while let Some(line) = next_line(&mut reader) {
                    let Ok(msg) = serde_json::from_slice::<Value>(&line) else {
                        continue;
                    };
                    route(&msg, &pending, &updates, &stdin, &policy);
                }
                // The agent went away: fail everyone still waiting.
                for (_, tx) in pending
                    .lock()
                    .map(|mut p| p.drain().collect::<Vec<_>>())
                    .unwrap_or_default()
                {
                    let _ = tx.send(Event::Response(Err("the agent exited".into())));
                }
            });
        }
        let client = Self {
            child,
            stdin,
            next_id: AtomicU64::new(0),
            pending,
            updates,
        };
        // An agent that is missing or not logged in dies before answering.
        let explain = |e: AgentError| {
            AgentError(format!(
                "`{cmd}` did not start ({}). Check that it is installed and signed in, or choose another agent in Settings (⌘,).",
                e.0
            ))
        };
        let info = client
            .request(
                "initialize",
                json!({
                    "protocolVersion": 1,
                    "clientCapabilities": {
                        "fs": { "readTextFile": false, "writeTextFile": false },
                        "terminal": false
                    }
                }),
                timeout,
            )
            .map_err(explain)?;
        Ok((client, info))
    }

    fn send_request(
        &self,
        method: &str,
        params: Value,
        tx: Sender<Event>,
    ) -> Result<u64, AgentError> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.pending
            .lock()
            .map_err(|_| AgentError("pending poisoned".into()))?
            .insert(id, tx);
        send_line(
            &self.stdin,
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
        )?;
        Ok(id)
    }

    /// Send a request and wait for its result.
    pub fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, AgentError> {
        let (tx, rx) = mpsc::channel();
        self.send_request(method, params, tx)?;
        // One deadline for the whole request: updates do not extend it.
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match rx.recv_timeout(left) {
                Ok(Event::Response(r)) => return r.map_err(AgentError),
                Ok(Event::Update(_)) => {}
                Err(_) => return Err(AgentError(format!("`{method}` timed out"))),
            }
        }
    }

    /// Discover models without sending a prompt. Older adapters expose
    /// the choices only in their session creation response.
    pub fn models(cmd: &str, cwd: &Path, path: Option<&str>) -> Result<Vec<Model>, AgentError> {
        let timeout = Duration::from_secs(20);
        let (client, info) = Self::spawn_within(cmd, cwd, path, timeout, Policy::reading(cwd))?;
        let response = client.model_info(&info, cwd, timeout)?;
        Ok(model_options(&response).1)
    }

    pub fn default_model(&self, info: &Value, cwd: &Path) -> Option<String> {
        self.model_info(info, cwd, Duration::from_secs(8))
            .ok()
            .and_then(|r| active_model(&r))
    }

    fn model_info(&self, info: &Value, cwd: &Path, timeout: Duration) -> Result<Value, AgentError> {
        let method = if info
            .pointer("/agentCapabilities/sessionCapabilities/options")
            .is_some_and(Value::is_object)
        {
            "session/options"
        } else {
            "session/new"
        };
        self.request(method, json!({"cwd":cwd,"mcpServers":[]}), timeout)
    }

    pub fn new_session(&self, cwd: &Path) -> Result<String, AgentError> {
        self.session_with_model(cwd, None)
    }

    pub fn session_with_model(
        &self,
        cwd: &Path,
        model: Option<&str>,
    ) -> Result<String, AgentError> {
        let timeout = Duration::from_secs(120);
        let r = self.request("session/new", json!({"cwd":cwd, "mcpServers":[]}), timeout)?;
        let session = r["sessionId"]
            .as_str()
            .ok_or_else(|| AgentError("session/new without a sessionId".into()))?;
        if let Some(id) = model {
            let (key, models) = model_options(&r);
            if !models.iter().any(|m| m.id == id) {
                return Err(AgentError(
                    "This agent no longer offers the selected model. Choose another in Settings."
                        .into(),
                ));
            }
            if let Some(key) = key {
                self.request(
                    "session/set_config_option",
                    json!({"sessionId":session,"configId":key,"value":id}),
                    timeout,
                )?;
            } else {
                self.request(
                    "session/set_model",
                    json!({"sessionId":session,"modelId":id}),
                    timeout,
                )?;
            }
        }
        Ok(session.to_owned())
    }

    /// Ask `text` in `session`, calling `on` for every update as it streams.
    /// Returns the stop reason (`end_turn`, `cancelled`, …).
    pub fn prompt(
        &self,
        session: &str,
        text: &str,
        mut on: impl FnMut(Update),
    ) -> Result<String, AgentError> {
        let (tx, rx): (Sender<Event>, Receiver<Event>) = mpsc::channel();
        self.updates
            .lock()
            .map_err(|_| AgentError("updates poisoned".into()))?
            .insert(session.to_string(), tx.clone());
        self.send_request(
            "session/prompt",
            json!({ "sessionId": session, "prompt": [{ "type": "text", "text": text }] }),
            tx,
        )?;
        let result = loop {
            match rx.recv() {
                Ok(Event::Update(u)) => on(u),
                Ok(Event::Response(r)) => break r.map_err(AgentError),
                Err(_) => break Err(AgentError("the agent exited".into())),
            }
        };
        if let Ok(mut u) = self.updates.lock() {
            u.remove(session);
        }
        let r = result?;
        Ok(r.get("stopReason")
            .and_then(Value::as_str)
            .unwrap_or("end_turn")
            .to_string())
    }

    /// Ask the agent to stop the running prompt (it then answers `cancelled`).
    pub fn cancel(&self, session: &str) -> Result<(), AgentError> {
        send_line(
            &self.stdin,
            &json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } }),
        )
    }

    /// A handle that can cancel from another thread while `prompt` blocks.
    pub fn canceller(&self, session: &str) -> Canceller {
        Canceller {
            stdin: self.stdin.clone(),
            session: session.to_string(),
        }
    }
}

/// Cancels a session's running prompt from any thread.
#[derive(Clone)]
pub struct Canceller {
    stdin: Arc<Mutex<ChildStdin>>,
    session: String,
}

impl Canceller {
    pub fn cancel(&self) {
        let _ = send_line(
            &self.stdin,
            &json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": self.session } }),
        );
    }
}

impl Drop for AcpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Deliver one incoming message: a response, a notification, or a request
/// from the agent (answered here).
fn route(
    msg: &Value,
    pending: &Pending,
    updates: &Updates,
    stdin: &Arc<Mutex<ChildStdin>>,
    policy: &Arc<Policy>,
) {
    let id = msg.get("id");
    let method = msg.get("method").and_then(Value::as_str);
    match (id, method) {
        // A response to one of our requests.
        (Some(id), None) => {
            let Some(id) = id.as_u64() else { return };
            let Some(tx) = pending.lock().ok().and_then(|mut p| p.remove(&id)) else {
                return;
            };
            let result = match (msg.get("result"), msg.get("error")) {
                (_, Some(e)) => Err(error_text(e)),
                (Some(r), None) => Ok(r.clone()),
                (None, None) => Ok(Value::Null),
            };
            let _ = tx.send(Event::Response(result));
        }
        // A notification.
        (None, Some("session/update")) => {
            let params = msg.get("params");
            let session = params
                .and_then(|p| p.get("sessionId"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            if let Some(u) = params.and_then(parse_update)
                && let Some(tx) = updates.lock().ok().and_then(|u| u.get(session).cloned())
            {
                let _ = tx.send(Event::Update(u));
            }
        }
        // The agent asks to do something: the policy decides, or the user
        // when the policy says to ask (on a thread of its own, so the
        // agent's other messages keep flowing meanwhile).
        (Some(id), Some("session/request_permission")) => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            let answer = Answer {
                id: id.clone(),
                params: params.clone(),
                session: params
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                updates: updates.clone(),
                stdin: stdin.clone(),
            };
            match permissions::decide(policy, &params) {
                Verdict::Allow(what) => answer.send(what, true),
                Verdict::Refuse(what) => answer.send(what, false),
                Verdict::Ask(ask) => match policy.asker.clone() {
                    Some(asker) => {
                        std::thread::spawn(move || {
                            let allowed = asker(&ask);
                            answer.send(format!("open {}", ask.target), allowed);
                        });
                    }
                    None => answer.send(format!("open {}: nobody to ask", ask.target), false),
                },
            }
        }
        // Any other request from the agent: always answer.
        (Some(id), Some(m)) => {
            let reply = json!({ "jsonrpc": "2.0", "id": id,
                    "error": { "code": -32601, "message": format!("{m} is not supported") } });
            let _ = send_line(stdin, &reply);
        }
        _ => {}
    }
}

/// The answer to one permission request, and where to report it.
struct Answer {
    id: Value,
    params: Value,
    session: String,
    updates: Updates,
    stdin: Arc<Mutex<ChildStdin>>,
}

impl Answer {
    fn send(self, what: String, allowed: bool) {
        eprintln!(
            "pinchline: agent {}: {what}",
            if allowed { "allowed" } else { "refused" }
        );
        let result = permissions::outcome(&self.params, allowed);
        let _ = send_line(
            &self.stdin,
            &json!({ "jsonrpc": "2.0", "id": self.id, "result": result }),
        );
        if let Some(tx) = self
            .updates
            .lock()
            .ok()
            .and_then(|u| u.get(&self.session).cloned())
        {
            let _ = tx.send(Event::Update(Update::Permission { what, allowed }));
        }
    }
}

/// The reason in a JSON-RPC error. Agents often put a generic message
/// ("Internal error") in `message` and the real reason in `data`: omp sends
/// `{"details": "No API key found for …"}` there (user, 2026-12-13: the
/// app said only "Internal error").
fn error_text(e: &Value) -> String {
    let message = e
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("agent error");
    let data = e.get("data");
    let details = data
        .and_then(|d| d.get("details").or_else(|| d.get("message")))
        .and_then(Value::as_str)
        .or_else(|| data.and_then(Value::as_str))
        .map(str::trim)
        .filter(|d| !d.is_empty());
    match details {
        Some(d) => d.to_string(),
        None => message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn setup_uses_the_active_model_instead_of_the_first_choice() {
        let r = json!({"configOptions":[{"type":"select","category":"model","id":"models","currentValue":"b","options":[{"value":"a"},{"value":"b","name":"Second"}]}]});
        assert_eq!(active_model(&r).as_deref(), Some("Second"));
        assert_eq!(
            active_model(&json!({"models":{"currentModelId":"legacy"}})).as_deref(),
            Some("legacy")
        );
        assert_eq!(active_model(&Value::Null), None);
    }
    #[test]
    fn provider_models_include_grouped_and_legacy_options_only() {
        let r = json!({"configOptions":[{"type":"select","id":"mode","options":[{"value":"ignored"}]},
          {"id":"engine","category":"model","type":"select","options":[{"group":"a","options":[{"value":"a/b","name":"B"}]},{"value":"c"}]}]});
        let (key, options) = model_options(&r);
        assert_eq!(key, Some("engine"));
        assert_eq!(options[0].name, "B");
        assert_eq!(options[1].id, "c");
        let legacy = json!({"models":{"availableModels":[{"modelId":"old"}]}});
        assert_eq!(model_options(&legacy).1[0].id, "old");
        assert!(model_options(&Value::Null).1.is_empty());
    }

    #[test]
    fn an_error_gives_the_agents_reason_not_internal_error() {
        let e = serde_json::json!({"code": -32603, "message": "Internal error",
            "data": {"details": "No API key found for experiential.\n\nUse /login"}});
        assert_eq!(
            error_text(&e),
            "No API key found for experiential.\n\nUse /login"
        );
        let plain = serde_json::json!({"code": -32601, "message": "session/load is not supported"});
        assert_eq!(error_text(&plain), "session/load is not supported");
        let text =
            serde_json::json!({"code": 1, "message": "Internal error", "data": "rate limited"});
        assert_eq!(error_text(&text), "rate limited");
    }

    use super::*;

    #[test]
    fn updates_decode_text_tools_and_completions() {
        let u = |v: Value| parse_update(&json!({ "sessionId": "s", "update": v }));
        assert_eq!(
            u(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Hi"}})),
            Some(Update::Text("Hi".into()))
        );
        assert_eq!(
            u(
                json!({"sessionUpdate":"tool_call","toolCallId":"t1","title":"read: a.rs","kind":"read"})
            ),
            Some(Update::Tool {
                id: "t1".into(),
                title: "read: a.rs".into(),
                kind: "read".into()
            })
        );
        assert_eq!(
            u(json!({"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"failed"})),
            Some(Update::ToolDone {
                id: "t1".into(),
                ok: false
            })
        );
        assert_eq!(
            u(json!({"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"in_progress"})),
            None
        );
        assert_eq!(u(json!({"sessionUpdate":"usage_update","used":1})), None);
    }

    /// A scripted agent: answers initialize, session/new, then streams a
    /// prompt with a permission request in the middle.
    const FAKE: &str = r#"
read l; echo '{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}'
read l; echo '{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s1"}}'
read l
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Hel"}}}}'
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"other","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"NOT MINE"}}}}'
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"t","title":"read: a.rs","kind":"read"}}}'
echo '{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"kind":"edit"},"options":[{"optionId":"ok","kind":"allow_once"},{"optionId":"no","kind":"reject_once"}]}}'
read answer
case "$answer" in *'"optionId":"no"'*) verdict=refused ;; *) verdict=allowed ;; esac
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"lo '"$verdict"'"}}}}'
echo '{"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}'
read l
"#;

    #[cfg(unix)] // the fake agent is a shell script
    #[test]
    fn a_scripted_agent_streams_an_answer_and_gets_its_permission_answered() {
        let cmd = format!("sh -c '{}'", FAKE.replace('\'', r"'\''"));
        let client =
            AcpClient::spawn(&cmd, Path::new("."), None, Policy::reading(Path::new("."))).unwrap();
        let session = client.new_session(Path::new(".")).unwrap();
        assert_eq!(session, "s1");
        let mut got = Vec::new();
        let stop = client.prompt(&session, "hi", |u| got.push(u)).unwrap();
        assert_eq!(stop, "end_turn");
        assert_eq!(
            got,
            vec![
                Update::Text("Hel".into()),
                Update::Tool {
                    id: "t".into(),
                    title: "read: a.rs".into(),
                    kind: "read".into()
                },
                Update::Permission {
                    what: "edit is not allowed while reviewing".into(),
                    allowed: false
                },
                Update::Text("lo refused".into()),
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_session_selects_only_a_model_offered_by_the_agent() {
        let script = r#"
read init
echo '{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1,"agentCapabilities":{}}}'
read new
echo '{"jsonrpc":"2.0","id":1,"result":{"sessionId":"review","configOptions":[{"type":"select","id":"engine","category":"model","options":[{"value":"vendor/one"}]}]}}'
read choice
for token in 'session/set_config_option' '"configId":"engine"' '"sessionId":"review"' '"value":"vendor/one"'; do
    case "$choice" in
        *"$token"*) ;;
        *) echo '{"jsonrpc":"2.0","id":2,"error":{"code":-32602,"message":"unexpected request"}}'; exit ;;
    esac
done
echo '{"jsonrpc":"2.0","id":2,"result":{}}'
read done
"#;
        let cmd = format!("sh -c '{}'", script.replace('\'', r"'\''"));
        let cwd = Path::new(".");
        let start = || AcpClient::spawn(&cmd, cwd, None, Policy::reading(cwd)).unwrap();
        assert_eq!(
            start().session_with_model(cwd, Some("vendor/one")).unwrap(),
            "review"
        );
        assert!(start().session_with_model(cwd, Some("absent")).is_err());
    }

    #[test]
    fn an_overlong_line_is_skipped_and_reading_goes_on() {
        let long = "x".repeat(MAX_LINE as usize + 10);
        let input = format!("first\n{long}\nlast\n");
        let mut r = std::io::Cursor::new(input.into_bytes());
        assert_eq!(next_line(&mut r).as_deref(), Some(&b"first\n"[..]));
        assert_eq!(next_line(&mut r).as_deref(), Some(&b""[..]));
        assert_eq!(next_line(&mut r).as_deref(), Some(&b"last\n"[..]));
        assert_eq!(next_line(&mut r), None);
    }

    #[test]
    fn a_missing_agent_is_an_error_not_a_hang() {
        let err = AcpClient::spawn(
            "exit 3",
            Path::new("."),
            None,
            Policy::reading(Path::new(".")),
        )
        .err()
        .unwrap();
        assert!(
            err.0.contains("exited") || err.0.contains("timed out"),
            "{err}"
        );
    }
}
