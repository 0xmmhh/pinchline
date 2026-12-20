//! The settings panel (T-090): `⌘,` (or the gear in the queue) opens it
//! over any screen. `j`/`k` pick a row, `h`/`l` (or ←/→, or a click on the
//! arrows) change its value, which applies and is saved at once. `↵` on a
//! text row edits it. Agent and model open choice lists. The model here is
//! pure; `view/` owns the text field and the keys.

use crate::assets::Icon;
use crate::components;
use crate::settings::{self, Settings};
use agent::style::{Explain, Strictness};
use gpui::{FontWeight, div, prelude::*, px, rgb, rgba};
use shell::Theme;
use std::rc::Rc;

impl Item {
    /// Rows edited as text (↵).
    pub fn is_text(self) -> bool {
        matches!(self, Item::Instructions | Item::DescInstructions)
    }

    /// What the text field starts with when editing this row.
    pub fn text(self, s: &Settings) -> String {
        match self {
            Item::Instructions => s.instructions.clone().unwrap_or_default(),
            Item::DescInstructions => s.desc_instructions.clone().unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Store `text` typed into this row.
    pub fn set_text(self, s: &mut Settings, text: &str) {
        let text = text.trim();
        match self {
            Item::Instructions => s.instructions = (!text.is_empty()).then(|| text.to_string()),
            Item::DescInstructions => {
                s.desc_instructions = (!text.is_empty()).then(|| text.to_string())
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Agent,
    Model,
    Strictness,
    Explain,
    Answers,
    Instructions,
    DescStyle,
    DescInstructions,
    DiffView,
    DiffWrap,
    AiNotes,
    PrepareTop,
    Palette,
    UiFont,
    CodeFont,
    PaneStyle,
    UiSize,
    CodeSize,
    Glass,
    Backdrop,
    Updates,
    WebAccess,
}

pub const ITEMS: [Item; 22] = [
    Item::Agent,
    Item::Model,
    Item::WebAccess,
    Item::Strictness,
    Item::Explain,
    Item::Answers,
    Item::Instructions,
    Item::DescStyle,
    Item::DescInstructions,
    Item::DiffView,
    Item::DiffWrap,
    Item::AiNotes,
    Item::PrepareTop,
    Item::Palette,
    Item::UiFont,
    Item::CodeFont,
    Item::PaneStyle,
    Item::UiSize,
    Item::CodeSize,
    Item::Glass,
    Item::Backdrop,
    Item::Updates,
];

/// Interface fonts offered when installed (`None` = the system font).
const UI_FONTS: &[&str] = &[
    "OpenMono",
    "JetBrainsMono Nerd Font",
    "GeistMono Nerd Font",
    "MonaspiceNe Nerd Font",
    "CommitMono Nerd Font",
    "0xProto Nerd Font",
    "VictorMono Nerd Font",
    "Geist",
    "SF Pro Text",
    "Helvetica Neue",
    "Avenir Next",
    "IBM Plex Sans",
    "Source Sans 3",
    "Lato",
    "Avenir",
    "Seravek",
    "Verdana",
    "Trebuchet MS",
    "Noto Sans",
    "DM Sans",
    "Manrope",
    "Public Sans",
    "Plus Jakarta Sans",
    "Space Grotesk",
    "Ioskeley Mono",
];

/// Monospace fonts offered when installed.
const CODE_FONTS: &[&str] = &[
    "OpenMono Nerd",
    "JetBrainsMono Nerd Font",
    "GeistMono Nerd Font",
    "MonaspiceNe Nerd Font",
    "CommitMono Nerd Font",
    "0xProto Nerd Font",
    "VictorMono Nerd Font",
    "Menlo",
    "SF Mono",
    "Monaco",
    "JetBrains Mono",
    "Fira Code",
    "Geist Mono",
    "IBM Plex Mono",
    "Berkeley Mono",
    "Cascadia Code",
    "Source Code Pro",
    "Iosevka",
    "Andale Mono",
    "Courier New",
    "Hack",
    "Commit Mono",
    "Monaspace Neon",
    "Maple Mono",
    "Victor Mono",
    "Input Mono",
    "IoskeleyMonoTerm Nerd Font",
];

/// Glass tint changes in steps of 1/16.
const TINT_STEP: i32 = 16;

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Item::Agent => "Review agent",
            Item::Model => "Model",
            Item::Strictness => "Review strictness",
            Item::Explain => "Explain for",
            Item::Answers => "Answer length",
            Item::Instructions => "Extra instructions",
            Item::DescStyle => "Drafted descriptions",
            Item::DescInstructions => "Extra instructions for descriptions",
            Item::DiffView => "Diff view",
            Item::DiffWrap => "Long lines",
            Item::AiNotes => "Agent notes",
            Item::PrepareTop => "Summarize the next PR",
            Item::Palette => "Theme",
            Item::UiFont => "Interface font",
            Item::CodeFont => "Code font",
            Item::PaneStyle => "Pane separation",
            Item::UiSize => "Interface size",
            Item::CodeSize => "Code size",
            Item::Glass => "Glass tint",
            Item::Backdrop => "Window style",
            Item::Updates => "Update automatically",
            Item::WebAccess => "Agent web access",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Item::Agent => {
                "Creates review steps, answers your questions and suggests code changes."
            }
            Item::Model => "Choose a model offered by the review agent or use its default.",
            Item::Strictness => "A PR marked Important or Critical (I) is reviewed harder",
            Item::Explain => {
                "How the AI summary and steps are written: Plain, Junior or Expert. Same content"
            }
            Item::Answers => "How long the agent's answers in Ask are",
            Item::Instructions => "Told to the agent every time, e.g. \"Write in Polish\"",
            Item::DescStyle => "What gd drafts for your own PR: Short, Standard or Detailed",
            Item::DescInstructions => {
                "Only for descriptions, e.g. \"Use our template: Why / What / Risk\""
            }
            Item::DiffView => "Unified (one column) or split (old and new side by side), S",
            Item::DiffWrap => "Scroll sideways (zh zl, trackpad), or wrap (zw)",
            Item::AiNotes => "Show the agent's notes in the diff and the step list",
            Item::PrepareTop => {
                "While the queue is open, the agent writes the AI summary of the top PR waiting for you"
            }
            Item::Palette => "Colours, typefaces and syntax together; applies at once",
            Item::UiFont => "Everything except code. More: install any font, it shows up here",
            Item::CodeFont => "Diff and code. More: install a Nerd Font from nerdfonts.com",
            Item::PaneStyle => "Space between the sidebar and the review workspace",
            Item::UiSize => "Text size of everything except code",
            Item::CodeSize => "Text size in the diff; rows stay 20 px tall",
            Item::Glass => "How dark the blurred window is",
            Item::Backdrop => "Liquid glass, solid VS Code colours, or a painted gradient",
            Item::Updates => {
                "Once a day, download a newer Pinchline in the background; it is installed when you restart"
            }
            Item::WebAccess => {
                "Pages the agent may open. Allowed sites (docs.rs, MDN, …) are in settings.json"
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ListState {
    Loading,
    Ready,
    Failed,
}

pub struct Choices {
    pub item: Item,
    /// Provider index of the persisted value, independent of the filtered cursor.
    pub saved: Option<usize>,
    pub active: usize,
    pub models: Vec<agent::acp::Model>,
    pub query: String,
    pub state: ListState,
    pub request: std::sync::Arc<()>,
}

impl Choices {
    fn len(&self, panel: &Panel) -> usize {
        match (self.state, self.item) {
            (ListState::Ready, Item::Agent) => panel.agents.len(),
            (ListState::Ready, _) => self.models.len() + 1,
            _ => 0,
        }
    }

    pub fn searchable(&self, panel: &Panel) -> bool {
        self.len(panel) > 8
    }

    fn label<'a>(&'a self, panel: &'a Panel, index: usize) -> &'a str {
        if self.item == Item::Agent {
            panel.agents[index].0
        } else if index == 0 {
            "Agent default"
        } else {
            &self.models[index - 1].name
        }
    }

    pub fn matches(&self, panel: &Panel) -> Vec<usize> {
        self.matching_indices(panel, &self.query)
    }

    fn matching_indices(&self, panel: &Panel, query: &str) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        (0..self.len(panel))
            .filter(|&i| q.is_empty() || self.label(panel, i).to_lowercase().contains(&q))
            .collect()
    }
}

type Anchor = Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>;

pub struct Panel {
    anchors: [Anchor; 2],
    pub choice_scroll: gpui::ScrollHandle,
    pub choices: Option<Choices>,
    pub model_name: Option<String>,
    pub sel: usize,
    /// Interface fonts to cycle through; `None` = the system font.
    pub ui_fonts: Vec<Option<String>>,
    pub code_fonts: Vec<String>,
    /// Installed agents to cycle through: (name, command).
    pub agents: Vec<(&'static str, &'static str)>,
    /// The text row being edited (its field replaces the value).
    pub editing: Option<Item>,
    /// The last save failed: why.
    pub error: Option<String>,
    /// What the search box holds, and whether it is taking keys (T-139).
    pub query: String,
    pub searching: bool,
}

impl Panel {
    /// The panel with the fonts of `installed` and the `agents` it offers.
    pub fn new(installed: &[String], agents: Vec<(&'static str, &'static str)>) -> Self {
        let has = |f: &&&str| installed.iter().any(|i| i == **f);
        let mut code_fonts: Vec<String> = CODE_FONTS
            .iter()
            .filter(has)
            .map(|f| f.to_string())
            .collect();
        if code_fonts.is_empty() {
            code_fonts.push(settings::CODE_FONT.into());
        }
        Self {
            sel: 0,
            ui_fonts: std::iter::once(None)
                .chain(UI_FONTS.iter().filter(has).map(|f| Some(f.to_string())))
                .collect(),
            code_fonts,
            agents,
            choices: None,
            choice_scroll: gpui::ScrollHandle::new(),
            anchors: Default::default(),
            model_name: None,
            editing: None,
            error: None,
            query: String::new(),
            searching: false,
        }
    }

    /// Whether `item` answers the search: every word of the query is in its
    /// name, its hint or its value (any case).
    pub fn matches(&self, s: &Settings, item: Item) -> bool {
        let hay = format!("{} {} {}", item.label(), item.hint(), value(s, item)).to_lowercase();
        self.query
            .to_lowercase()
            .split_whitespace()
            .all(|w| hay.contains(w))
    }

    /// The rows the search leaves, as indices into `ITEMS`.
    pub fn visible(&self, s: &Settings) -> Vec<usize> {
        (0..ITEMS.len())
            .filter(|&i| self.matches(s, ITEMS[i]))
            .collect()
    }

    /// The row `d` steps from `sel` among the visible ones (stays put at the ends).
    pub fn step(&self, s: &Settings, d: i32) -> usize {
        let vis = self.visible(s);
        match vis.iter().position(|&i| i == self.sel) {
            Some(p) => vis[(p as i32 + d).clamp(0, vis.len() as i32 - 1) as usize],
            None => vis.first().copied().unwrap_or(self.sel),
        }
    }

    /// After the query changed: keep `sel` on a row that is still shown.
    pub fn keep_selection(&mut self, s: &Settings) {
        let vis = self.visible(s);
        if !vis.contains(&self.sel)
            && let Some(&first) = vis.first()
        {
            self.sel = first;
        }
    }

    pub fn item(&self) -> Item {
        ITEMS[self.sel]
    }

    /// Step `item`'s value by `d` (±1) in `s`. `false` when it cannot
    /// change that way (text rows are edited).
    pub fn change(&self, s: &mut Settings, item: Item, d: i32) -> bool {
        match item {
            Item::Agent => {
                let cmds: Vec<&str> = self.agents.iter().map(|(_, c)| *c).collect();
                if cmds.is_empty() {
                    return false;
                }
                // Compare without the model: switching agents drops it.
                let cur = settings::with_model(&value(s, Item::Agent), "");
                s.agent_model = None;
                s.agent_cmd = Some(cycle(&cmds, &cur.as_str(), d).to_string());
                true
            }
            Item::Model | Item::Instructions | Item::DescInstructions => false,
            Item::DescStyle => {
                use agent::describe::DescStyle;
                let cur = DescStyle::parse(s.desc_style.as_deref().unwrap_or(""));
                s.desc_style = Some(cycle(&DescStyle::ALL, &cur, d).label().to_ascii_lowercase());
                true
            }
            Item::Explain => {
                let cur = s
                    .explain
                    .as_deref()
                    .and_then(Explain::parse)
                    .unwrap_or_default();
                s.explain = Some(cycle(&Explain::ALL, &cur, d).label().to_ascii_lowercase());
                true
            }
            Item::Strictness => {
                let cur = s
                    .strictness
                    .as_deref()
                    .and_then(Strictness::parse)
                    .unwrap_or_default();
                s.strictness = Some(
                    cycle(&Strictness::ALL, &cur, d)
                        .label()
                        .to_ascii_lowercase(),
                );
                true
            }
            Item::Answers => {
                let detailed = s.answer_style.as_deref() == Some("detailed");
                s.answer_style = Some(if detailed { "concise" } else { "detailed" }.into());
                true
            }
            Item::DiffView => {
                s.diff_view = Some(toggle_view(s.diff_view.as_deref()).into());
                true
            }
            Item::DiffWrap => {
                s.diff_wrap = Some(s.diff_wrap != Some(true));
                true
            }
            Item::AiNotes => {
                s.ai_notes = Some(s.ai_notes == Some(false));
                true
            }
            Item::PrepareTop => {
                s.prepare_top = Some(s.prepare_top == Some(false));
                true
            }
            Item::UiFont => {
                s.ui_font = cycle(&self.ui_fonts, &s.ui_font, d);
                true
            }
            Item::CodeFont => {
                let cur = s.code_font.clone().unwrap_or(settings::CODE_FONT.into());
                s.code_font = Some(cycle(&self.code_fonts, &cur, d));
                true
            }
            Item::PaneStyle => {
                s.pane_style = Some(
                    cycle(
                        &["split", "inset", "divider"],
                        &s.pane_style.as_deref().unwrap_or("inset"),
                        d,
                    )
                    .into(),
                );
                true
            }
            Item::UiSize => {
                let cur = s.ui_size.unwrap_or(settings::UI_SIZE);
                s.ui_size = Some(cycle(&settings::UI_SIZES, &cur, d));
                true
            }
            Item::CodeSize => {
                let cur = s.code_size.unwrap_or(settings::CODE_SIZE);
                s.code_size = Some(cycle(&settings::CODE_SIZES, &cur, d));
                true
            }
            Item::Palette => {
                let all = shell::theme::catalog();
                let cur = all
                    .iter()
                    .position(|p| p.id == settings::palette_id_of(s))
                    .unwrap_or(0);
                let next = (cur as isize + d as isize).rem_euclid(all.len() as isize) as usize;
                let id = all[next].id;
                s.palette = Some(id.to_string());
                // A theme brings its fonts when they are installed here (only
                // OpenMono ships with the app, T-214); otherwise the current
                // fonts stay. Pick others afterwards.
                let (code, ui) = shell::theme::fonts_of(id);
                let code = code.unwrap_or(settings::CODE_FONT);
                if self.code_fonts.iter().any(|f| f == code) {
                    s.code_font = Some(code.to_string());
                }
                match ui {
                    Some(f) if self.ui_fonts.iter().any(|u| u.as_deref() == Some(f)) => {
                        s.ui_font = Some(f.to_string());
                    }
                    Some(_) => {}
                    None => s.ui_font = None,
                }
                true
            }
            Item::Glass => {
                let cur = i32::from(s.glass_tint.unwrap_or(crate::chrome::GLASS_TINT));
                s.glass_tint = Some((cur + d * TINT_STEP).clamp(0, 255) as u8);
                true
            }
            Item::Backdrop => {
                let order = ["solid", "glass", "aurora"];
                let cur = order
                    .iter()
                    .position(|n| Some(*n) == s.backdrop.as_deref())
                    .unwrap_or(0) as i32;
                let next = (cur + d.signum()).rem_euclid(order.len() as i32) as usize;
                s.backdrop = Some(order[next].into());
                true
            }
            Item::Updates => {
                s.check_updates = Some(s.check_updates == Some(false));
                true
            }
            Item::WebAccess => {
                use agent::permissions::Fetch;
                let order = [Fetch::Ask, Fetch::Sites, Fetch::Never];
                let now = Fetch::parse(s.agent_fetch.as_deref().unwrap_or("ask"));
                s.agent_fetch = Some(cycle(&order, &now, d).id().into());
                true
            }
        }
    }
}

/// The other diff view.
pub fn toggle_view(cur: Option<&str>) -> &'static str {
    if cur == Some("split") {
        "unified"
    } else {
        "split"
    }
}

/// The value after `cur` in `list` (wrapping), `d` steps on; the first
/// value when `cur` is not in the list.
fn cycle<T: Clone + PartialEq>(list: &[T], cur: &T, d: i32) -> T {
    let n = list.len() as i32;
    // Not in the list: forward lands on the first, back on the last.
    let i = list
        .iter()
        .position(|x| x == cur)
        .map_or(if d > 0 { -1 } else { 0 }, |i| i as i32);
    list[((i + d) % n + n) as usize % list.len()].clone()
}

/// The value as shown in the row.
pub fn value(s: &Settings, item: Item) -> String {
    match item {
        Item::Agent => s
            .agent_cmd
            .clone()
            .unwrap_or_else(|| agent::acp::DEFAULT_AGENT_CMD.into()),
        Item::Model => s
            .agent_model
            .clone()
            .or_else(|| settings::model_of(&value(s, Item::Agent)))
            .unwrap_or_else(|| "Agent default".into()),
        Item::Explain => s
            .explain
            .as_deref()
            .and_then(Explain::parse)
            .unwrap_or_default()
            .label()
            .into(),
        Item::Strictness => s
            .strictness
            .as_deref()
            .and_then(Strictness::parse)
            .unwrap_or_default()
            .label()
            .into(),
        Item::Answers => match s.answer_style.as_deref() {
            Some("detailed") => "Detailed".into(),
            _ => "Concise".into(),
        },
        Item::Instructions => s
            .instructions
            .clone()
            .filter(|i| !i.trim().is_empty())
            .unwrap_or_else(|| "None".into()),
        Item::DescStyle => agent::describe::DescStyle::parse(s.desc_style.as_deref().unwrap_or(""))
            .label()
            .into(),
        Item::DescInstructions => s
            .desc_instructions
            .clone()
            .filter(|i| !i.trim().is_empty())
            .unwrap_or_else(|| "None".into()),
        Item::DiffView => match s.diff_view.as_deref() {
            Some("split") => "Split".into(),
            _ => "Unified".into(),
        },
        Item::DiffWrap => if s.diff_wrap == Some(true) {
            "Wrap"
        } else {
            "Scroll"
        }
        .into(),
        Item::AiNotes => if s.ai_notes == Some(false) {
            "Off"
        } else {
            "On"
        }
        .into(),
        Item::UiFont => s.ui_font.clone().unwrap_or_else(|| "System".into()),
        Item::CodeFont => s.code_font.clone().unwrap_or(settings::CODE_FONT.into()),
        Item::PaneStyle => match s.pane_style.as_deref() {
            Some("split") => "Split",
            Some("divider") => "Divider",
            _ => "Inset",
        }
        .into(),
        Item::UiSize => format!("{} px", s.ui_size.unwrap_or(settings::UI_SIZE)),
        Item::CodeSize => format!("{} px", s.code_size.unwrap_or(settings::CODE_SIZE)),
        Item::Palette => {
            let id = settings::palette_id_of(s);
            shell::theme::catalog()
                .into_iter()
                .find(|c| c.id == id)
                .map_or(id, |c| c.name.to_string())
        }
        Item::Glass => format!(
            "{}%",
            (f32::from(s.glass_tint.unwrap_or(crate::chrome::GLASS_TINT)) / 2.55).round()
        ),
        Item::Backdrop => match s.backdrop.as_deref() {
            Some("aurora") => "Aurora gradient".into(),
            Some("glass") => "Glass".into(),
            _ => "Solid (VS Code)".into(),
        },
        Item::Updates => on_off(Some(s.check_updates != Some(false))),
        Item::PrepareTop => on_off(Some(s.prepare_top != Some(false))),
        Item::WebAccess => {
            match agent::permissions::Fetch::parse(s.agent_fetch.as_deref().unwrap_or("ask")) {
                agent::permissions::Fetch::Ask => "Ask me".into(),
                agent::permissions::Fetch::Sites => "Allowed sites only".into(),
                agent::permissions::Fetch::Never => "Never".into(),
            }
        }
    }
}

/// What a click in the panel asks the view to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Select(usize),
    Choose(Item),
    Pick(usize),
    Highlight(usize),
    Back,
    Change(usize, i32),
    /// Edit the text row at this index.
    Edit(usize),
    OpenFile,
    /// The first-run checklist (T-111).
    Setup,
    /// Start typing in the search box (`/`).
    Search,
    Close,
}

pub type Handler = Rc<dyn Fn(Event, &mut gpui::App)>;

fn arrow(
    t: &Theme,
    id: (&'static str, usize),
    glyph: &'static str,
    ev: Event,
    on: &Handler,
) -> gpui::Stateful<gpui::Div> {
    let on = on.clone();
    div()
        .id(id)
        .px(px(8.))
        .rounded(px(crate::settings::rr(6.)))
        .cursor_pointer()
        .text_color(rgb(t.colors.faint))
        .hover(|d| {
            d.bg(rgba(t.colors.glass_hover))
                .text_color(rgb(t.colors.ink))
        })
        .on_click(move |_, _, cx| on(ev, cx))
        .child(glyph)
}

/// The panel: a card of rows over a dimmed screen. `field` is the text
/// field of the row being edited (`panel.editing`).
/// A footer key hint that is also a button.
fn footer_btn(
    id: &'static str,
    t: &Theme,
    cap: &str,
    label: &str,
    on: &Handler,
    ev: Event,
) -> gpui::Stateful<gpui::Div> {
    let on = on.clone();
    div()
        .id(id)
        .cursor_pointer()
        .rounded(px(crate::settings::rr(6.)))
        .hover(|d| d.bg(rgba(t.colors.glass_hover)))
        .on_click(move |_, _, cx| on(ev, cx))
        .child(components::hint(t, cap, label))
}

impl Panel {
    pub fn filter_choices(&mut self, query: String) {
        let Some(c) = &self.choices else {
            return;
        };
        let cursor = c
            .matching_indices(self, &query)
            .iter()
            .position(|&i| Some(i) == c.saved)
            .unwrap_or(0);
        if let Some(c) = &mut self.choices {
            c.query = query;
            c.active = cursor;
            self.choice_scroll.scroll_to_item(cursor);
        }
    }

    pub fn apply_choice(&mut self, s: &mut Settings, index: usize) -> bool {
        let Some(c) = self.choices.as_ref() else {
            return false;
        };
        if c.state != ListState::Ready {
            return false;
        }
        if c.item == Item::Agent {
            let Some((_, cmd)) = self.agents.get(index) else {
                return false;
            };
            if settings::with_model(&value(s, Item::Agent), "") == *cmd {
                return false;
            }
            s.agent_cmd = Some(cmd.to_string());
            s.agent_model = None;
            self.model_name = None;
        } else {
            if index > c.models.len() {
                return false;
            }
            let choice = index.checked_sub(1).map(|i| &c.models[i]);
            if let Some(cmd) = &s.agent_cmd
                && settings::model_of(cmd).is_some()
            {
                s.agent_cmd = Some(settings::with_model(cmd, ""));
            }
            s.agent_model = choice.map(|m| m.id.clone());
            self.model_name = choice.map(|m| m.name.clone());
        }
        true
    }
}

/// Keep the list attached to the control, even when the settings rows scroll.
fn menu_space(above: f32, below: f32, desired: f32) -> (bool, f32) {
    let up = below < desired && above > below;
    (up, desired.min(if up { above } else { below }).max(0.))
}

fn choice_list(
    t: &Theme,
    panel: &Panel,
    c: &Choices,
    height: f32,
    on: &Handler,
) -> impl IntoElement {
    let field = panel.anchors[usize::from(c.item == Item::Model)].get();
    let matches = c.matches(panel);
    let search = c.searchable(panel);
    let message = match c.state {
        ListState::Loading => Some("Loading models…"),
        ListState::Failed => Some("Models unavailable."),
        _ if search && matches.is_empty() => Some("No matching options"),
        _ if c.item == Item::Model && c.models.is_empty() => Some("No models reported."),
        _ if matches.is_empty() => Some("No agents found. Open Setup."),
        _ => None,
    };
    let row = f32::from(components::fs(14.)) + 16.;
    let fixed =
        10. + if search { row + 6. } else { 0. } + if message.is_some() { row + 4. } else { 0. };
    let (up, room) = menu_space(
        f32::from(field.top()) - 10.,
        height - f32::from(field.bottom()) - 10.,
        fixed + row * matches.len().min(7) as f32,
    );
    let dismiss = on.clone();
    let retry = on.clone();
    let menu = div()
        .absolute()
        .left(field.left())
        .w(field.size.width)
        .when(up, |d| d.bottom(px(height) - field.top() + px(2.)))
        .when(!up, |d| d.top(field.bottom() + px(2.)))
        .id("setting-menu")
        .occlude()
        .on_click(|_, _, cx| cx.stop_propagation())
        .p(px(4.))
        .rounded(px(10.))
        .border_1()
        .border_color(rgba(t.colors.hairline_strong))
        .bg(rgb(t.colors.sunken2))
        .shadow_lg()
        .text_size(components::fs(14.))
        .text_color(rgb(t.colors.ink))
        .when(search, |d| {
            d.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .h(px(row + 4.))
                    .mb(px(2.))
                    .px(px(8.))
                    .border_b_1()
                    .border_color(rgba(t.colors.hairline))
                    .text_color(rgb(t.colors.muted))
                    .child(components::icon(Icon::Search, 15., t.colors.muted))
                    .child(div().min_w_0().truncate().child(if c.query.is_empty() {
                        if c.item == Item::Model {
                            "Filter models…"
                        } else {
                            "Filter agents…"
                        }
                        .to_string()
                    } else {
                        format!("{}▏", c.query)
                    })),
            )
        })
        .child(
            div()
                .id("agent-choices")
                .track_scroll(&panel.choice_scroll)
                .max_h(px((room - fixed).max(0.)))
                .overflow_y_scroll()
                .children(matches.into_iter().enumerate().map(|(pos, i)| {
                    let pick = on.clone();
                    let hover = on.clone();
                    div()
                        .id(("agent-option", i))
                        .cursor_pointer()
                        .flex()
                        .gap(px(6.))
                        .items_center()
                        .px(px(9.))
                        .h(px(row))
                        .rounded(px(6.))
                        .when(pos == c.active, |d| d.bg(rgba(components::control_fill(t))))
                        .when(pos != c.active, |d| {
                            d.on_mouse_move(move |_, _, cx| hover(Event::Highlight(pos), cx))
                        })
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            pick(Event::Pick(i), cx)
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(c.label(panel, i).to_string()),
                        )
                        .when(c.saved == Some(i), |d| {
                            d.child(components::icon(Icon::Check, 14., t.colors.ink))
                        })
                })),
        )
        .when_some(message, |d, m| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .min_h(px(row + 4.))
                    .text_size(components::fs(13.))
                    .text_color(rgb(t.colors.muted))
                    .child(div().flex_1().min_w_0().child(m))
                    .when(c.state == ListState::Failed, |d| {
                        d.child(
                            div()
                                .id("retry-models")
                                .cursor_pointer()
                                .text_color(rgb(t.colors.ink))
                                .rounded(px(6.))
                                .px(px(8.))
                                .py(px(4.))
                                .hover(|d| d.bg(rgba(components::control_fill(t))))
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    retry(Event::Choose(Item::Model), cx)
                                })
                                .child("Try again"),
                        )
                    }),
            )
        });
    div()
        .absolute()
        .inset_0()
        .id("dismiss-choices")
        .occlude()
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            dismiss(Event::Back, cx)
        })
        .child(menu)
}

