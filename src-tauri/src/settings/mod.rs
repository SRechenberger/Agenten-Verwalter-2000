//! Einstellungen der App (ADR 012). Die Datenbank ist die Quelle; fehlt ein Wert oder ist er
//! unlesbar, gilt der Standardwert, ohne dass der gespeicherte Text überschrieben wird.
pub mod model;

use std::collections::{BTreeMap, HashMap};

use serde::de::DeserializeOwned;
use tauri::AppHandle;

use crate::agents::event::{Effort, Mode, ModelId};
use crate::behavior::Behavior;
use crate::db::settings as setting_rows;
use crate::db::skins as skin_rows;
use crate::db::{Database, enum_from_text, enum_to_text};
use crate::error::CommandError;
use crate::filesystem::workspace::{WORKSPACES_DIR, data_dir, home_dir};
use crate::remote::server::DEFAULT_PORT as DEFAULT_REMOTE_PORT;
use crate::session_tools::model::SelfRelease;
use crate::skills::{self, model::SkillKind, model::SkillOrigin};
use crate::skins::kinds::SkinKind;
use model::{
    ColorScheme, MasterQueue, NotePlacement, OperatingMode, PanelId, PanelWidths, ReaderPlacement,
    Settings, SettingsChange, SettingsOverview, SoundSettings, TerminalPlacement, WorktreeLocation,
};

const KEY_COLOR_SCHEME: &str = "color_scheme";
const KEY_DEFAULT_MODEL: &str = "default_model";
const KEY_DEFAULT_EFFORT: &str = "default_effort";
const KEY_DEFAULT_MODE: &str = "default_mode";
pub(crate) const KEY_OPERATING_MODE: &str = "operating_mode";
/// Nur noch für den Umzug der alten Betriebsarten gelesen (ADR 083, A2).
pub(crate) const KEY_LOCAL_MODEL: &str = "local_model";
/// JSON eines `EndpointChoice`; leer oder fehlend = kein Standard-Endpunkt.
pub(crate) const KEY_DEFAULT_ENDPOINT: &str = "default_endpoint";
const KEY_DEFAULT_CODEX_MODEL: &str = "default_codex_model";
const KEY_MASTER_DIR: &str = "master_dir";
const KEY_MARK_UNSOURCED: &str = "mark_unsourced";
const KEY_SKIN_STYLE: &str = "skin_style";
const KEY_SKIN_SOUND: &str = "skin_sound";
const KEY_DEFAULT_SELF_RELEASE: &str = "default_self_release";
const KEY_DEFAULT_AUTO_RESUME: &str = "default_auto_resume";
/// Leer = unbegrenzt; fehlt der Schlüssel, gilt der Standard (ADR 068).
const KEY_MAX_AGENTS: &str = "max_agents";
/// Grenzen je Anbieter (ADR 083); leer = unbegrenzt. Fehlt `KEY_MAX_AGENTS_CLAUDE` noch, hat der Umzug
/// (`migrate_provider_limits`) nicht gelaufen: Es gilt dann `KEY_MAX_AGENTS`.
const KEY_MAX_AGENTS_CLAUDE: &str = "max_agents_claude";
const KEY_MAX_AGENTS_CODEX: &str = "max_agents_codex";
/// Leer = aus; fehlt der Schlüssel, gilt der Standard (ADR 068, Taiga-Story 130).
const KEY_QUOTA_HOLD_PERCENT: &str = "quota_hold_percent";
/// `first` oder `outside`; fehlt der Schlüssel oder gilt ein unbekannter Wert, gilt `first` (ADR 068,
/// Nachtrag „Master-Sessions“).
const KEY_MASTER_QUEUE: &str = "master_queue";
/// Leer = aus; fehlt der Schlüssel, gilt der Standard (ADR 070).
const KEY_MASTER_COMPACT_TOKENS: &str = "master_compact_tokens";
/// Leer = aus; fehlt der Schlüssel, gilt der Standard (ADR 082).
const KEY_MASTER_WARM_HOURS: &str = "master_warm_hours";
/// JSON-Objekt `{<Repository-Pfad>: <Befehl>}` (ADR 093); fehlt der Schlüssel, ist es leer.
const KEY_WORKTREE_SETUP: &str = "worktree_setup";
const KEY_WORKTREE_MIN_NEED_GB: &str = "worktree_min_need_gb";
const KEY_WORKTREE_WARN_BELOW_GB: &str = "worktree_warn_below_gb";
const KEY_WORKTREE_CHECK_MINUTES: &str = "worktree_check_minutes";
/// Fehlt der Schlüssel, gilt `in_repository` (ADR 093); keine Migration.
const KEY_WORKTREE_LOCATION: &str = "worktree_location";
/// JSON-Liste; fehlt der Schlüssel, gilt `DEFAULT_COMMAND_PROGRAMS` (ADR 073).
const KEY_COMMAND_PROGRAMS: &str = "command_programs";
/// JSON-Liste absoluter Ordner (ADR 026, Taiga 139).
const KEY_ARTIFACT_FOLDERS: &str = "artifact_folders";
const KEY_TERMINAL_PLACEMENT: &str = "terminal_placement";
const KEY_NOTE_PLACEMENT: &str = "note_placement";
const KEY_DASHBOARD_READER_PLACEMENT: &str = "dashboard_reader_placement";
const KEY_ACTIVITY_PLACEMENT: &str = "activity_placement";
const KEY_ACTIVITY_OPEN: &str = "activity_open";
const KEY_SOUNDS: &str = "sounds";
/// JSON-Objekt Schlüssel → Text (ADR 092): die Ergänzungen zur Anleitung für Agenten.
const KEY_GUIDE_ADDENDA: &str = "guide_addenda";
/// JSON von `Behavior` (ADR 092): Verhalten der Agenten auf der Ebene global.
const KEY_BEHAVIOR: &str = "behavior";
const KEY_TERMINAL_HEIGHT: &str = "terminal_height";
const KEY_TERMINAL_WIDTH: &str = "terminal_width";
const KEY_REMOTE_ENABLED: &str = "remote_enabled";
const KEY_REMOTE_PORT: &str = "remote_port";
const KEY_REMOTE_HOST_ID: &str = "remote_host_id";

/// Erlaubte Werte von „Stationen anhalten ab … %“.
pub const QUOTA_HOLD_RANGE: std::ops::RangeInclusive<u32> = 1..=100;

/// Erlaubte Grenzen von „Master zusammenfassen ab … Tokens“.
pub const MASTER_COMPACT_RANGE: std::ops::RangeInclusive<u32> = 50_000..=2_000_000;

/// Erlaubte Werte von „Master warmhalten bis … Stunden Ruhe“.
pub const MASTER_WARM_RANGE: std::ops::RangeInclusive<u32> = 1..=24;

/// Erlaubte Werte von „Mindestbedarf je Worktree“ in GB (ADR 093).
pub const WORKTREE_MIN_NEED_RANGE: std::ops::RangeInclusive<u32> = 1..=1000;

/// Erlaubte Werte von „Warnschwelle“ in GB frei (ADR 093).
pub const WORKTREE_WARN_RANGE: std::ops::RangeInclusive<u32> = 1..=10_000;

/// Erlaubte Werte von „Prüftakt“ in Minuten (ADR 093).
pub const WORKTREE_CHECK_RANGE: std::ops::RangeInclusive<u32> = 1..=60;

/// Grenzen für die gemerkte Größe des Terminal-Docks in Pixeln.
const TERMINAL_SIZE_RANGE: std::ops::RangeInclusive<u32> = 100..=10000;

/// Grenzen für die gemerkte Breite einer Leiste in Pixeln. Die eigentlichen Mindest- und
/// Standardbreiten kennt nur die Oberfläche (ADR 056).
const PANEL_WIDTH_RANGE: std::ops::RangeInclusive<u32> = 120..=10000;

