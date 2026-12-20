//! User settings (T-040): `~/Library/Application Support/pinchline/settings.json`.
//!
//! Each value resolves as: environment variable (dev and one-off runs) >
//! the file > the built-in default. The file is written with the defaults
//! on first run so there is something to edit; unknown keys are ignored and
//! missing ones take their default.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The ACP agent to start (`PINCHLINE_AGENT_CMD`).
    pub agent_cmd: Option<String>,
    pub agent_model: Option<String>,
    /// Opacity of the dark tint over the blurred desktop, 0–255
    /// (`PINCHLINE_GLASS_TINT`, hex).
    pub glass_tint: Option<u8>,
    /// "solid" (default), "glass" or "aurora" (`PINCHLINE_BACKDROP`).
    pub backdrop: Option<String>,
    /// Where PR repositories are cloned (`PINCHLINE_WORKSPACE`).
    pub workspace: Option<PathBuf>,
    /// The interface font; unset = the system font.
    pub ui_font: Option<String>,
    /// The user's own keys: action name → binding (`shell::keymap`, T-133).
    pub keys: Option<std::collections::BTreeMap<String, String>>,
    /// The colour palette's id (`shell::theme::PALETTES`); unset = the default.
    pub palette: Option<String>,
    /// The diff's monospace font (default Menlo).
    pub code_font: Option<String>,
    /// The diff's text size in px (rows stay 20 px tall).
    pub code_size: Option<u8>,
    /// The interface's text size in px (everything but code, T-156);
    /// 14 is the size the layout was drawn for.
    pub ui_size: Option<u8>,
    pub pane_style: Option<String>,
    /// "unified" (default) or "split" (T-106).
    pub diff_view: Option<String>,
    /// Wrap long lines instead of scrolling them sideways (T-124).
    pub diff_wrap: Option<bool>,
    /// Show the agent's notes in the diff (default on, T-144).
    pub ai_notes: Option<bool>,
    /// How strict the agent reviews: gentle, balanced, strict, critical
    /// (T-110). A PR marked important or critical raises it.
    pub strictness: Option<String>,
    /// "concise" (default) or "detailed" answers in the Ask panel.
    pub answer_style: Option<String>,
    /// The reviewer's own instructions to the agent, e.g. "Write in Polish".
    pub instructions: Option<String>,
    /// PR descriptions the agent drafts (`gd`): short, standard, detailed.
    pub desc_style: Option<String>,
    /// For whom the AI summary and steps are written: plain, junior, expert.
    pub explain: Option<String>,
    /// Extra words for drafted descriptions, e.g. a team template.
    pub desc_instructions: Option<String>,
    /// Look for a newer release once a day (default on; `view/update.rs`).
    pub check_updates: Option<bool>,
    pub show_shortcuts: Option<bool>,
    /// Have the agent prepare the top PR waiting for you while the queue is
    /// open (default on; the queue's preview, 2026-12-15).
    pub prepare_top: Option<bool>,
    /// The agent's web access: "ask" (default), "sites" or "never"
    /// (`agent::permissions::Fetch`).
    pub agent_fetch: Option<String>,
    /// Sites the agent may open without asking; unset = the defaults
    /// (`agent::permissions::DEFAULT_SITES`).
    pub fetch_sites: Option<Vec<String>>,
}

/// The look a new settings file starts with (the maintainer's own, T-200):
/// Cursor Dark, system interface font, OpenMono Nerd for code (T-214).
pub const PALETTE: &str = "cursor-dark";
/// The diff font and size when nothing is set.
pub const CODE_FONT: &str = "OpenMono Nerd";
pub const CODE_SIZE: u8 = 13;
/// The interface text size the layout is drawn for, and the sizes offered.
pub const UI_SIZE: u8 = 14;
/// The interface text size a new settings file starts with.
pub const DEFAULT_UI_SIZE: u8 = UI_SIZE;
pub const UI_SIZES: [u8; 5] = [12, 13, 14, 15, 16];