pub fn render(
    t: &Theme,
    panel: &Panel,
    s: &Settings,
    field: Option<gpui::AnyElement>,
    scroll: &gpui::ScrollHandle,
    height: f32,
    on: &Handler,
) -> gpui::Div {
    let mut field = field;
    let shown_rows = panel.visible(s);
    let rows = ITEMS
        .iter()
        .enumerate()
        .filter(|(i, _)| shown_rows.contains(i))
        .map(|(i, &item)| {
            let sel = i == panel.sel;
            let menu = matches!(item, Item::Agent | Item::Model);
            let expanded = panel.choices.as_ref().is_some_and(|c| c.item == item);
            let select = on.clone();
            let choose = on.clone();
            let editing = panel.editing == Some(item) && field.is_some();
            let value: gpui::AnyElement = if editing {
                div()
                    .flex_1()
                    .min_w_0()
                    .children(field.take())
                    .into_any_element()
            } else if matches!(item, Item::Agent | Item::Model) {
                let shown = if item == Item::Agent {
                    settings::agent_label(&value(s, item))
                } else {
                    panel.model_name.clone().unwrap_or_else(|| value(s, item))
                };
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(div().min_w_0().truncate().child(shown))
                    .child(components::icon(Icon::ChevronsUpDown, 15., t.colors.muted))
                    .into_any_element()
            } else if item.is_text() {
                let mono = !matches!(item, Item::Instructions | Item::DescInstructions);
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_1()
                    .min_w_0()
                    .child({
                        let shown = value(s, item);
                        div()
                            .id(("set-value", i))
                            .flex_1()
                            .when(shown.chars().count() > 36, |d| {
                                d.tooltip(components::tooltip(t, &shown, None))
                            })
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .when(mono, |d| {
                                d.font_family(crate::diffview::mono())
                                    .text_size(crate::components::fs(13.))
                            })
                            .child(shown)
                    })
                    .child(arrow(t, ("set-edit", i), "Edit", Event::Edit(i), on))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .flex_1()
                    .min_w_0()
                    .child(arrow(t, ("set-prev", i), "‹", Event::Change(i, -1), on))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_center()
                            .when(item == Item::UiFont, |d| {
                                d.when_some(s.ui_font.clone(), |d, f| d.font_family(f))
                            })
                            .when(item == Item::CodeFont, |d| {
                                d.font_family(crate::diffview::mono())
                            })
                            .child(value(s, item)),
                    )
                    .child(arrow(t, ("set-next", i), "›", Event::Change(i, 1), on))
                    .into_any_element()
            };
            div()
                .id(("setting", i))
                .flex_none()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(16.))
                .px(px(14.))
                .py(px(6.))
                .rounded(px(crate::settings::rr(10.)))
                .border_1()
                .border_color(rgba(0))
                .on_click(move |_, _, cx| select(Event::Select(i), cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(240.))
                        .max_w(gpui::relative(0.48))
                        .min_h(px(36.))
                        .justify_center()
                        .text_size(components::fs(15.))
                        .child(item.label()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id(("setting-field", i))
                                .w_full()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .min_h(px(36.))
                                .border_1()
                                .border_color(rgba(0))
                                .when(sel, |d| {
                                    d.border_color(rgba(if expanded {
                                        components::with_alpha(t.colors.ink, 0x68)
                                    } else {
                                        t.colors.hairline_strong
                                    }))
                                })
                                .when(menu, |d| {
                                    d.cursor_pointer()
                                        .hover(|d| d.border_color(rgb(t.colors.faint)))
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            choose(Event::Choose(item), cx)
                                        })
                                })
                                .rounded(px(8.))
                                .bg(rgb(t.colors.sunken))
                                .px(px(8.))
                                .py(px(4.))
                                .text_size(components::fs(14.))
                                .text_color(rgb(if sel { t.colors.ink } else { t.colors.muted }))
                                .child(value),
                        )
                        .when(menu, |d| {
                            let anchor = panel.anchors[usize::from(item == Item::Model)].clone();
                            d.on_children_prepainted(move |bounds, window, _| {
                                if let Some(b) = bounds.first()
                                    && anchor.replace(*b) != *b
                                    && expanded
                                {
                                    window.on_next_frame(|w, _| w.refresh());
                                }
                            })
                        }),
                )
        });
    let search = on.clone();
    let close = on.clone();
    let footer = on.clone();
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(components::with_alpha(t.colors.sunken, 0xb3)))
        // Clicks do not reach the screen behind the panel (T-132).
        .occlude()
        // Never wider than the window (a 720 pt window cut it on both sides).
        .p(px(16.))
        .child(
            div()
                .w(px(660.))
                .max_h_full()
                .max_w_full()
                .rounded(px(crate::settings::rr(14.)))
                .border_1()
                .border_color(rgba(t.colors.hairline_strong))
                // Solid, so what lies behind never shows through (T-132).
                .bg(rgb(t.colors.surface))
                .shadow_lg()
                .p(px(20.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(crate::components::fs(22.))
                                .font_weight(FontWeight::BOLD)
                                .child("Settings"),
                        )
                        .child(
                            div()
                                .id("settings-close")
                                .cursor_pointer()
                                .on_click(move |_, _, cx| close(Event::Close, cx))
                                .child(components::hint(t, "esc", "close")),
                        ),
                )
                .child(
                    div()
                        .id("settings-query")
                        .flex_none()
                        .cursor_text()
                        .on_click(move |_, _, cx| search(Event::Search, cx))
                        .bg(rgb(t.colors.sunken))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(14.))
                        .h(px(36.))
                        .rounded(px(crate::settings::rr(10.)))
                        .border_1()
                        .border_color(rgba(if panel.searching {
                            components::with_alpha(t.colors.brand, 0xb0)
                        } else {
                            t.colors.hairline_strong
                        }))
                        .text_size(crate::components::fs(15.))
                        .child(components::icon(Icon::Search, 15., t.colors.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(format!(
                                    "{}{}",
                                    if panel.query.is_empty() && !panel.searching {
                                        "Search settings…"
                                    } else {
                                        &panel.query
                                    },
                                    if panel.searching { "▏" } else { "" }
                                )),
                        ),
                )
                .when(shown_rows.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(14.))
                            .py(px(24.))
                            .text_color(rgb(t.colors.muted))
                            .child(format!("No setting matches “{}”", panel.query)),
                    )
                })
                .child(
                    div()
                        .id("settings-rows")
                        .track_scroll(scroll)
                        .min_h_0()
                        .flex_initial()
                        .max_h(px(560.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(rows),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .text_size(crate::components::fs(13.))
                        .text_color(rgb(t.colors.faint))
                        .child(match &panel.error {
                            Some(e) => div()
                                .text_color(rgb(t.colors.deletion))
                                .child(format!("Could not save: {e}")),
                            None => div(),
                        })
                        .child(if let Some(c) = &panel.choices {
                            div()
                                .flex()
                                .gap(px(14.))
                                .items_center()
                                .when(c.state == ListState::Ready, |d| {
                                    d.child(components::hint(t, "↑ ↓", "move"))
                                        .child(components::hint(t, "↵", "choose"))
                                })
                                .when(c.state == ListState::Failed, |d| {
                                    d.child(components::hint(t, "↵", "retry"))
                                })
                                .child(components::hint(t, "esc", "dismiss"))
                        } else {
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_end()
                                .gap(px(14.))
                                .child(footer_btn(
                                    "settings-search",
                                    t,
                                    "/",
                                    "search",
                                    &footer,
                                    Event::Search,
                                ))
                                .child(components::hint(t, "j k", "pick"))
                                .child(components::hint(t, "h l", "change"))
                                .child(footer_btn(
                                    "settings-file",
                                    t,
                                    "e",
                                    "edit the file",
                                    &footer,
                                    Event::OpenFile,
                                ))
                                .child(footer_btn(
                                    "settings-setup",
                                    t,
                                    "w",
                                    "setup",
                                    &footer,
                                    Event::Setup,
                                ))
                        }),
                ),
        )
        .when_some(panel.choices.as_ref(), |d, c| {
            d.child(choice_list(t, panel, c, height, on))
        })
}