fn panel_key(panel: PanelId) -> &'static str {
    match panel {
        PanelId::Sidebar => "panel_width.sidebar",
        PanelId::FilesTree => "panel_width.changes_tree",
        PanelId::ArtifactsList => "panel_width.artifacts_list",
        PanelId::Background => "panel_width.background",
        PanelId::SettingsNav => "panel_width.settings_nav",
        PanelId::DashboardFolders => "panel_width.dashboard_folders",
        PanelId::DashboardReader => "panel_width.dashboard_reader",
        PanelId::ImplementationTimeline => "panel_width.implementation_timeline",
        PanelId::DashboardReaderHeight => "panel_width.dashboard_reader_height",
        PanelId::ActivityHeight => "panel_width.activity_height",
    }
}

/// Alle Leisten in der Reihenfolge von `PanelId`.
const ALL_PANELS: [PanelId; 10] = [
    PanelId::Sidebar,
    PanelId::FilesTree,
    PanelId::ArtifactsList,
    PanelId::Background,
    PanelId::SettingsNav,
    PanelId::DashboardFolders,
    PanelId::DashboardReader,
    PanelId::ImplementationTimeline,
    PanelId::DashboardReaderHeight,
    PanelId::ActivityHeight,
];

/// Schlüssel der eingeklappten Leiste: `panel_collapsed.<Name wie in panel_width.*>`; fehlt er, ist sie offen.
fn collapsed_key(panel: PanelId) -> &'static str {
    match panel {
        PanelId::Sidebar => "panel_collapsed.sidebar",
        PanelId::FilesTree => "panel_collapsed.changes_tree",
        PanelId::ArtifactsList => "panel_collapsed.artifacts_list",
        PanelId::Background => "panel_collapsed.background",
        PanelId::SettingsNav => "panel_collapsed.settings_nav",
        PanelId::DashboardFolders => "panel_collapsed.dashboard_folders",
        PanelId::DashboardReader => "panel_collapsed.dashboard_reader",
        PanelId::ImplementationTimeline => "panel_collapsed.implementation_timeline",
        PanelId::DashboardReaderHeight => "panel_collapsed.dashboard_reader_height",
        PanelId::ActivityHeight => "panel_collapsed.activity_height",
    }
}

fn stored_panel_width(stored: &HashMap<String, String>, panel: PanelId) -> Option<u32> {
    stored
        .get(panel_key(panel))
        .and_then(|text: &String| text.parse::<u32>().ok())
}

/// „Neues Vorhaben“ startet mit denselben Werten, solange die Einstellungen nicht geladen sind.
pub const DEFAULT_SETTINGS: Settings = Settings {
    color_scheme: ColorScheme::System,
    default_model: ModelId::Sonnet,
    default_effort: Effort::High,
    default_mode: Mode::Auto,
    operating_mode: OperatingMode::Claude,
    default_endpoint: None,
    default_codex_model: None,
    master_dir: None,
    mark_unsourced: true,
    skin_style: None,
    skin_sound: None,
    default_self_release: SelfRelease::OFF,
    default_auto_resume: false,
    max_agents: Some(4),
    max_agents_claude: Some(4),
    max_agents_codex: None,
    quota_hold_percent: Some(90),
    master_queue: MasterQueue::First,
    master_compact_tokens: Some(150_000),
    master_warm_hours: Some(8),
    worktree_setup: BTreeMap::new(),
    worktree_min_need_gb: 10,
    worktree_warn_below_gb: 30,
    worktree_check_minutes: 5,
    worktree_location: WorktreeLocation::InRepository,
    // ponytail: eine `const` hält keine Zeichenketten; `load` setzt `DEFAULT_COMMAND_PROGRAMS` ein.
    command_programs: Vec::new(),
    artifact_folders: Vec::new(),
    terminal_placement: TerminalPlacement::Bottom,
    note_placement: NotePlacement::Dock,
    terminal_height: 260,
    terminal_width: 460,
    panel_widths: PanelWidths {
        sidebar: None,
        files_tree: None,
        artifacts_list: None,
        background: None,
        settings_nav: None,
        dashboard_folders: None,
        dashboard_reader: None,
        implementation_timeline: None,
        dashboard_reader_height: None,
        activity_height: None,
    },
    collapsed_panels: Vec::new(),
    dashboard_reader_placement: ReaderPlacement::Right,
    activity_placement: ReaderPlacement::Right,
    activity_open: false,
    sounds: SoundSettings::DEFAULT,
    guide_addenda: BTreeMap::new(),
    behavior: Behavior::DEFAULT,
};

/// Die gespeicherte ID eines Pakets der Art `kind`; `None`, wenn nichts gewählt ist oder das Paket
/// fehlt oder eine andere Art hat. Der gespeicherte Text bleibt unberührt: gibt es das Paket wieder,
/// gilt es wieder. Artneutral: `skin_style` mit `SkinKind::Style`, `skin_sound` mit `SkinKind::Sound`.
fn active_skin(
    database: &Database,
    stored: &HashMap<String, String>,
    key: &str,
    kind: SkinKind,
) -> Result<Option<String>, CommandError> {
    let Some(id) = stored
        .get(key)
        .map(|text: &String| text.trim())
        .filter(|text: &&str| !text.is_empty())
    else {
        return Ok(None);
    };
    let found: Option<String> = database.with(|connection| skin_rows::kind_of(connection, id))?;
    Ok((found.as_deref() == Some(kind.text())).then(|| id.to_owned()))
}

/// Schreibt die Wahl eines Pakets; eine ID, die es nicht gibt oder die zu einer anderen Art gehört,
/// wird mit einem Satz abgelehnt. Leer oder `None` schaltet ab.
fn write_skin_choice(
    connection: &rusqlite::Connection,
    key: &str,
    kind: SkinKind,
    id: Option<&str>,
) -> Result<(), CommandError> {
    let Some(id) = id.map(str::trim).filter(|text: &&str| !text.is_empty()) else {
        return setting_rows::write(connection, key, "");
    };
    match skin_rows::kind_of(connection, id)? {
        None => Err(CommandError::Skin(
            "Dieses Paket gibt es nicht (mehr).".to_owned(),
        )),
        Some(found) if found != kind.text() => Err(CommandError::Skin(
            "Dieses Paket gehört zu einer anderen Art.".to_owned(),
        )),
        Some(_) => setting_rows::write(connection, key, id),
    }
}