/// Code sizes that fit the fixed 20 px rows.
pub const CODE_SIZES: [u8; 4] = [12, 13, 14, 15];

impl Settings {
    /// What a fresh settings file holds: the current defaults.
    pub fn defaults() -> Self {
        Self {
            agent_cmd: Some(agent::acp::DEFAULT_AGENT_CMD.to_string()),
            agent_model: None,
            glass_tint: Some(crate::chrome::GLASS_TINT),
            backdrop: Some("solid".into()),
            workspace: None,
            ui_font: None,
            palette: Some(PALETTE.into()),
            keys: None,
            code_font: Some(CODE_FONT.into()),
            code_size: Some(CODE_SIZE),
            ui_size: Some(DEFAULT_UI_SIZE),
            pane_style: Some("inset".into()),
            diff_view: Some("unified".into()),
            diff_wrap: Some(false),
            ai_notes: Some(true),
            strictness: Some("balanced".into()),
            answer_style: Some("concise".into()),
            instructions: None,
            desc_style: Some("standard".into()),
            explain: Some("junior".into()),
            desc_instructions: None,
            check_updates: Some(true),
            show_shortcuts: Some(true),
            prepare_top: Some(true),
            agent_fetch: Some("ask".into()),
            fetch_sites: None,
        }
    }

    fn from_json(text: &str) -> serde_json::Result<Self> {
        let value: serde_json::Value = serde_json::from_str(text)?;
        // Old releases wrote the full default font profile to disk. Only
        // migrate that exact combination from files with retired settings.
        let legacy = value.get("animations").is_some();
        let mut settings: Self = serde_json::from_value(value)?;
        if legacy
            && settings.ui_font.as_deref() == Some("OpenMono")
            && settings.ui_size == Some(13)
            && settings.code_font.as_deref() == Some(CODE_FONT)
            && settings.code_size == Some(12)
        {
            settings.ui_font = None;
            settings.ui_size = Some(DEFAULT_UI_SIZE);
            settings.code_size = Some(CODE_SIZE);
        }
        Ok(settings)
    }

    /// Read `path`; a missing or broken file gives the defaults (a broken
    /// one is reported on stderr, never fatal).
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_json(&text).unwrap_or_else(|e| {
                eprintln!("pinchline: ignoring {}: {e}", path.display());
                Self::defaults()
            }),
            Err(_) => Self::defaults(),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, json + "\n")
    }
}

/// The settings file's path (`$PINCHLINE_HOME` is honoured via
/// `app_support_dir`).
pub fn path() -> Option<PathBuf> {
    crate::session::app_support_dir().map(|d| d.join("settings.json"))
}

fn store() -> &'static RwLock<Settings> {
    static SETTINGS: OnceLock<RwLock<Settings>> = OnceLock::new();
    SETTINGS.get_or_init(|| {
        // Tests never read or write the user's real file.
        if cfg!(test) {
            return RwLock::new(Settings::default());
        }
        let Some(p) = path() else {
            return RwLock::new(Settings::defaults());
        };
        if !p.exists() {
            let _ = Settings::defaults().save(&p);
        }
        RwLock::new(Settings::load(&p))
    })
}

/// The current settings (read from the file once, then kept in memory).
/// Creates the file with the defaults if missing.
pub fn get() -> Settings {
    store().read().map(|s| s.clone()).unwrap_or_default()
}

/// Replace the settings and write the file (T-090: the settings panel
/// applies each change at once).
pub fn set(new: Settings) -> std::io::Result<()> {
    if let Ok(mut s) = store().write() {
        *s = new.clone();
    }
    match path() {
        Some(p) if !cfg!(test) => new.save(&p),
        _ => Ok(()),
    }
}

/// Environment first, then the file, then the default.
fn resolve<T>(env: Option<T>, file: Option<T>, default: T) -> T {
    env.or(file).unwrap_or(default)
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.trim().is_empty())
}