/// "On" / "Off" for a switch that is off when unset.
fn on_off(v: Option<bool>) -> String {
    String::from(if v.unwrap_or(false) { "On" } else { "Off" })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings these tests were written against (system UI font,
    /// Menlo 14, the default palette), whatever a new file starts with.
    fn plain() -> Settings {
        Settings {
            palette: None,
            ui_font: None,
            code_font: Some("Menlo".into()),
            code_size: Some(14),
            ui_size: Some(14),
            ..Settings::defaults()
        }
    }

    #[test]
    fn pane_style_cycles_without_touching_the_diff_or_theme() {
        let panel = Panel::new(&[], Vec::new());
        let mut s = plain();
        s.pane_style = None;
        assert_eq!(value(&s, Item::PaneStyle), "Inset");
        let before = s.clone();
        for expected in ["Divider", "Split", "Inset"] {
            assert!(panel.change(&mut s, Item::PaneStyle, 1));
            assert_eq!(value(&s, Item::PaneStyle), expected);
        }
        let mut restored: Settings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored.pane_style.take().as_deref(), Some("inset"));
        assert_eq!(restored, before);
    }

    #[test]
    fn a_theme_font_that_is_not_installed_leaves_the_fonts_alone() {
        let p = Panel::new(&[], Vec::new());
        let mut s = Settings::defaults();
        for _ in 0..shell::theme::catalog().len() {
            p.change(&mut s, Item::Palette, 1);
            assert_eq!(s.code_font.as_deref(), Some(settings::CODE_FONT));
        }
    }

    #[test]
    fn defaults_keep_cursor_dark_and_use_the_system_interface_font() {
        let s = Settings::defaults();
        assert_eq!(value(&s, Item::Palette), "Cursor Dark");
        assert_eq!(s.ui_font, None);
        assert_eq!(s.code_font.as_deref(), Some("OpenMono Nerd"));
        assert_eq!((s.ui_size, s.code_size), (Some(14), Some(13)));
    }

    fn panel() -> Panel {
        Panel::new(
            &["Menlo".into(), "JetBrains Mono".into(), "Geist".into()],
            vec![("omp", "omp --mode acp"), ("Codex", "codex-acp")],
        )
    }

    #[test]
    fn menu_uses_the_larger_side_when_it_cannot_fit_below() {
        assert_eq!(menu_space(300., 200., 140.), (false, 140.));
        assert_eq!(menu_space(180., 50., 220.), (true, 180.));
        assert_eq!(menu_space(100., 160., 220.), (false, 160.));
    }

    #[test]
    fn filtering_preserves_the_saved_model_and_provider_index() {
        let mut p = panel();
        p.choices = Some(Choices {
            item: Item::Model,
            active: 76,
            saved: Some(76),
            models: (1..=100)
                .map(|i| agent::acp::Model {
                    id: format!("id-{i}"),
                    name: format!("Model {i}"),
                })
                .collect(),
            query: String::new(),
            state: ListState::Ready,
            request: Default::default(),
        });
        p.filter_choices("MODEL 9".into());
        let c = p.choices.as_ref().unwrap();
        assert_eq!(c.saved, Some(76));
        assert_eq!(c.matches(&p)[c.active], 9);
        let mut s = plain();
        assert!(p.apply_choice(&mut s, 9));
        assert_eq!(s.agent_model.as_deref(), Some("id-9"));
        p.filter_choices("missing".into());
        assert!(p.choices.as_ref().unwrap().matches(&p).is_empty());
        p.filter_choices(String::new());
        assert_eq!(p.choices.as_ref().unwrap().active, 76);
    }

    #[test]
    fn a_failed_or_pending_request_cannot_reset_the_model() {
        let mut p = panel();
        let mut s = plain();
        s.agent_model = Some("saved".into());
        for state in [ListState::Failed, ListState::Loading, ListState::Ready] {
            p.choices = Some(Choices {
                item: Item::Model,
                active: 0,
                saved: None,
                models: vec![],
                query: String::new(),
                state,
                request: Default::default(),
            });
            assert_eq!(p.apply_choice(&mut s, 0), state == ListState::Ready);
            assert_eq!(s.agent_model.is_none(), state == ListState::Ready);
        }
    }

    #[test]
    fn the_search_finds_rows_by_name_hint_or_value() {
        let mut p = panel();
        let s = plain();
        p.query = "mod".into();
        let names: Vec<_> = p.visible(&s).iter().map(|&i| ITEMS[i]).collect();
        assert!(names.contains(&Item::Model));
        assert!(!names.contains(&Item::Palette));
        // Words are matched apart, in any case, in the value too.
        p.query = "THEME fili".into();
        assert_eq!(p.visible(&s).len(), 1);
        p.query = "zzz".into();
        assert!(p.visible(&s).is_empty());
        // Stepping stays among the shown rows.
        p.query = "font".into();
        p.keep_selection(&s);
        let first = p.sel;
        assert_eq!(ITEMS[first], Item::UiFont);
        assert_eq!(ITEMS[p.step(&s, 1)], Item::CodeFont);
        assert_eq!(p.step(&s, -1), first);
    }

    #[test]
    fn the_palette_cycles_through_all_of_them() {
        let p = Panel::new(&[], vec![]);
        let mut s = plain();
        assert_eq!(value(&s, Item::Palette), "Fili.VSCode2026 Dark");
        let n = shell::theme::catalog().len();
        let mut seen = vec![value(&s, Item::Palette)];
        for _ in 1..n {
            p.change(&mut s, Item::Palette, 1);
            seen.push(value(&s, Item::Palette));
        }
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), n);
        p.change(&mut s, Item::Palette, 1);
        assert_eq!(value(&s, Item::Palette), "Fili.VSCode2026 Dark", "it wraps");
        p.change(&mut s, Item::Palette, -1);
        assert_eq!(value(&s, Item::Palette), "Rosé Pine Dawn");
    }

    #[test]
    fn offers_only_installed_fonts() {
        let p = panel();
        assert_eq!(p.ui_fonts, vec![None, Some("Geist".into())]);
        assert_eq!(p.code_fonts, vec!["Menlo", "JetBrains Mono"]);
        // Nothing known installed: the bundled code font is still offered.
        assert_eq!(
            Panel::new(&[], Vec::new()).code_fonts,
            vec![settings::CODE_FONT]
        );
    }

    #[test]
    fn values_cycle_both_ways_and_wrap() {
        let p = panel();
        let mut s = plain();
        assert!(p.change(&mut s, Item::CodeFont, 1));
        assert_eq!(s.code_font.as_deref(), Some("JetBrains Mono"));
        p.change(&mut s, Item::CodeFont, 1);
        assert_eq!(s.code_font.as_deref(), Some("Menlo"));
        p.change(&mut s, Item::CodeFont, -1);
        assert_eq!(s.code_font.as_deref(), Some("JetBrains Mono"));

        p.change(&mut s, Item::UiFont, 1);
        assert_eq!(s.ui_font.as_deref(), Some("Geist"));
        p.change(&mut s, Item::UiFont, 1);
        assert_eq!(s.ui_font, None);

        p.change(&mut s, Item::CodeSize, 1);
        assert_eq!(s.code_size, Some(15));
        p.change(&mut s, Item::UiSize, 1);
        assert_eq!(s.ui_size, Some(15));
        assert_eq!(value(&s, Item::UiSize), "15 px");
        p.change(&mut s, Item::Backdrop, 1);
        assert_eq!(s.backdrop.as_deref(), Some("glass"));
        p.change(&mut s, Item::Backdrop, 1);
        assert_eq!(s.backdrop.as_deref(), Some("aurora"));
        assert!(!p.change(&mut s, Item::Model, 1));
        p.change(&mut s, Item::DiffView, 1);
        assert_eq!(value(&s, Item::DiffView), "Split");
        p.change(&mut s, Item::DiffView, -1);
        assert_eq!(value(&s, Item::DiffView), "Unified");
    }

    #[test]
    fn a_font_not_in_the_list_steps_onto_the_list() {
        let p = panel();
        let mut s = Settings::defaults();
        s.code_font = Some("Comic Mono".into());
        p.change(&mut s, Item::CodeFont, 1);
        assert_eq!(s.code_font.as_deref(), Some("Menlo"));
        s.code_font = Some("Comic Mono".into());
        p.change(&mut s, Item::CodeFont, -1);
        assert_eq!(s.code_font.as_deref(), Some("JetBrains Mono"));
    }

    #[test]
    fn glass_tint_steps_and_clamps() {
        let p = panel();
        let mut s = Settings::defaults();
        s.glass_tint = Some(250);
        p.change(&mut s, Item::Glass, 1);
        assert_eq!(s.glass_tint, Some(255));
        s.glass_tint = Some(8);
        p.change(&mut s, Item::Glass, -1);
        assert_eq!(s.glass_tint, Some(0));
        assert_eq!(value(&s, Item::Glass), "0%");
    }

    #[test]
    fn agent_presets_model_and_review_style() {
        let p = panel();
        let mut s = Settings::defaults();
        s.agent_cmd = Some("omp --mode acp --model kimi".into());
        assert_eq!(value(&s, Item::Model), "kimi");
        // Switching agents drops the model.
        p.change(&mut s, Item::Agent, 1);
        assert_eq!(s.agent_cmd.as_deref(), Some("codex-acp"));
        assert_eq!(value(&s, Item::Model), "Agent default");
        assert!(!Item::Model.is_text() && !Item::Agent.is_text());
        let mut p = p;
        p.choices = Some(Choices {
            item: Item::Model,
            active: 0,
            saved: Some(0),
            models: vec![agent::acp::Model {
                id: "provider/model".into(),
                name: "Example".into(),
            }],
            query: String::new(),
            state: ListState::Ready,
            request: Default::default(),
        });
        assert!(p.apply_choice(&mut s, 1));
        assert_eq!(s.agent_cmd.as_deref(), Some("codex-acp"));
        assert_eq!(s.agent_model.as_deref(), Some("provider/model"));
        assert!(p.change(&mut s, Item::Agent, 1));
        assert_eq!(s.agent_model, None);

        p.change(&mut s, Item::Strictness, 1);
        assert_eq!(value(&s, Item::Strictness), "Strict");
        p.change(&mut s, Item::Answers, 1);
        assert_eq!(value(&s, Item::Answers), "Detailed");
        Item::Instructions.set_text(&mut s, "  Write in Polish ");
        assert_eq!(s.instructions.as_deref(), Some("Write in Polish"));
        Item::Instructions.set_text(&mut s, " ");
        assert_eq!(value(&s, Item::Instructions), "None");
    }
}
