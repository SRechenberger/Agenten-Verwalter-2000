use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::agents::event::{Effort, Mode, ModelId};
use crate::behavior::Behavior;
use crate::dashboard::model::DashboardTaskKind;
use crate::endpoints::model::EndpointChoice;
use crate::session_tools::model::SelfRelease;

/// `System` folgt der Windows-Einstellung für hell oder dunkel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ColorScheme {
    Dark,
    Light,
    System,
}

/// Wo das Terminal-Dock sitzt (ADR 055): unter der Hauptfläche oder als Spalte rechts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum TerminalPlacement {
    Bottom,
    Right,
}

/// Wo ein neuer Worktree des Vorhabens liegt (ADR 093): unter `<Repository>/.worktrees/<Branch>` oder
/// neben dem Repository als `<Repository>-wt-<Branch>`. Bestehende Worktrees bleiben, wo sie sind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeLocation {
    #[default]
    InRepository,
    BesideRepository,
}

// Wie ein Master (einer laufenden Umsetzung oder eines laufenden Sprints) zur globalen Warteschlange
// steht (ADR 068, Nachtrag „Master-Sessions“): `First` = er bekommt den nächsten freien Platz vor allen
// anderen, `Outside` = er braucht keinen Platz und belegt keinen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum MasterQueue {
    #[default]
    First,
    Outside,
}

/// Wo die Notiz des Vorhabens erscheint (ADR 087): im Terminal-Dock oder als Reiter oben.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum NotePlacement {
    Dock,
    Tab,
}

/// Eine der zehn Leisten, deren Größe die Oberfläche verschieben lässt (ADR 056): acht seitliche
/// mit Breite, dazu `DashboardReaderHeight` und `ActivityHeight` mit einer Höhe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PanelId {
    /// Seitenleiste mit den Vorhaben.
    Sidebar,
    /// Dateibaum der Ansicht „Dateien“.
    FilesTree,
    /// Liste der Artefakte.
    ArtifactsList,
    /// Hintergrund-Leiste.
    Background,
    /// Kategorien-Leiste der Einstellungen.
    SettingsNav,
    /// Ordnerspalte des Dashboards.
    DashboardFolders,
    /// Lesebereich des Dashboards.
    DashboardReader,
    /// Zeitleiste der Umsetzung.
    ImplementationTimeline,
    /// Höhe des Lesebereichs des Dashboards, wenn er unter dem Postfach steht.
    DashboardReaderHeight,
    /// Höhe des Bereichs „Aktivität“, wenn er unter dem Chat steht.
    ActivityHeight,
}

/// Gezogene Breite je Leiste in Pixeln; `None` = Standardbreite der Oberfläche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PanelWidths {
    pub sidebar: Option<u32>,
    pub files_tree: Option<u32>,
    pub artifacts_list: Option<u32>,
    pub background: Option<u32>,
    pub settings_nav: Option<u32>,
    pub dashboard_folders: Option<u32>,
    pub dashboard_reader: Option<u32>,
    pub implementation_timeline: Option<u32>,
    pub dashboard_reader_height: Option<u32>,
    pub activity_height: Option<u32>,
}

/// Wo der Lesebereich des Dashboards steht (ADR 056): rechts neben dem Postfach oder darunter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ReaderPlacement {
    Right,
    Bottom,
}

/// Woher die Modellanfragen der Sessions ohne Endpunkt kommen, dazu Hilfsaufrufe und Kontingent
/// (ADR 083, A1 und A3). `Claude` startet die Claude-Kommandozeile, `Codex` (ADR 031) den Übersetzer des
/// Verwalters vor `codex app-server`. Eine Session mit Endpunkt läuft in beiden auf dem eigenen Agenten;
/// die früheren Betriebsarten Autark und Claude Code + LM Studio gehen im Endpunkt „LM Studio“ auf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum OperatingMode {
    Claude,
    Codex,
}

// Die fünf eingebauten Töne des Tonsignals (ADR 088); die WAV-Dateien liegen unter `src-tauri/sounds/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum BuiltinSound {
    Bell,
    Drop,
    Knock,
    Chirp,
    Gong,
}

// Abweichung einer Art vom Standard (ADR 088); je Feld `None` = Standard der Art. `sound: None` heißt ab
// Taiga 368 „wie Klangthema“.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SoundKindOverride {
    pub enabled: Option<bool>,
    pub sound: Option<BuiltinSound>,
    pub volume: Option<u8>,
}