pub fn load(database: &Database) -> Result<Settings, CommandError> {
    let stored: HashMap<String, String> =
        database.with(|connection| setting_rows::read_all(connection))?;
    Ok(Settings {
        color_scheme: stored_or(&stored, KEY_COLOR_SCHEME, DEFAULT_SETTINGS.color_scheme),
        default_model: stored_or(&stored, KEY_DEFAULT_MODEL, DEFAULT_SETTINGS.default_model),
        default_effort: stored_or(&stored, KEY_DEFAULT_EFFORT, DEFAULT_SETTINGS.default_effort),
        default_mode: stored_or(&stored, KEY_DEFAULT_MODE, DEFAULT_SETTINGS.default_mode),
        operating_mode: stored_or(&stored, KEY_OPERATING_MODE, DEFAULT_SETTINGS.operating_mode),
        default_endpoint: stored
            .get(KEY_DEFAULT_ENDPOINT)
            .and_then(|text: &String| serde_json::from_str(text).ok()),
        default_codex_model: stored
            .get(KEY_DEFAULT_CODEX_MODEL)
            .map(|text: &String| text.trim())
            .filter(|text: &&str| !text.is_empty())
            .map(str::to_owned),
        master_dir: stored
            .get(KEY_MASTER_DIR)
            .map(|text: &String| text.trim())
            .filter(|text: &&str| !text.is_empty())
            .map(str::to_owned),
        mark_unsourced: stored
            .get(KEY_MARK_UNSOURCED)
            .and_then(|text: &String| text.parse::<bool>().ok())
            .unwrap_or(DEFAULT_SETTINGS.mark_unsourced),
        skin_style: active_skin(database, &stored, KEY_SKIN_STYLE, SkinKind::Style)?,
        skin_sound: active_skin(database, &stored, KEY_SKIN_SOUND, SkinKind::Sound)?,
        default_self_release: stored
            .get(KEY_DEFAULT_SELF_RELEASE)
            .and_then(|text: &String| serde_json::from_str(text).ok())
            .unwrap_or(DEFAULT_SETTINGS.default_self_release),
        default_auto_resume: stored
            .get(KEY_DEFAULT_AUTO_RESUME)
            .and_then(|text: &String| text.parse::<bool>().ok())
            .unwrap_or(DEFAULT_SETTINGS.default_auto_resume),
        max_agents: stored
            .get(KEY_MAX_AGENTS)
            .map_or(DEFAULT_SETTINGS.max_agents, |text: &String| {
                stored_max_agents(text)
            }),
        max_agents_claude: stored
            .get(KEY_MAX_AGENTS_CLAUDE)
            .or_else(|| stored.get(KEY_MAX_AGENTS))
            .map_or(DEFAULT_SETTINGS.max_agents_claude, |text: &String| {
                stored_max_agents(text)
            }),
        max_agents_codex: stored
            .get(KEY_MAX_AGENTS_CODEX)
            .and_then(|text: &String| stored_max_agents(text)),
        quota_hold_percent: stored
            .get(KEY_QUOTA_HOLD_PERCENT)
            .map_or(DEFAULT_SETTINGS.quota_hold_percent, |text: &String| {
                stored_quota_hold_percent(text)
            }),
        master_queue: stored_or(&stored, KEY_MASTER_QUEUE, DEFAULT_SETTINGS.master_queue),
        master_compact_tokens: stored
            .get(KEY_MASTER_COMPACT_TOKENS)
            .map_or(DEFAULT_SETTINGS.master_compact_tokens, |text: &String| {
                stored_master_compact_tokens(text)
            }),
        master_warm_hours: stored
            .get(KEY_MASTER_WARM_HOURS)
            .map_or(DEFAULT_SETTINGS.master_warm_hours, |text: &String| {
                stored_master_warm_hours(text)
            }),
        worktree_setup: stored
            .get(KEY_WORKTREE_SETUP)
            .and_then(|text: &String| serde_json::from_str(text).ok())
            .unwrap_or_default(),
        worktree_min_need_gb: stored_in_range(
            &stored,
            KEY_WORKTREE_MIN_NEED_GB,
            &WORKTREE_MIN_NEED_RANGE,
            DEFAULT_SETTINGS.worktree_min_need_gb,
        ),
        worktree_warn_below_gb: stored_in_range(
            &stored,
            KEY_WORKTREE_WARN_BELOW_GB,
            &WORKTREE_WARN_RANGE,
            DEFAULT_SETTINGS.worktree_warn_below_gb,
        ),
        worktree_check_minutes: stored_in_range(
            &stored,
            KEY_WORKTREE_CHECK_MINUTES,
            &WORKTREE_CHECK_RANGE,
            DEFAULT_SETTINGS.worktree_check_minutes,
        ),
        worktree_location: stored_or(
            &stored,
            KEY_WORKTREE_LOCATION,
            DEFAULT_SETTINGS.worktree_location,
        ),
        command_programs: stored
            .get(KEY_COMMAND_PROGRAMS)
            .and_then(|text: &String| serde_json::from_str::<Vec<String>>(text).ok())
            .unwrap_or_else(default_command_programs),
        artifact_folders: stored
            .get(KEY_ARTIFACT_FOLDERS)
            .and_then(|text: &String| serde_json::from_str::<Vec<String>>(text).ok())
            .unwrap_or_default(),
        terminal_placement: stored_or(
            &stored,
            KEY_TERMINAL_PLACEMENT,
            DEFAULT_SETTINGS.terminal_placement,
        ),
        note_placement: stored_or(&stored, KEY_NOTE_PLACEMENT, DEFAULT_SETTINGS.note_placement),
        terminal_height: stored
            .get(KEY_TERMINAL_HEIGHT)
            .and_then(|text: &String| text.parse::<u32>().ok())
            .unwrap_or(DEFAULT_SETTINGS.terminal_height),
        terminal_width: stored
            .get(KEY_TERMINAL_WIDTH)
            .and_then(|text: &String| text.parse::<u32>().ok())
            .unwrap_or(DEFAULT_SETTINGS.terminal_width),
        panel_widths: PanelWidths {
            sidebar: stored_panel_width(&stored, PanelId::Sidebar),
            files_tree: stored_panel_width(&stored, PanelId::FilesTree),
            artifacts_list: stored_panel_width(&stored, PanelId::ArtifactsList),
            background: stored_panel_width(&stored, PanelId::Background),
            settings_nav: stored_panel_width(&stored, PanelId::SettingsNav),
            dashboard_folders: stored_panel_width(&stored, PanelId::DashboardFolders),
            dashboard_reader: stored_panel_width(&stored, PanelId::DashboardReader),
            implementation_timeline: stored_panel_width(&stored, PanelId::ImplementationTimeline),
            dashboard_reader_height: stored_panel_width(&stored, PanelId::DashboardReaderHeight),
            activity_height: stored_panel_width(&stored, PanelId::ActivityHeight),
        },
        collapsed_panels: ALL_PANELS
            .into_iter()
            .filter(|panel: &PanelId| {
                stored
                    .get(collapsed_key(*panel))
                    .is_some_and(|text| text == "true")
            })
            .collect(),
        dashboard_reader_placement: stored_or(
            &stored,
            KEY_DASHBOARD_READER_PLACEMENT,
            DEFAULT_SETTINGS.dashboard_reader_placement,
        ),
        activity_placement: stored_or(
            &stored,
            KEY_ACTIVITY_PLACEMENT,
            DEFAULT_SETTINGS.activity_placement,
        ),
        activity_open: stored
            .get(KEY_ACTIVITY_OPEN)
            .and_then(|text: &String| text.parse::<bool>().ok())
            .unwrap_or(DEFAULT_SETTINGS.activity_open),
        sounds: stored
            .get(KEY_SOUNDS)
            .and_then(|text: &String| serde_json::from_str::<SoundSettings>(text).ok())
            .map_or(SoundSettings::DEFAULT, SoundSettings::normalized),
        guide_addenda: stored
            .get(KEY_GUIDE_ADDENDA)
            .and_then(|text: &String| serde_json::from_str(text).ok())
            .unwrap_or_default(),
        behavior: stored
            .get(KEY_BEHAVIOR)
            .and_then(|text: &String| serde_json::from_str(text).ok())
            .unwrap_or(DEFAULT_SETTINGS.behavior),
    })
}

/// Nur das Verhalten auf der Ebene global (ADR 092), ohne die übrigen Einstellungen zu laden.
pub fn load_behavior(connection: &rusqlite::Connection) -> Result<Behavior, CommandError> {
    Ok(setting_rows::read_all(connection)?
        .get(KEY_BEHAVIOR)
        .and_then(|text: &String| serde_json::from_str(text).ok())
        .unwrap_or(DEFAULT_SETTINGS.behavior))
}