pub fn agent_model() -> Option<String> {
    if env("PINCHLINE_AGENT_CMD").is_some() {
        None
    } else {
        get().agent_model
    }
}

pub fn agent_label(cmd: &str) -> String {
    let base = with_model(cmd, "");
    AGENTS
        .iter()
        .find(|(_, c)| *c == base)
        .map(|(name, _)| name.to_string())
        .unwrap_or_else(|| {
            let first = cmd.split_whitespace().next().unwrap_or("agent");
            let stem = std::path::Path::new(first)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("agent");
            if stem.eq_ignore_ascii_case("codex-acp") {
                "Codex".into()
            } else {
                stem.to_owned()
            }
        })
}

pub fn agent_cmd() -> String {
    resolve(
        env("PINCHLINE_AGENT_CMD"),
        get().agent_cmd,
        agent::acp::DEFAULT_AGENT_CMD.to_string(),
    )
}

pub fn glass_tint() -> u8 {
    let from_env = env("PINCHLINE_GLASS_TINT")
        .and_then(|v| u8::from_str_radix(v.trim_start_matches("0x"), 16).ok());
    resolve(from_env, get().glass_tint, crate::chrome::GLASS_TINT)
}

/// The user's own keys as `(action name, binding)` pairs.
pub fn keys() -> Vec<(String, String)> {
    get().keys.unwrap_or_default().into_iter().collect()
}

/// Save the user's own keys (empty = all defaults).
pub fn set_keys(saved: &[(String, String)]) -> std::io::Result<()> {
    let mut s = get();
    s.keys = (!saved.is_empty()).then(|| saved.iter().cloned().collect());
    set(s)
}

/// The id of the chosen palette (`PINCHLINE_PALETTE` wins over the file).
pub fn palette_id() -> String {
    let id = resolve(env("PINCHLINE_PALETTE"), get().palette, String::new());
    shell::theme::resolve_id(&id).to_string()
}

/// The palette id in `s` (the default when unset or unknown).
pub fn palette_id_of(s: &Settings) -> String {
    shell::theme::resolve_id(s.palette.as_deref().unwrap_or("")).to_string()
}

/// The theme of the chosen palette.
pub fn theme() -> shell::Theme {
    theme_of(&palette_id())
}

/// The theme of palette `id`, as [`theme`] makes it (the command palette
/// shows one before it is picked).
pub fn theme_of(id: &str) -> shell::Theme {
    let id = shell::theme::resolve_id(id);
    let t = shell::Theme::palette(id);
    // A ported theme already has opaque layers. Use the requested
    // backdrop here so a preview does not inherit the previous palette.
    if backdrop_name() == "solid" && shell::ported::find(id).is_none() {
        t.solid()
    } else {
        t
    }
}

pub fn show_shortcuts() -> bool {
    store()
        .read()
        .ok()
        .and_then(|s| s.show_shortcuts)
        .unwrap_or(true)
}

fn backdrop_name() -> String {
    // Read under the lock without cloning every setting: this runs per frame
    // (corner radii ask for it many times).
    let file = store().read().ok().and_then(|s| s.backdrop.clone());
    resolve(env("PINCHLINE_BACKDROP"), file, "solid".into())
}

pub fn aurora() -> bool {
    backdrop_name() == "aurora" && !solid()
}

/// Opaque surfaces instead of liquid glass.
pub fn solid() -> bool {
    backdrop_name() == "solid" || shell::ported::find(&palette_id()).is_some()
}

/// Shared geometry for solid and translucent themes.
pub fn pill() -> f32 {
    8.
}
pub fn rr(v: f32) -> f32 {
    v.min(14.)
}

pub fn ui_font() -> Option<String> {
    // Inter is gone (T-145): a saved choice falls back to the system font.
    env("PINCHLINE_UI_FONT")
        .or(get().ui_font)
        .filter(|f| f != "Inter")
}