// Das Tonsignal bei einer neuen Dashboard-Karte (ADR 088, Taiga 367): `volume` ist die Gesamtlautstärke
// 0 bis 100, `kinds` hält nur Arten mit Abweichung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SoundSettings {
    pub enabled: bool,
    pub volume: u8,
    pub kinds: BTreeMap<DashboardTaskKind, SoundKindOverride>,
}

impl SoundSettings {
    /// Standard: Töne an, Gesamtlautstärke 70, keine Abweichung.
    pub const DEFAULT: SoundSettings = SoundSettings {
        enabled: true,
        volume: 70,
        kinds: BTreeMap::new(),
    };

    /// Klemmt jede Lautstärke auf 0 bis 100 und lässt Einträge ohne gesetztes Feld weg.
    pub fn normalized(mut self) -> SoundSettings {
        self.volume = self.volume.min(100);
        self.kinds.retain(|_, entry: &mut SoundKindOverride| {
            entry.volume = entry.volume.map(|volume: u8| volume.min(100));
            *entry != SoundKindOverride::default()
        });
        self
    }
}

/// Werte, die für die ganze App gelten. Modell und Denkaufwand gelten für jede neue Session, der
/// Modus für die erste Session eines neuen Vorhabens (weitere Sessions erben ihn).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub color_scheme: ColorScheme,
    pub default_model: ModelId,
    pub default_effort: Effort,
    pub default_mode: Mode,
    pub operating_mode: OperatingMode,
    /// Endpunkt-Modell, das eine neue Session übernimmt (ADR 083, A1); `None` = Claude oder Codex nach
    /// der Betriebsart.
    pub default_endpoint: Option<EndpointChoice>,
    /// Modell für neue Sessions in der Betriebsart Codex; `None` = Standardmodell von Codex.
    pub default_codex_model: Option<String>,
    /// Ordner mit den Originalen von Skills, Befehlen, Ausgabestilen und `CLAUDE.md`, mit dem die
    /// Umgebung abgeglichen wird (ADR 038); `None`, solange keiner gewählt ist.
    pub master_dir: Option<String>,
    /// Ob der Verlauf Angaben ohne Fundstelle unterstreicht (ADR 036); der Core ermittelt sie immer.
    pub mark_unsourced: bool,
    // ID des aktiven Themes (ADR 086); `None` = die Farben der App. Eine ID, die fehlt oder zu einer
    // anderen Art gehört, liest `load` als `None`.
    pub skin_style: Option<String>,
    // ID des aktiven Klangthemas (ADR 089); `None` = die eingebauten Töne. Wie `skin_style`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub skin_sound: Option<String>,
    /// Selbstfreigabe, die ein neues Vorhaben übernimmt; bestehende bleiben unverändert.
    pub default_self_release: SelfRelease,
    // „Automatisch fortsetzen“, das eine neue Umsetzung übernimmt; bestehende bleiben unverändert
    // (ADR 064).
    pub default_auto_resume: bool,
    // „Gleichzeitige Agenten max.“ (ADR 068): so viele Agenten startet der Verwalter höchstens von
    // selbst; `None` = unbegrenzt, sonst mindestens 1.
    pub max_agents: Option<u32>,
    // Grenzen je Anbieter neben `max_agents` (ADR 083, Taiga 200): so viele Agenten startet der Verwalter
    // höchstens von selbst auf Claude oder auf Codex; `None` = unbegrenzt, sonst mindestens 1. Die
    // Grenze eines Endpunkts steht an `Endpoint.max_agents`.
    pub max_agents_claude: Option<u32>,
    pub max_agents_codex: Option<u32>,
    // „Stationen anhalten ab … %“ (ADR 068, Taiga-Story 130): erreicht das 5-Stunden- oder das
    // Wochenfenster diesen Anteil, startet der Verwalter keine Station von selbst; `None` = aus, sonst
    // 1 bis 100. Gilt nur in der Betriebsart Claude.
    pub quota_hold_percent: Option<u32>,
    // „Master-Sessions“ (ADR 068, Nachtrag): Vorrang vor allen oder außerhalb der Warteschlange.
    pub master_queue: MasterQueue,
    // „Master zusammenfassen ab … Tokens“ (ADR 070): eine ruhende Master-Session über dieser Grenze
    // bekommt `/compact`; `None` = aus. Gilt für die ganze App.
    pub master_compact_tokens: Option<u32>,
    // „Master warmhalten bis … Stunden Ruhe“ (ADR 082, Taiga 142): so lange nach dem letzten eigenen Zug
    // hält der Verwalter den Prompt-Cache eines ruhenden Masters mit einem Ping warm; `None` = aus.
    pub master_warm_hours: Option<u32>,
    // Einrichtungsbefehl je Repository (ADR 093): Schlüssel ist `repositories.path`, Wert der Befehl, der
    // nach dem Anlegen eines Worktrees in dessen Ordner läuft; Standard leer.
    pub worktree_setup: BTreeMap<String, String>,
    // „Mindestbedarf je Worktree“ in GB zu 10⁹ Byte (ADR 093): 1 bis 1000, Standard 10.
    pub worktree_min_need_gb: u32,
    // „Warnschwelle“ in GB frei (ADR 093): 1 bis 10000, Standard 30.
    pub worktree_warn_below_gb: u32,
    // „Prüftakt“ des freien Platzes in Minuten (ADR 093): 1 bis 60, Standard 5.
    pub worktree_check_minutes: u32,
    // „Ablage der Worktrees“ (ADR 093): wo ein neuer Worktree liegt; Standard im Repository.
    pub worktree_location: WorktreeLocation,
    // Freigabeliste der Befehls-Stationen (ADR 073): nur diese Programme führt der Verwalter aus, als
    // bloße Namen ohne Pfad; Standard `gh` und `glab`.
    pub command_programs: Vec<String>,
    // App-weite Ordner, aus denen ein Agent mit `artifact_show` Dateien zeigen darf (ADR 026, Taiga 139):
    // absolute, vorhandene Ordner in kanonischer Schreibweise; Standard leer.
    pub artifact_folders: Vec<String>,
    pub terminal_placement: TerminalPlacement,
    // Wo die Notiz des Vorhabens erscheint (ADR 087); Standard im Dock.
    pub note_placement: NotePlacement,
    /// Gezogene Höhe des Terminal-Docks in Pixeln.
    pub terminal_height: u32,
    /// Gezogene Breite des Terminal-Docks in Pixeln.
    pub terminal_width: u32,
    /// Breite je Leiste in Pixeln; `None` = Standardbreite der Oberfläche (ADR 056).
    pub panel_widths: PanelWidths,
    /// Leisten, die der Benutzer eingeklappt oder minimiert hat (ADR 056).
    pub collapsed_panels: Vec<PanelId>,
    /// Wo der Lesebereich des Dashboards steht (ADR 056).
    pub dashboard_reader_placement: ReaderPlacement,
    /// Wo der Bereich „Aktivität“ steht: rechts neben dem Chat oder darunter (ADR 085).
    pub activity_placement: ReaderPlacement,
    /// Der Bereich „Aktivität“ ist offen; er öffnet sich nie von selbst (ADR 085).
    pub activity_open: bool,
    // Tonsignal bei neuen Karten (ADR 088); gilt je Gerät.
    pub sounds: SoundSettings,
    // Ergänzungen des Nutzers zur Anleitung für Agenten (ADR 092): Schlüssel `kern` oder die Id eines
    // Themas, Wert der Text (höchstens 8000 Zeichen, nie leer).
    pub guide_addenda: BTreeMap<String, String>,
    // Verhalten der Agenten auf der Ebene global (ADR 092); die engeren Ebenen überschreiben es je Feld.
    pub behavior: Behavior,
}