/// Speichert genau die geänderten Schlüssel und gibt den ganzen neuen Stand zurück.
pub fn update(database: &Database, change: SettingsChange) -> Result<Settings, CommandError> {
    if let SettingsChange::DefaultEndpoint {
        value: Some(choice),
    } = &change
    {
        crate::endpoints::check_choice(&crate::endpoints::list(database)?, choice)?;
    }
    if let SettingsChange::TerminalHeight { value } | SettingsChange::TerminalWidth { value } =
        &change
        && !TERMINAL_SIZE_RANGE.contains(value)
    {
        return Err(CommandError::Internal(
            "Terminalgröße außerhalb 100–10000 px".to_owned(),
        ));
    }
    if let SettingsChange::MaxAgents { value: Some(0) }
    | SettingsChange::MaxAgentsClaude { value: Some(0) }
    | SettingsChange::MaxAgentsCodex { value: Some(0) } = &change
    {
        return Err(CommandError::Internal(
            "Gleichzeitige Agenten: mindestens 1 oder leer".to_owned(),
        ));
    }
    if let SettingsChange::QuotaHoldPercent {
        value: Some(percent),
    } = &change
        && !QUOTA_HOLD_RANGE.contains(percent)
    {
        return Err(CommandError::Internal(
            "Stationen anhalten ab: 1 bis 100 % oder leer".to_owned(),
        ));
    }
    if let SettingsChange::MasterCompactTokens {
        value: Some(tokens),
    } = &change
        && !MASTER_COMPACT_RANGE.contains(tokens)
    {
        return Err(CommandError::Internal(
            "Master zusammenfassen: 50 000 bis 2 000 000 Tokens oder leer".to_owned(),
        ));
    }
    if let SettingsChange::MasterWarmHours { value: Some(hours) } = &change
        && !MASTER_WARM_RANGE.contains(hours)
    {
        return Err(CommandError::Internal(
            "Master warmhalten: 1 bis 24 Stunden oder leer".to_owned(),
        ));
    }
    let worktree_number = match &change {
        SettingsChange::WorktreeMinNeedGb { value } => Some((
            value,
            &WORKTREE_MIN_NEED_RANGE,
            "Mindestbedarf je Worktree: 1 bis 1000 GB",
        )),
        SettingsChange::WorktreeWarnBelowGb { value } => {
            Some((value, &WORKTREE_WARN_RANGE, "Warnschwelle: 1 bis 10000 GB"))
        }
        SettingsChange::WorktreeCheckMinutes { value } => {
            Some((value, &WORKTREE_CHECK_RANGE, "Prüftakt: 1 bis 60 Minuten"))
        }
        _ => None,
    };
    if let Some((value, range, message)) = worktree_number
        && !range.contains(value)
    {
        return Err(CommandError::Internal(message.to_owned()));
    }
    if let SettingsChange::PanelWidth {
        value: Some(width), ..
    } = &change
        && !PANEL_WIDTH_RANGE.contains(width)
    {
        return Err(CommandError::Internal(
            "Leistenbreite außerhalb 120–10000 px".to_owned(),
        ));
    }
    database.with(|connection| {
        let transaction = connection.transaction()?;
        match change {
            SettingsChange::ColorScheme { value } => {
                setting_rows::write(&transaction, KEY_COLOR_SCHEME, &enum_to_text(&value)?)?;
            }
            SettingsChange::DefaultModel { value } => {
                setting_rows::write(&transaction, KEY_DEFAULT_MODEL, &enum_to_text(&value)?)?;
            }
            SettingsChange::DefaultMode { mode, effort } => {
                setting_rows::write(&transaction, KEY_DEFAULT_MODE, &enum_to_text(&mode)?)?;
                setting_rows::write(&transaction, KEY_DEFAULT_EFFORT, &enum_to_text(&effort)?)?;
            }
            SettingsChange::OperatingMode { value } => {
                setting_rows::write(&transaction, KEY_OPERATING_MODE, &enum_to_text(&value)?)?;
            }
            SettingsChange::DefaultEndpoint { value } => {
                let text = match value {
                    Some(choice) => serde_json::to_string(&choice)
                        .map_err(|error| CommandError::Internal(error.to_string()))?,
                    None => String::new(),
                };
                setting_rows::write(&transaction, KEY_DEFAULT_ENDPOINT, &text)?;
            }
            SettingsChange::DefaultCodexModel { value } => {
                // Leer = Standardmodell; `load` liest leere Texte als „nicht gesetzt“.
                setting_rows::write(
                    &transaction,
                    KEY_DEFAULT_CODEX_MODEL,
                    value.as_deref().map_or("", str::trim),
                )?;
            }
            SettingsChange::MasterDir { value } => {
                // Leer = kein Master-Ordner; `load` liest leere Texte als „nicht gesetzt“.
                setting_rows::write(
                    &transaction,
                    KEY_MASTER_DIR,
                    value.as_deref().map_or("", str::trim),
                )?;
            }
            SettingsChange::MarkUnsourced { value } => {
                setting_rows::write(&transaction, KEY_MARK_UNSOURCED, &value.to_string())?;
            }
            SettingsChange::SkinStyle { value } => {
                write_skin_choice(
                    &transaction,
                    KEY_SKIN_STYLE,
                    SkinKind::Style,
                    value.as_deref(),
                )?;
            }
            SettingsChange::SkinSound { value } => {
                write_skin_choice(
                    &transaction,
                    KEY_SKIN_SOUND,
                    SkinKind::Sound,
                    value.as_deref(),
                )?;
            }
            SettingsChange::DefaultSelfRelease { value } => {
                let text = serde_json::to_string(&value)
                    .map_err(|error| CommandError::Internal(error.to_string()))?;
                setting_rows::write(&transaction, KEY_DEFAULT_SELF_RELEASE, &text)?;
            }
            SettingsChange::MaxAgents { value } => {
                let text = value
                    .map(|limit: u32| limit.to_string())
                    .unwrap_or_default();
                setting_rows::write(&transaction, KEY_MAX_AGENTS, &text)?;
            }
            SettingsChange::MaxAgentsClaude { value } => {
                let text = value
                    .map(|limit: u32| limit.to_string())
                    .unwrap_or_default();
                setting_rows::write(&transaction, KEY_MAX_AGENTS_CLAUDE, &text)?;
            }
            SettingsChange::MaxAgentsCodex { value } => {
                let text = value
                    .map(|limit: u32| limit.to_string())
                    .unwrap_or_default();
                setting_rows::write(&transaction, KEY_MAX_AGENTS_CODEX, &text)?;
            }
            SettingsChange::QuotaHoldPercent { value } => {
                let text = value
                    .map(|percent: u32| percent.to_string())
                    .unwrap_or_default();
                setting_rows::write(&transaction, KEY_QUOTA_HOLD_PERCENT, &text)?;
            }
            SettingsChange::MasterCompactTokens { value } => {
                let text = value
                    .map(|tokens: u32| tokens.to_string())
                    .unwrap_or_default();
                setting_rows::write(&transaction, KEY_MASTER_COMPACT_TOKENS, &text)?;
            }
            SettingsChange::MasterWarmHours { value } => {
                let text = value
                    .map(|hours: u32| hours.to_string())
                    .unwrap_or_default();
                setting_rows::write(&transaction, KEY_MASTER_WARM_HOURS, &text)?;
            }
            SettingsChange::WorktreeSetup {
                repository,
                command,
            } => {
                let mut setup: BTreeMap<String, String> = setting_rows::read_all(&transaction)?
                    .get(KEY_WORKTREE_SETUP)
                    .and_then(|text: &String| serde_json::from_str(text).ok())
                    .unwrap_or_default();
                match command.as_deref().map(str::trim) {
                    Some(command) if !command.is_empty() => {
                        setup.insert(repository, command.to_owned());
                    }
                    _ => {
                        setup.remove(&repository);
                    }
                }
                let text = serde_json::to_string(&setup)
                    .map_err(|error| CommandError::Internal(error.to_string()))?;
                setting_rows::write(&transaction, KEY_WORKTREE_SETUP, &text)?;
            }
            SettingsChange::WorktreeMinNeedGb { value } => {
                setting_rows::write(&transaction, KEY_WORKTREE_MIN_NEED_GB, &value.to_string())?;
            }
            SettingsChange::WorktreeWarnBelowGb { value } => {
                setting_rows::write(&transaction, KEY_WORKTREE_WARN_BELOW_GB, &value.to_string())?;
            }
            SettingsChange::WorktreeCheckMinutes { value } => {
                setting_rows::write(&transaction, KEY_WORKTREE_CHECK_MINUTES, &value.to_string())?;
            }
            SettingsChange::WorktreeLocation { value } => {
                setting_rows::write(&transaction, KEY_WORKTREE_LOCATION, &enum_to_text(&value)?)?;
            }
            SettingsChange::CommandPrograms { value } => {
                let programs = checked_programs(&value)?;
                let text = serde_json::to_string(&programs)
                    .map_err(|error| CommandError::Internal(error.to_string()))?;
                setting_rows::write(&transaction, KEY_COMMAND_PROGRAMS, &text)?;
            }
            SettingsChange::ArtifactFolders { value } => {
                let stored: Vec<String> = setting_rows::read_all(&transaction)?
                    .get(KEY_ARTIFACT_FOLDERS)
                    .and_then(|text: &String| serde_json::from_str(text).ok())
                    .unwrap_or_default();
                let folders = checked_folders(&value, &stored)?;
                let text = serde_json::to_string(&folders)
                    .map_err(|error| CommandError::Internal(error.to_string()))?;
                setting_rows::write(&transaction, KEY_ARTIFACT_FOLDERS, &text)?;
            }
            SettingsChange::DefaultAutoResume { value } => {
                setting_rows::write(&transaction, KEY_DEFAULT_AUTO_RESUME, &value.to_string())?;
            }
            SettingsChange::TerminalPlacement { value } => {
                setting_rows::write(&transaction, KEY_TERMINAL_PLACEMENT, &enum_to_text(&value)?)?;
            }
            SettingsChange::Sounds { value } => {
                let text = serde_json::to_string(&value.normalized())
                    .map_err(|error| CommandError::Internal(error.to_string()))?;
                setting_rows::write(&transaction, KEY_SOUNDS, &text)?;
            }
            SettingsChange::GuideAddendum { topic, text } => {
                let mut addenda: BTreeMap<String, String> = setting_rows::read_all(&transaction)?
                    .get(KEY_GUIDE_ADDENDA)
                    .and_then(|stored: &String| serde_json::from_str(stored).ok())
                    .unwrap_or_default();
                match crate::guide::checked_addendum(&topic, &text)
                    .map_err(CommandError::Internal)?
                {
                    Some(checked) => addenda.insert(topic, checked),
                    None => addenda.remove(&topic),
                };
                let text = serde_json::to_string(&addenda)
                    .map_err(|error| CommandError::Internal(error.to_string()))?;
                setting_rows::write(&transaction, KEY_GUIDE_ADDENDA, &text)?;
            }
            SettingsChange::Behavior { value } => {
                let text = serde_json::to_string(&value)
                    .map_err(|error| CommandError::Internal(error.to_string()))?;
                setting_rows::write(&transaction, KEY_BEHAVIOR, &text)?;
            }
            SettingsChange::MasterQueue { value } => {
                setting_rows::write(&transaction, KEY_MASTER_QUEUE, &enum_to_text(&value)?)?;
            }
            SettingsChange::NotePlacement { value } => {
                setting_rows::write(&transaction, KEY_NOTE_PLACEMENT, &enum_to_text(&value)?)?;
            }
            SettingsChange::DashboardReaderPlacement { value } => {
                setting_rows::write(
                    &transaction,
                    KEY_DASHBOARD_READER_PLACEMENT,
                    &enum_to_text(&value)?,
                )?;
            }
            SettingsChange::ActivityPlacement { value } => {
                setting_rows::write(&transaction, KEY_ACTIVITY_PLACEMENT, &enum_to_text(&value)?)?;
            }
            SettingsChange::ActivityOpen { value } => {
                setting_rows::write(&transaction, KEY_ACTIVITY_OPEN, &value.to_string())?;
            }
            SettingsChange::TerminalHeight { value } => {
                setting_rows::write(&transaction, KEY_TERMINAL_HEIGHT, &value.to_string())?;
            }
            SettingsChange::TerminalWidth { value } => {
                setting_rows::write(&transaction, KEY_TERMINAL_WIDTH, &value.to_string())?;
            }
            SettingsChange::PanelWidth { panel, value } => match value {
                Some(width) => {
                    setting_rows::write(&transaction, panel_key(panel), &width.to_string())?;
                }
                None => setting_rows::delete(&transaction, panel_key(panel))?,
            },
            SettingsChange::PanelCollapsed { panel, collapsed } => {
                if collapsed {
                    setting_rows::write(&transaction, collapsed_key(panel), "true")?;
                } else {
                    setting_rows::delete(&transaction, collapsed_key(panel))?;
                }
            }
        }
        transaction.commit()?;
        Ok(())
    })?;
    load(database)
}