pub fn code_font() -> String {
    resolve(
        env("PINCHLINE_CODE_FONT"),
        get().code_font,
        CODE_FONT.into(),
    )
}

/// How much bigger or smaller than drawn the interface text is.
pub fn ui_scale() -> f32 {
    // Read under the lock, not through `get()` (a clone of every setting):
    // every text size in a frame asks.
    let size = store().read().ok().and_then(|s| s.ui_size);
    f32::from(size.unwrap_or(UI_SIZE).clamp(11, 18)) / f32::from(UI_SIZE)
}

pub fn code_size() -> u8 {
    get().code_size.unwrap_or(CODE_SIZE).clamp(10, 16)
}

/// How the agent reviews, before a PR's importance raises it.
pub fn review_style() -> agent::style::ReviewStyle {
    let s = get();
    agent::style::ReviewStyle {
        strictness: s
            .strictness
            .as_deref()
            .and_then(agent::style::Strictness::parse)
            .unwrap_or_default(),
        detailed: s.answer_style.as_deref() == Some("detailed"),
        instructions: s.instructions.unwrap_or_default(),
        explain: s
            .explain
            .as_deref()
            .and_then(agent::style::Explain::parse)
            .unwrap_or_default(),
    }
}

/// The `--model` an agent command passes, if any.
pub fn model_of(cmd: &str) -> Option<String> {
    let words: Vec<&str> = cmd.split_whitespace().collect();
    words.iter().enumerate().find_map(|(i, w)| {
        w.strip_prefix("--model=")
            .map(str::to_string)
            .or_else(|| (*w == "--model").then(|| words.get(i + 1).map(|m| m.to_string()))?)
    })
}

/// `cmd` with its `--model` set to `model` (removed when empty).
pub fn with_model(cmd: &str, model: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut skip = false;
    for w in cmd.split_whitespace() {
        if skip {
            skip = false;
            continue;
        }
        if w == "--model" {
            skip = true;
            continue;
        }
        if w.starts_with("--model=") {
            continue;
        }
        words.push(w.to_string());
    }
    let model = model.trim();
    if !model.is_empty() {
        words.push("--model".into());
        words.push(model.into());
    }
    words.join(" ")
}

/// ACP agents the settings panel offers: (name, command).
pub const AGENTS: &[(&str, &str)] = &[
    ("omp", "omp --mode acp"),
    ("Claude Code", "claude-code-acp"),
    (
        "Claude Code (npx)",
        "npx -y @zed-industries/claude-code-acp",
    ),
    ("Gemini", "gemini --experimental-acp"),
    ("Codex", "codex-acp"),
    ("OpenCode", "opencode acp"),
];

/// The [`AGENTS`] whose program is installed (looked up on the login
/// shell's PATH). The npx entry needs both `npx` and `claude`.
pub fn installed_agents() -> Vec<(&'static str, &'static str)> {
    let path =
        agent::acp::login_path().unwrap_or_else(|| std::env::var("PATH").unwrap_or_default());
    let has = |prog: &str| shell::platform::find_program(prog, path.as_ref()).is_some();
    AGENTS
        .iter()
        .copied()
        .filter(|(name, cmd)| {
            let prog = cmd.split_whitespace().next().unwrap_or("");
            if *name == "Claude Code (npx)" {
                has("npx") && has("claude") && !has("claude-code-acp")
            } else {
                has(prog)
            }
        })
        .collect()
}

/// Long lines wrap instead of scrolling sideways (T-124).
pub fn wrap_lines() -> bool {
    get().diff_wrap == Some(true)
}

/// The agent's notes show in the diff (T-144).
/// Whether the queue prepares its top waiting PR by itself.
pub fn prepare_top() -> bool {
    env("PINCHLINE_PREPARE_TOP")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .or(get().prepare_top)
        .unwrap_or(true)
}

pub fn ai_notes() -> bool {
    get().ai_notes != Some(false)
}

