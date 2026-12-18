//! What the window shows, as plain data: the view draws exactly this and decides nothing.

use super::layout::RowKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Muted,
    Accent,
    Caution,
    Danger,
    Positive,
}

/// The box beside a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    On,
    Off,
    /// Ticked and can't be changed (a requirement).
    FixedOn,
    /// Unticked and can't be ticked (blocked, or what it needs is missing).
    FixedOff,
    /// No box (while installing).
    None,
}

impl Tick {
    pub fn is_on(self) -> bool {
        matches!(self, Self::On | Self::FixedOn)
    }

    pub fn can_toggle(self) -> bool {
        matches!(self, Self::On | Self::Off)
    }
}

/// How a row's status reads while work runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Activity {
    #[default]
    Idle,
    Waiting,
    Working,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub key: RowKey,
    /// 0 for a feature or shared row, 1 under a feature.
    pub depth: u8,
    pub feature: bool,
    pub title: String,
    pub caption: String,
    pub tick: Tick,
    /// Why the box can't change, for its tooltip and screen readers.
    pub fixed_reason: Option<String>,
    /// Dimmed: not part of what happens.
    pub dim: bool,
    pub status: String,
    pub tone: Tone,
    pub activity: Activity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub tone: Tone,
    pub title: String,
    pub body: Vec<NoticeLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeLine {
    Text(String),
    Item(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub label: String,
    /// Why it can't be used now; `None` when it can.
    pub disabled: Option<String>,
    /// Drawn as the accent button (else outlined).
    pub accent: bool,
}

impl Action {
    pub fn new(label: &str) -> Self {
        Self { label: label.to_owned(), disabled: None, accent: true }
    }

    pub fn enabled(&self) -> bool {
        self.disabled.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// `None` shows "Not found".
    pub path: Option<String>,
    pub hint: String,
    pub hint_tone: Tone,
    pub can_change: bool,
}

/// One option with a fixed set of values (Apex's Replace / Alongside).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    /// (value, title, caption)
    pub values: Vec<(String, String, String)>,
    pub selected: usize,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footer {
    pub status: String,
    pub tone: Tone,
    /// The last job finished: a tick beside the status.
    pub done: bool,
    pub secondary: Option<Action>,
    pub primary: Action,
}

/// The "Continue with Blackbird" offer, beside (never instead of) Install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    pub title: String,
    pub body: String,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub window_title: String,
    pub name: String,
    pub version: String,
    pub summary: String,
    /// Single products say what they replace, under the summary.
    pub replaces: Option<String>,
    pub folder: Folder,
    pub choice: Option<Choice>,
    /// "Shaders", "Installing", …; `None` hides the rows.
    pub rows_label: Option<String>,
    pub rows: Vec<Row>,
    pub notices: Vec<Notice>,
    /// The "Restart as administrator" banner.
    pub elevate: bool,
    /// The single product's "Also delete …" checkbox: (label, checked).
    pub cleanup: Option<(String, bool)>,
    /// Shown when Blackbird is the launcher in this folder and this setup isn't Blackbird's.
    pub handoff: Option<Handoff>,
    pub footer: Footer,
    /// False while the journal is open: the window refuses to close.
    pub can_close: bool,
}