pub fn overview(app: &AppHandle, database: &Database) -> Result<SettingsOverview, CommandError> {
    let settings = load(database)?;
    let home = home_dir(app)?;
    let user_skill_count = skills::collect(&home, &[])
        .iter()
        .filter(|skill: &&skills::model::SkillInfo| {
            skill.kind == SkillKind::Skill && matches!(skill.origin, SkillOrigin::User)
        })
        .count();
    Ok(SettingsOverview {
        settings,
        user_skills_dir: skills::skills_dir(&home).to_string_lossy().into_owned(),
        user_skill_count: u32::try_from(user_skill_count).unwrap_or(u32::MAX),
        workspaces_dir: data_dir(app)?
            .join(WORKSPACES_DIR)
            .to_string_lossy()
            .into_owned(),
    })
}

/// Schalter „Gäste erlauben“ und Port der Fernsteuerung (ADR 059); ohne Eintrag aus und
/// `remote::server::DEFAULT_PORT`.
pub fn remote_server(database: &Database) -> Result<(bool, u16), CommandError> {
    let stored: HashMap<String, String> =
        database.with(|connection| setting_rows::read_all(connection))?;
    let enabled = stored
        .get(KEY_REMOTE_ENABLED)
        .and_then(|text: &String| text.parse::<bool>().ok())
        .unwrap_or(false);
    let port = stored
        .get(KEY_REMOTE_PORT)
        .and_then(|text: &String| text.parse::<u16>().ok())
        .filter(|port: &u16| *port != 0)
        .unwrap_or(DEFAULT_REMOTE_PORT);
    Ok((enabled, port))
}

pub fn set_remote_server(
    database: &Database,
    enabled: bool,
    port: u16,
) -> Result<(), CommandError> {
    if port == 0 {
        return Err(CommandError::Internal("Port außerhalb 1–65535".to_owned()));
    }
    database.with(|connection| {
        let transaction = connection.transaction()?;
        setting_rows::write(&transaction, KEY_REMOTE_ENABLED, &enabled.to_string())?;
        setting_rows::write(&transaction, KEY_REMOTE_PORT, &port.to_string())?;
        transaction.commit()?;
        Ok(())
    })
}

/// Die ID, unter der Gäste diesen Host kennen; beim ersten Aufruf erzeugt und dann behalten.
pub fn remote_host_id(database: &Database) -> Result<String, CommandError> {
    database.with(|connection| {
        let stored = setting_rows::read_all(connection)?;
        if let Some(id) = stored
            .get(KEY_REMOTE_HOST_ID)
            .filter(|id: &&String| !id.is_empty())
        {
            return Ok(id.clone());
        }
        let id = uuid::Uuid::new_v4().to_string();
        setting_rows::write(connection, KEY_REMOTE_HOST_ID, &id)?;
        Ok(id)
    })
}

/// Standard der Freigabeliste (ADR 073).
pub fn default_command_programs() -> Vec<String> {
    crate::implementation::command::DEFAULT_PROGRAMS
        .iter()
        .map(|name: &&str| (*name).to_owned())
        .collect()
}

/// Getrimmt, ohne Doppel; jedes Programm ein bloßer Name ohne Pfad, Leerraum und Anführungszeichen.
fn checked_programs(value: &[String]) -> Result<Vec<String>, CommandError> {
    let mut programs: Vec<String> = Vec::new();
    for name in value.iter().map(|name: &String| name.trim()) {
        if name.is_empty()
            || name.contains(['/', '\\', '"', '{', '}'])
            || name.contains(char::is_whitespace)
        {
            return Err(CommandError::Internal(format!(
                "„{name}“ ist kein Programmname: ein bloßer Name ohne Pfad."
            )));
        }
        if !programs.iter().any(|known: &String| known == name) {
            programs.push(name.to_owned());
        }
    }
    Ok(programs)
}