/// Old and new side by side instead of one column.
pub fn split_view() -> bool {
    get().diff_view.as_deref() == Some("split")
}

pub fn workspace() -> Option<PathBuf> {
    env("PINCHLINE_WORKSPACE")
        .map(PathBuf::from)
        .or_else(|| get().workspace)
        .or_else(|| crate::session::app_support_dir().map(|d| d.join("workspace")))
}

/// How drafted PR descriptions look, and the words for them: the general
/// instructions first, then the description's own (T-115).
pub fn desc_style() -> (agent::describe::DescStyle, String) {
    let s = get();
    let style = agent::describe::DescStyle::parse(s.desc_style.as_deref().unwrap_or(""));
    let rules = [s.instructions, s.desc_instructions]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n");
    (style, rules)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_migrate_the_previous_default_font_profile() {
        let old = r#"{"animations":null,"palette":"custom","ui_font":"OpenMono","ui_size":13,"code_font":"OpenMono Nerd","code_size":12}"#;
        let migrated = Settings::from_json(old).unwrap();
        assert_eq!(migrated.ui_font, None);
        assert_eq!(migrated.ui_size, Some(DEFAULT_UI_SIZE));
        assert_eq!(migrated.code_size, Some(CODE_SIZE));
        assert_eq!(migrated.palette.as_deref(), Some("custom"));
        for other in [old.replace("13", "15"), old.replace("animations", "other")] {
            assert_eq!(
                Settings::from_json(&other).unwrap().ui_font.as_deref(),
                Some("OpenMono")
            );
        }
    }

    #[test]
    fn retired_animation_options_are_ignored() {
        let saved:Settings=serde_json::from_str(r#"{"animations":true,"title_motion":true,"tab_motion":true,"key_motion":true,"reduced_motion":false,"palette":"cursor-dark"}"#).unwrap();
        assert_eq!(saved.palette.as_deref(), Some("cursor-dark"));
        let keys = serde_json::to_value(saved).unwrap();
        assert!(
            !keys
                .as_object()
                .unwrap()
                .keys()
                .any(|k| k.contains("motion") || k == "animations")
        );
    }

    #[test]
    fn partial_files_keep_the_other_defaults_and_unknown_keys_are_ignored() {
        let s: Settings =
            serde_json::from_str(r#"{"agent_cmd":"opencode acp","colour":"red"}"#).unwrap();
        assert_eq!(s.agent_cmd.as_deref(), Some("opencode acp"));
        assert_eq!(s.glass_tint, None);
    }

    #[test]
    fn model_flags_are_read_and_replaced() {
        let cmd = "omp --mode acp --model opencode-go/muse";
        assert_eq!(model_of(cmd).as_deref(), Some("opencode-go/muse"));
        assert_eq!(
            model_of("omp --mode acp --model=opus").as_deref(),
            Some("opus")
        );
        assert_eq!(model_of("omp --mode acp"), None);
        assert_eq!(with_model(cmd, "opus"), "omp --mode acp --model opus");
        assert_eq!(with_model("omp --mode acp --model=x", ""), "omp --mode acp");
        assert_eq!(
            with_model("omp --mode acp", " kimi "),
            "omp --mode acp --model kimi"
        );
    }

    #[test]
    fn the_environment_beats_the_file_which_beats_the_default() {
        assert_eq!(resolve(Some(1), Some(2), 3), 1);
        assert_eq!(resolve(None, Some(2), 3), 2);
        assert_eq!(resolve(None::<u8>, None, 3), 3);
    }

    #[test]
    fn a_saved_file_loads_back_and_a_broken_one_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.json");
        let mut s = Settings::defaults();
        s.glass_tint = Some(0x40);
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
        std::fs::write(&p, "{ not json").unwrap();
        assert_eq!(Settings::load(&p), Settings::defaults());
        assert_eq!(
            Settings::load(&dir.path().join("missing.json")),
            Settings::defaults()
        );
    }
}