/// Was die Einstellungsseite zeigt: die Werte und die Ordner, die sie nur anzeigt.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SettingsOverview {
    pub settings: Settings,
    /// Absolut: `<Benutzerordner>\.claude\skills`.
    pub user_skills_dir: String,
    /// Skills des Benutzers ohne Befehle.
    pub user_skill_count: u32,
    /// Absolut: `<Benutzerordner>\.verwalter\workspaces`.
    pub workspaces_dir: String,
}

/// Eine Änderung aus der Einstellungsseite. Modus und Denkaufwand ändern sich gemeinsam, weil sie
/// im selben Menü stehen.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SettingsChange {
    ColorScheme {
        value: ColorScheme,
    },
    DefaultModel {
        value: ModelId,
    },
    DefaultMode {
        mode: Mode,
        effort: Effort,
    },
    OperatingMode {
        value: OperatingMode,
    },
    /// `None` = neue Sessions folgen der Betriebsart; sonst ein ausgewähltes Modell mit Werkzeugen.
    DefaultEndpoint {
        value: Option<EndpointChoice>,
    },
    /// `None` setzt zurück auf das Standardmodell von Codex.
    DefaultCodexModel {
        value: Option<String>,
    },
    /// `None` oder ein leerer Text entfernt den Master-Ordner.
    MasterDir {
        value: Option<String>,
    },
    MarkUnsourced {
        value: bool,
    },
    // `None` oder ein leerer Text schaltet das Theme ab.
    SkinStyle {
        value: Option<String>,
    },
    // `None` oder ein leerer Text schaltet das Klangthema ab (Standard).
    SkinSound {
        value: Option<String>,
    },
    DefaultSelfRelease {
        value: SelfRelease,
    },
    DefaultAutoResume {
        value: bool,
    },
    // `None` = aus; sonst 50 000 bis 2 000 000 (ADR 070).
    MasterCompactTokens {
        value: Option<u32>,
    },
    // `None` = aus; sonst 1 bis 24 (ADR 082).
    MasterWarmHours {
        value: Option<u32>,
    },
    // `None` oder ein leerer Befehl löscht den Eintrag des Repositorys (ADR 093).
    WorktreeSetup {
        repository: String,
        command: Option<String>,
    },
    // 1 bis 1000 (ADR 093).
    WorktreeMinNeedGb {
        value: u32,
    },
    // 1 bis 10000 (ADR 093).
    WorktreeWarnBelowGb {
        value: u32,
    },
    // 1 bis 60 (ADR 093).
    WorktreeCheckMinutes {
        value: u32,
    },
    WorktreeLocation {
        value: WorktreeLocation,
    },
    // `None` = unbegrenzt (ADR 068).
    MaxAgents {
        value: Option<u32>,
    },
    // `None` = unbegrenzt (ADR 083).
    MaxAgentsClaude {
        value: Option<u32>,
    },
    // `None` = unbegrenzt (ADR 083).
    MaxAgentsCodex {
        value: Option<u32>,
    },
    // `None` = aus; sonst 1 bis 100 (ADR 068).
    QuotaHoldPercent {
        value: Option<u32>,
    },
    // Master-Sessions in der Warteschlange (ADR 068, Nachtrag).
    MasterQueue {
        value: MasterQueue,
    },
    /// Die Freigabeliste der Befehls-Stationen (ADR 073), ersetzt die ganze Liste.
    CommandPrograms {
        value: Vec<String>,
    },
    /// Die Ordner für Artefakte (ADR 026), ersetzt die ganze Liste.
    ArtifactFolders {
        value: Vec<String>,
    },
    TerminalPlacement {
        value: TerminalPlacement,
    },
    NotePlacement {
        value: NotePlacement,
    },
    TerminalHeight {
        value: u32,
    },
    TerminalWidth {
        value: u32,
    },
    /// `None` löscht die gemerkte Breite und stellt die Standardbreite wieder her.
    PanelWidth {
        panel: PanelId,
        value: Option<u32>,
    },
    DashboardReaderPlacement {
        value: ReaderPlacement,
    },
    ActivityPlacement {
        value: ReaderPlacement,
    },
    ActivityOpen {
        value: bool,
    },
    /// `collapsed: false` löscht den Schlüssel; die gezogene Breite bleibt unberührt.
    PanelCollapsed {
        panel: PanelId,
        collapsed: bool,
    },
    // Ersetzt den ganzen Wert (ADR 088); der Kern klemmt die Lautstärken und lässt leere Einträge weg.
    Sounds {
        value: SoundSettings,
    },
    // Setzt die Ergänzung zu `topic` (`kern` oder die Id eines Themas); ein leerer Text (nach `trim`)
    // entfernt sie (ADR 092).
    GuideAddendum {
        topic: String,
        text: String,
    },
    // Ersetzt das ganze Verhalten auf der Ebene global (ADR 092).
    Behavior {
        value: Behavior,
    },
}