/// Jeder neue Eintrag ein absoluter, vorhandener Ordner; gespeichert wird der kanonische Pfad in der Form
/// von `display_path`, ohne Doppel. Mit genau diesem Text vergleicht `extern_files` (ADR 026). Ein Eintrag,
/// der genau so schon gespeichert ist, bleibt ohne neue Prüfung: Fehlt sein Ordner, sperrt er weder das
/// Entfernen noch das Eintragen anderer.
fn checked_folders(value: &[String], stored: &[String]) -> Result<Vec<String>, CommandError> {
    let mut folders: Vec<String> = Vec::new();
    for text in value.iter().map(|text: &String| text.trim()) {
        let canonical = if stored.iter().any(|known: &String| known == text) {
            text.to_owned()
        } else {
            let path = std::path::Path::new(text);
            let canonical = path
                .is_absolute()
                .then(|| std::fs::canonicalize(path).ok())
                .flatten()
                .filter(|canonical: &std::path::PathBuf| canonical.is_dir())
                .ok_or_else(|| {
                    CommandError::Internal(format!(
                        "„{text}“ ist kein vorhandener Ordner mit absolutem Pfad."
                    ))
                })?;
            // Unter Windows ohne `\\?\`: so steht der Ordner in der Zeile, im Tooltip und in der Anweisung.
            crate::filesystem::display_path(&canonical.to_string_lossy())
        };
        if !folders.contains(&canonical) {
            folders.push(canonical);
        }
    }
    Ok(folders)
}

/// Umzug beim Update auf Grenzen je Anbieter (ADR 083): Die bisherige Grenze „Gleichzeitige Agenten max.“
/// galt für Claude und wird zur Grenze von Claude. Einmal, gemerkt am Schlüssel von Claude; danach
/// ändern die beiden Grenzen sich unabhängig. Beim Start vor dem Laden der Sessions.
pub fn migrate_provider_limits(database: &Database) -> Result<(), CommandError> {
    let stored: HashMap<String, String> =
        database.with(|connection| setting_rows::read_all(connection))?;
    if stored.contains_key(KEY_MAX_AGENTS_CLAUDE) {
        return Ok(());
    }
    let old = stored.get(KEY_MAX_AGENTS).cloned().unwrap_or_else(|| {
        DEFAULT_SETTINGS
            .max_agents
            .map(|limit: u32| limit.to_string())
            .unwrap_or_default()
    });
    database.with(|connection| setting_rows::write(connection, KEY_MAX_AGENTS_CLAUDE, &old))
}

/// Gespeicherter Wert von „Gleichzeitige Agenten max.“: leer = unbegrenzt, ein unlesbarer Wert oder 0
/// = der Standard.
fn stored_max_agents(text: &str) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    text.parse::<u32>()
        .ok()
        .filter(|limit: &u32| *limit >= 1)
        .or(DEFAULT_SETTINGS.max_agents)
}

/// Gespeicherter Wert von „Stationen anhalten ab“: leer = aus, ein unlesbarer oder unzulässiger Wert =
/// der Standard.
fn stored_quota_hold_percent(text: &str) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    text.parse::<u32>()
        .ok()
        .filter(|percent: &u32| QUOTA_HOLD_RANGE.contains(percent))
        .or(DEFAULT_SETTINGS.quota_hold_percent)
}

/// Gespeicherter Wert von „Master zusammenfassen ab“: leer = aus, ein unlesbarer oder unzulässiger Wert
/// = der Standard.
fn stored_master_compact_tokens(text: &str) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    text.parse::<u32>()
        .ok()
        .filter(|tokens: &u32| MASTER_COMPACT_RANGE.contains(tokens))
        .or(DEFAULT_SETTINGS.master_compact_tokens)
}

/// Gespeicherter Wert von „Master warmhalten“: leer = aus, ein unlesbarer oder unzulässiger Wert = der
/// Standard.
fn stored_master_warm_hours(text: &str) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    text.parse::<u32>()
        .ok()
        .filter(|hours: &u32| MASTER_WARM_RANGE.contains(hours))
        .or(DEFAULT_SETTINGS.master_warm_hours)
}

/// Gespeicherte Zahl; unlesbar oder außerhalb der Grenzen gilt der Standard.
fn stored_in_range(
    stored: &HashMap<String, String>,
    key: &str,
    range: &std::ops::RangeInclusive<u32>,
    default: u32,
) -> u32 {
    stored
        .get(key)
        .and_then(|text: &String| text.trim().parse::<u32>().ok())
        .filter(|value: &u32| range.contains(value))
        .unwrap_or(default)
}

fn stored_or<T: DeserializeOwned>(stored: &HashMap<String, String>, key: &str, default: T) -> T {
    stored
        .get(key)
        .and_then(|text: &String| enum_from_text(text).ok())
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::model::{
        BuiltinSound, MasterQueue, NotePlacement, PanelId, ReaderPlacement, SettingsChange,
        SoundKindOverride, SoundSettings, WorktreeLocation,
    };
    use super::{KEY_WORKTREE_LOCATION, update};
    use super::{load, migrate_provider_limits};
    use crate::dashboard::model::DashboardTaskKind;
    use crate::db::Database;

    fn collapse(database: &Database, panel: PanelId, collapsed: bool) {
        update(
            database,
            SettingsChange::PanelCollapsed { panel, collapsed },
        )
        .expect("speichern");
    }

    fn sounds_with(kind: DashboardTaskKind, entry: SoundKindOverride) -> SoundSettings {
        SoundSettings {
            enabled: false,
            volume: 40,
            kinds: [(kind, entry)].into(),
        }
    }

    #[test]
    fn a_missing_sounds_key_loads_the_defaults() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let sounds = load(&database).expect("laden").sounds;
        assert!(sounds.enabled);
        assert_eq!(sounds.volume, 70);
        assert!(sounds.kinds.is_empty());
    }

    #[test]
    fn an_unreadable_sounds_value_loads_the_defaults() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        database
            .with(|connection| crate::db::settings::write(connection, "sounds", "{kaputt"))
            .expect("schreiben");
        assert_eq!(
            load(&database).expect("laden").sounds,
            SoundSettings::DEFAULT
        );
    }

    #[test]
    fn sounds_survive_a_reload() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let value = sounds_with(
            DashboardTaskKind::Error,
            SoundKindOverride {
                enabled: Some(true),
                sound: Some(BuiltinSound::Gong),
                volume: Some(30),
            },
        );
        let saved = update(
            &database,
            SettingsChange::Sounds {
                value: value.clone(),
            },
        )
        .expect("speichern");
        assert_eq!(saved.sounds, value);
        assert_eq!(load(&database).expect("laden").sounds, value);
    }

    #[test]
    fn a_volume_above_100_is_clamped_to_100() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let mut value = sounds_with(
            DashboardTaskKind::Ready,
            SoundKindOverride {
                volume: Some(200),
                ..SoundKindOverride::default()
            },
        );
        value.volume = 250;
        let saved = update(&database, SettingsChange::Sounds { value }).expect("speichern");
        assert_eq!(saved.sounds.volume, 100);
        assert_eq!(
            saved.sounds.kinds[&DashboardTaskKind::Ready].volume,
            Some(100)
        );
    }

    #[test]
    fn an_entry_without_a_set_field_is_dropped() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let value = sounds_with(DashboardTaskKind::Done, SoundKindOverride::default());
        let saved = update(&database, SettingsChange::Sounds { value }).expect("speichern");
        assert!(saved.sounds.kinds.is_empty());
        assert!(load(&database).expect("laden").sounds.kinds.is_empty());
    }

    #[test]
    fn the_note_appears_in_the_dock_by_default_and_the_placement_survives_reload() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        assert_eq!(
            load(&database).expect("laden").note_placement,
            NotePlacement::Dock
        );
        update(
            &database,
            SettingsChange::NotePlacement {
                value: NotePlacement::Tab,
            },
        )
        .expect("speichern");
        assert_eq!(
            load(&database).expect("laden").note_placement,
            NotePlacement::Tab
        );
    }

    #[test]
    fn the_reader_placement_survives_reload() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        assert_eq!(
            load(&database).expect("laden").dashboard_reader_placement,
            ReaderPlacement::Right
        );
        update(
            &database,
            SettingsChange::DashboardReaderPlacement {
                value: ReaderPlacement::Bottom,
            },
        )
        .expect("speichern");
        assert_eq!(
            load(&database).expect("laden").dashboard_reader_placement,
            ReaderPlacement::Bottom
        );
    }

    #[test]
    fn the_reader_height_is_stored_like_a_width() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let set = |value: Option<u32>| {
            update(
                &database,
                SettingsChange::PanelWidth {
                    panel: PanelId::DashboardReaderHeight,
                    value,
                },
            )
            .expect("speichern");
        };
        set(Some(280));
        assert_eq!(
            load(&database)
                .expect("laden")
                .panel_widths
                .dashboard_reader_height,
            Some(280)
        );
        set(None);
        assert_eq!(
            load(&database)
                .expect("laden")
                .panel_widths
                .dashboard_reader_height,
            None
        );
    }

    #[test]
    fn the_activity_settings_default_and_survive_reload() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let fresh = load(&database).expect("laden");
        assert_eq!(fresh.activity_placement, ReaderPlacement::Right);
        assert!(
            !fresh.activity_open,
            "der Bereich öffnet sich nie von selbst"
        );
        assert_eq!(fresh.panel_widths.activity_height, None);
        update(
            &database,
            SettingsChange::ActivityPlacement {
                value: ReaderPlacement::Bottom,
            },
        )
        .expect("speichern");
        update(&database, SettingsChange::ActivityOpen { value: true }).expect("speichern");
        let reloaded = load(&database).expect("laden");
        assert_eq!(reloaded.activity_placement, ReaderPlacement::Bottom);
        assert!(reloaded.activity_open);
        assert_eq!(
            reloaded.dashboard_reader_placement,
            ReaderPlacement::Right,
            "der Lesebereich des Dashboards bleibt unberührt"
        );
    }

    #[test]
    fn the_activity_height_is_stored_like_a_width() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let set = |value: Option<u32>| {
            update(
                &database,
                SettingsChange::PanelWidth {
                    panel: PanelId::ActivityHeight,
                    value,
                },
            )
            .expect("speichern");
        };
        set(Some(300));
        let widths = load(&database).expect("laden").panel_widths;
        assert_eq!(widths.activity_height, Some(300));
        assert_eq!(widths.dashboard_reader_height, None);
        set(None);
        assert_eq!(
            load(&database).expect("laden").panel_widths.activity_height,
            None
        );
    }

    #[test]
    fn the_activity_height_is_kept_between_120_and_10000() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let set = |value: u32| {
            update(
                &database,
                SettingsChange::PanelWidth {
                    panel: PanelId::ActivityHeight,
                    value: Some(value),
                },
            )
        };
        assert!(set(119).is_err());
        assert!(set(10001).is_err());
        for kept in [120, 10000] {
            set(kept).expect("speichern");
            assert_eq!(
                load(&database).expect("laden").panel_widths.activity_height,
                Some(kept)
            );
        }
    }

    #[test]
    fn the_activity_height_collapses_on_its_own_key() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        collapse(&database, PanelId::ActivityHeight, true);
        assert_eq!(
            load(&database).expect("laden").collapsed_panels,
            vec![PanelId::ActivityHeight]
        );
    }

    #[test]
    fn a_collapsed_panel_survives_reload() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        assert!(load(&database).expect("laden").collapsed_panels.is_empty());
        collapse(&database, PanelId::Sidebar, true);
        assert_eq!(
            load(&database).expect("laden").collapsed_panels,
            vec![PanelId::Sidebar]
        );
    }

    #[test]
    fn expanding_a_panel_deletes_its_key() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        collapse(&database, PanelId::Sidebar, true);
        collapse(&database, PanelId::Sidebar, false);
        assert!(load(&database).expect("laden").collapsed_panels.is_empty());
        let rows = database
            .with(|connection| crate::db::settings::read_all(connection))
            .expect("lesen");
        assert!(!rows.contains_key("panel_collapsed.sidebar"), "{rows:?}");
    }

    #[test]
    fn collapsed_panels_come_in_panel_id_order() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        collapse(&database, PanelId::FilesTree, true);
        collapse(&database, PanelId::Sidebar, true);
        assert_eq!(
            load(&database).expect("laden").collapsed_panels,
            vec![PanelId::Sidebar, PanelId::FilesTree]
        );
    }

    #[test]
    fn collapsing_keeps_the_dragged_width() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        update(
            &database,
            SettingsChange::PanelWidth {
                panel: PanelId::Sidebar,
                value: Some(300),
            },
        )
        .expect("speichern");
        collapse(&database, PanelId::Sidebar, true);
        assert_eq!(
            load(&database).expect("laden").panel_widths.sidebar,
            Some(300)
        );
        collapse(&database, PanelId::Sidebar, false);
        assert_eq!(
            load(&database).expect("laden").panel_widths.sidebar,
            Some(300)
        );
    }

    #[test]
    fn the_answer_model_setting_is_gone() {
        // Die Einordnung per Modell entfällt (ADR 077): weder Feld noch Änderung, und eine Zeile
        // `answer_model` aus einer alten Datenbank bleibt ohne Wirkung.
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        database
            .with(|connection| crate::db::settings::write(connection, "answer_model", "sonnet"))
            .expect("schreiben");
        let loaded = serde_json::to_value(load(&database).expect("laden")).expect("json");
        assert!(loaded.get("answerModel").is_none(), "{loaded}");
        let change: Result<SettingsChange, _> =
            serde_json::from_value(serde_json::json!({"kind": "answerModel", "value": null}));
        assert!(change.is_err(), "die Änderung gibt es nicht mehr");
    }

    #[test]
    fn a_stored_dashboard_choice_is_ignored() {
        // Die Wahl im Kopf des Dashboards entfällt (Postfach): weder Feld noch Änderung, und eine Zeile
        // `dashboard` aus einer alten Datenbank bleibt unberührt und ohne Wirkung.
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        database
            .with(|connection| {
                crate::db::settings::write(connection, "dashboard", r#"{"byGroup": true}"#)
            })
            .expect("schreiben");
        let loaded = serde_json::to_value(load(&database).expect("laden")).expect("json");
        assert!(loaded.get("dashboard").is_none(), "{loaded}");
        let change: Result<SettingsChange, _> =
            serde_json::from_value(serde_json::json!({"kind": "dashboard", "value": {}}));
        assert!(change.is_err(), "die Änderung gibt es nicht mehr");
        let kept = database
            .with(|connection| crate::db::settings::read_all(connection))
            .expect("lesen");
        assert_eq!(
            kept.get("dashboard").map(String::as_str),
            Some(r#"{"byGroup": true}"#)
        );
    }

    #[test]
    fn the_artifact_folders_take_only_absolute_existing_folders_in_canonical_form() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let folder = std::env::temp_dir().join(format!("verwalter-folders-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("Ordner");
        let set = |value: Vec<String>| update(&database, SettingsChange::ArtifactFolders { value });
        let text = folder.to_string_lossy().into_owned();
        let canonical = crate::filesystem::display_path(
            &std::fs::canonicalize(&folder)
                .expect("kanonisch")
                .to_string_lossy(),
        );
        set(vec![format!("{text}/."), text.clone()]).expect("speichern");
        assert_eq!(
            load(&database).expect("laden").artifact_folders,
            [canonical]
        );
        assert!(set(vec!["relativ/ordner".to_owned()]).is_err());
        assert!(set(vec![format!("{text}/fehlt")]).is_err());
        let file = folder.join("datei.txt");
        std::fs::write(&file, "x").expect("Datei");
        assert!(set(vec![file.to_string_lossy().into_owned()]).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn missing_stored_folders_do_not_lock_the_list_but_a_new_missing_folder_is_refused() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let root =
            std::env::temp_dir().join(format!("verwalter-folders-gone-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("Wurzel");
        // Gespeichert wird die Form von `display_path` (unter Windows ohne `\\?\`).
        let root = std::path::PathBuf::from(crate::filesystem::display_path(
            &std::fs::canonicalize(&root)
                .expect("kanonisch")
                .to_string_lossy(),
        ));
        let [vault, x1, x2, x3] = ["vault", "x1", "x2", "x3"].map(|name: &str| root.join(name));
        for folder in [&vault, &x1, &x2, &x3] {
            std::fs::create_dir_all(folder).expect("Ordner");
        }
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let set = |value: Vec<String>| update(&database, SettingsChange::ArtifactFolders { value });
        set(vec![text(&vault), text(&x1), text(&x2)]).expect("eintragen");
        std::fs::remove_dir(&x1).expect("x1 weg");
        std::fs::remove_dir(&x2).expect("x2 weg");
        set(vec![text(&vault), text(&x2)]).expect("x1 entfernen, obwohl x2 fehlt");
        set(vec![text(&vault), text(&x2), text(&x3)]).expect("x3 eintragen, obwohl x2 fehlt");
        let kept = [text(&vault), text(&x2), text(&x3)];
        assert_eq!(load(&database).expect("laden").artifact_folders, kept);
        assert!(set(vec![text(&vault), text(&x2), text(&x3), text(&x1)]).is_err());
        assert_eq!(load(&database).expect("laden").artifact_folders, kept);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_old_limit_becomes_the_claude_limit_once_and_the_two_limits_part_ways_afterwards() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        update(&database, SettingsChange::MaxAgents { value: Some(7) }).expect("speichern");
        migrate_provider_limits(&database).expect("Umzug");
        let loaded = load(&database).expect("laden");
        assert_eq!(loaded.max_agents_claude, Some(7));
        assert_eq!(loaded.max_agents_codex, None);
        // Danach hängt Claude nicht mehr an der allgemeinen Grenze, und ein zweiter Umzug lässt es.
        update(&database, SettingsChange::MaxAgents { value: Some(2) }).expect("speichern");
        migrate_provider_limits(&database).expect("zweiter Umzug");
        let loaded = load(&database).expect("laden");
        assert_eq!(loaded.max_agents, Some(2));
        assert_eq!(loaded.max_agents_claude, Some(7));
    }

    #[test]
    fn an_unlimited_old_limit_moves_over_as_unlimited() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        update(&database, SettingsChange::MaxAgents { value: None }).expect("speichern");
        migrate_provider_limits(&database).expect("Umzug");
        assert_eq!(load(&database).expect("laden").max_agents_claude, None);
    }

    #[test]
    fn a_limit_per_provider_of_zero_is_refused() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        assert!(
            update(
                &database,
                SettingsChange::MaxAgentsClaude { value: Some(0) }
            )
            .is_err()
        );
        assert!(update(&database, SettingsChange::MaxAgentsCodex { value: Some(0) }).is_err());
    }

    #[test]
    fn the_worktree_settings_default_and_check_their_ranges() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let loaded = load(&database).expect("laden");
        assert_eq!(
            (
                loaded.worktree_min_need_gb,
                loaded.worktree_warn_below_gb,
                loaded.worktree_check_minutes
            ),
            (10, 30, 5)
        );
        assert!(loaded.worktree_setup.is_empty());
        for refused in [
            SettingsChange::WorktreeMinNeedGb { value: 0 },
            SettingsChange::WorktreeMinNeedGb { value: 1001 },
            SettingsChange::WorktreeWarnBelowGb { value: 0 },
            SettingsChange::WorktreeWarnBelowGb { value: 10_001 },
            SettingsChange::WorktreeCheckMinutes { value: 0 },
            SettingsChange::WorktreeCheckMinutes { value: 61 },
        ] {
            assert!(update(&database, refused).is_err());
        }
        update(&database, SettingsChange::WorktreeMinNeedGb { value: 1000 }).expect("erlaubt");
        update(&database, SettingsChange::WorktreeWarnBelowGb { value: 1 }).expect("erlaubt");
        update(
            &database,
            SettingsChange::WorktreeCheckMinutes { value: 60 },
        )
        .expect("erlaubt");
        let loaded = load(&database).expect("laden");
        assert_eq!(
            (
                loaded.worktree_min_need_gb,
                loaded.worktree_warn_below_gb,
                loaded.worktree_check_minutes
            ),
            (1000, 1, 60)
        );
    }

    #[test]
    fn settings_without_worktree_location_read_in_repository() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        assert_eq!(
            load(&database).expect("laden").worktree_location,
            WorktreeLocation::InRepository,
            "ohne Zeile in der Datenbank, ohne Migration"
        );
        let beside = SettingsChange::WorktreeLocation {
            value: WorktreeLocation::BesideRepository,
        };
        assert_eq!(
            update(&database, beside)
                .expect("speichern")
                .worktree_location,
            WorktreeLocation::BesideRepository
        );
        assert_eq!(
            serde_json::to_string(&WorktreeLocation::BesideRepository).expect("Text"),
            "\"beside_repository\""
        );
        database
            .with(|connection| {
                connection.execute(
                    "UPDATE settings SET value = 'unbekannt' WHERE key = ?1",
                    [KEY_WORKTREE_LOCATION],
                )?;
                Ok(())
            })
            .expect("Wert verderben");
        assert_eq!(
            load(&database).expect("laden").worktree_location,
            WorktreeLocation::InRepository,
            "ein unlesbarer Wert gilt als Standard"
        );
    }

    #[test]
    fn a_setup_command_is_stored_per_repository_and_an_empty_one_deletes_the_entry() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let set = |repository: &str, command: Option<&str>| {
            update(
                &database,
                SettingsChange::WorktreeSetup {
                    repository: repository.to_owned(),
                    command: command.map(str::to_owned),
                },
            )
            .expect("speichern")
            .worktree_setup
        };
        set("/r/a", Some("pnpm install"));
        let both = set("/r/b", Some("  cargo fetch  "));
        assert_eq!(both["/r/a"], "pnpm install");
        assert_eq!(both["/r/b"], "cargo fetch", "getrimmt");
        assert_eq!(set("/r/a", Some("   ")).len(), 1, "leer löscht");
        assert!(set("/r/b", None).is_empty(), "None löscht");
        assert!(load(&database).expect("laden").worktree_setup.is_empty());
    }

    #[test]
    fn the_master_queue_defaults_to_first_keeps_outside_and_reads_an_unknown_value_as_first() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        assert_eq!(
            load(&database).expect("laden").master_queue,
            MasterQueue::First,
            "ohne Schlüssel gilt der Standard"
        );
        update(
            &database,
            SettingsChange::MasterQueue {
                value: MasterQueue::Outside,
            },
        )
        .expect("speichern");
        assert_eq!(
            load(&database).expect("laden").master_queue,
            MasterQueue::Outside
        );
        let stored = database
            .with(|connection| crate::db::settings::read_all(connection))
            .expect("lesen");
        assert_eq!(
            stored.get("master_queue").map(String::as_str),
            Some("outside")
        );
        database
            .with(|connection| crate::db::settings::write(connection, "master_queue", "fast"))
            .expect("schreiben");
        assert_eq!(
            load(&database).expect("laden").master_queue,
            MasterQueue::First,
            "ein unbekannter Wert lädt als Standard"
        );
    }
}
