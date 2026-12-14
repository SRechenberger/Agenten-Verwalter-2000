//! Das Tor der globalen Warteschlange (ADR 068): Plätze zählen, Wartende ordnen und Plätze
//! beanspruchen. Rein, ohne Tauri-Typen; der Zustand liegt in `Countdowns`, der Blattsperre der
//! Registry, die nie zusammen mit einer Session-Sperre gehalten wird.
//!
//! Ein Platz ist belegt durch eine Session nach `holds_slot` (die Registry zählt sie, `busy`), einen
//! Countdown, einen Start einer Station und einen Anspruch einer Session (Zustellung, Fortsetzen).
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::model::{ImplementationView, PhaseView, StationView, station_label};
use super::{Countdowns, schedule, start};
use crate::projects::model::ProjectPriority;
use crate::sessions::model::SessionStatus;
use crate::settings::model::MasterQueue;
use crate::usage::QuotaHold;

// Ein Wartender, wie die Liste der Warteschlange ihn zeigt (ADR 068). `position` ist 1-basiert, 0 bei
// einem Wartenden eines pausierten Vorhabens (Taiga 288: er steht hinter allen und hat keinen Platz),
// `since_ms` der Zeitpunkt, seit dem er wartet (eine Nachricht: ihr Eingang; ein Fortsetzen: seit es
// fällig ist).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct QueueEntry {
    pub position: u32,
    #[ts(type = "\"station\" | \"message\" | \"resume\"")]
    pub kind: QueueKind,
    // Genau eines von `projectId` und `sprintId` ist gesetzt (ADR 084). Ein Wartender eines Sprints
    // steht wie einer eines eigenen, nie pausierten Vorhabens mit Stufe „normal“.
    pub project_id: Option<String>,
    pub sprint_id: Option<String>,
    pub session_id: Option<String>,
    pub implementation_id: Option<String>,
    pub station_id: Option<String>,
    pub title: String,
    pub priority: ProjectPriority,
    pub station_priority: i32,
    #[ts(type = "number")]
    pub since_ms: f64,
    /// Eine eigene Nachricht des Benutzers (Taiga-Story 190), keine Nachricht einer Session: Nur sie
    /// lässt sich mit „Jetzt senden“ freigeben, und `rank` rückt sie vor die Wartenden ihres Vorhabens.
    pub from_user: bool,
}

/// Art eines Wartenden; in den Bindings steht sie als Vereinigung der drei Texte an `QueueEntry`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueKind {
    Station,
    Message,
    Resume,
}

// Die Warteschlange über alle Vorhaben (`agent_queue`): Grenze (`None` = unbegrenzt), belegte Plätze
// und die Wartenden in der Reihenfolge, in der sie nachrücken. `quota_until`: ISO-Zeit des Halts bei
// knappem Kontingent, gesetzt, solange er gilt und mindestens eine Station deshalb wartet. `masters`:
// laufende Master, die unter „Außerhalb der Warteschlange“ nicht als belegt zählen (sonst 0).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentQueue {
    pub limit: Option<u32>,
    pub used: u32,
    pub entries: Vec<QueueEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub quota_until: Option<String>,
    #[serde(default)]
    pub masters: u32,
}

/// Eine Zeile der Belegung je Anbieter in der Leiste (ADR 083): Claude, Codex oder ein Endpunkt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSlots {
    /// `claude`, `codex` oder die Id des Endpunkts.
    pub id: String,
    pub label: String,
    #[ts(type = "\"claude\" | \"codex\" | \"endpoint\"")]
    pub kind: ProviderSlotsKind,
    pub limit: Option<u32>,
    pub used: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderSlotsKind {
    Claude,
    Codex,
    Endpoint,
}

/// Grenze je Anbieter für einen Durchgang (ADR 083, Grenzen und Session-Werkzeuge): Neben der allgemeinen
/// Grenze braucht ein Wartender einen freien Platz seines Anbieters. Ein Anbieter ist `claude`,
/// `codex` oder die Id des Endpunkts. Ein leeres Tor kennt keine Anbieter: nur die allgemeine Grenze, und
/// der Halt bei knappem Kontingent hält jede Station.
#[derive(Debug, Clone, Default)]
pub struct ProviderGate {
    /// Grenze je Anbieter; fehlt er, ist er unbegrenzt.
    pub limits: HashMap<String, u32>,
    /// Schlüssel einer Session, Station oder eines Wartenden (`Waiter::key`) → Anbieter.
    pub providers: HashMap<String, String>,
    /// Der Anbieter, dessen Kontingent knapp ist: Nur seine Stationen hält der Halt (A11).
    pub scarce: Option<String>,
    /// Die Master-Sessions (`SessionRegistry::master_sessions`) und wie sie zur Warteschlange stehen
    /// (ADR 068, Nachtrag „Master-Sessions“).
    pub master_queue: MasterQueue,
    pub masters: HashSet<String>,
    /// Nur `First`, nur für `claim_session_with`: Master, die warten und den Platz bekämen (nicht
    /// pausiert, nicht gesperrt). Eine Zustellung an einen Nicht-Master überholt sie nicht.
    pub masters_waiting: Vec<String>,
    /// Nur `Outside`: Zahl der laufenden Master, die nicht als belegt zählen, für die Anzeige.
    pub masters_running: u32,
}

impl ProviderGate {
    fn limit_of(&self, provider: &str) -> Option<u32> {
        self.limits.get(provider).copied()
    }

    /// Ein Master, der unter `Outside` ohne Platz und ohne Grenze startet.
    fn is_outside(&self, key: &str) -> bool {
        self.master_queue == MasterQueue::Outside && self.masters.contains(key)
    }
}

/// Wie ein Wartender startet, wenn er einen Platz bekommt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Countdown einer bereiten Station; der Platz ist die Station. Wartet wie `Restart` bei knappem
    /// Kontingent (`set_quota_hold`).
    Countdown,
    /// Neustart einer Station nach Fehler („Bei Fehler“); der Platz ist die Station.
    Restart,
    /// Nachricht aus dem Posteingang oder Fortsetzen nach Kontingent; der Platz ist die Session.
    Session,
}

/// Ein Wartender aus einer der drei Quellen (Plan, Posteingang, pausierte Sessions).
#[derive(Debug, Clone, PartialEq)]
pub struct Waiter {
    pub entry: QueueEntry,
    /// Was der Anspruch belegt: die Station (Countdown, Neustart) oder die Session.
    pub key: String,
    pub start: Start,
    /// Ein Wartender einer Master-Session (`SessionRegistry::master_sessions`): Nachricht, eigene
    /// Nachricht, Fortsetzen oder Compact. `rank` stellt ihn vor alle anderen (ADR 068, Nachtrag
    /// „Master-Sessions“). Eine Station ist nie Master.
    pub master: bool,
}

impl Waiter {
    /// Rückt in `rank` vor die übrigen Wartenden seines Vorhabens: eine eigene Nachricht des Benutzers
    /// (Taiga-Story 190).
    fn advances(&self) -> bool {
        self.entry.from_user
    }
}

/// Reihenfolge (Regel c): Zuerst alle Wartenden einer Master-Session (`Waiter::master`), über alle Stufen
/// und Vorhaben, untereinander nach Wartezeit (ADR 068, Nachtrag „Master-Sessions“). Für die übrigen
/// gilt: Stufe des Vorhabens (hoch vor normal vor niedrig), dann der Vorrang der Station (höher zuerst;
/// Nachrichten und Fortsetzen 0), dann wer früher wartet. Stabil: Gleiche behalten die Reihenfolge, in
/// der sie gesammelt wurden (nach dem App-Start die Planreihenfolge). Kein Altern. Bei gleicher Stufe und
/// gleichem Vorrang rückt ein Fortsetzen vor die erste Station (auch Neustart) seiner Gruppe und
/// überholt die Nachrichten dahinter, gleich wie lange sie warten (`advance_resumes`, Taiga #227): Eine
/// pausierte Session hielt früher ihren Platz und kam so vor jeder neuen Station wieder; jetzt hält sie
/// keinen. Sonst gilt die Wartezeit. Danach rückt jede eigene Nachricht des Benutzers
/// (`QueueEntry::from_user`, Taiga-Story 190; `Waiter::advances`) direkt vor den besten Wartenden, der in
/// ihrem Vorhaben vor ihr liegt und keine solche Nachricht ist; mehrere behalten ihre Reihenfolge. Die
/// Vorhaben behalten ihre Reihenfolge, gemessen an ihrem besten Wartenden: Die Nachricht nimmt den Platz
/// des besten Wartenden ihres Vorhabens ein, der keine eigene Nachricht ist, und überholt nie einen
/// Wartenden eines anderen Vorhabens, der vor diesem steht; die Wartenden dahinter, auch anderer
/// Vorhaben, rücken nach hinten. Setzt die Plätze 1-basiert.
pub fn rank(waiters: &mut Vec<Waiter>) {
    let (mut masters, mut others): (Vec<Waiter>, Vec<Waiter>) = std::mem::take(waiters)
        .into_iter()
        .partition(|waiter: &Waiter| waiter.master);
    masters.sort_by(|left: &Waiter, right: &Waiter| {
        left.entry.since_ms.total_cmp(&right.entry.since_ms)
    });
    others.sort_by(|left: &Waiter, right: &Waiter| {
        left.entry
            .priority
            .cmp(&right.entry.priority)
            .then(
                right
                    .entry
                    .station_priority
                    .cmp(&left.entry.station_priority),
            )
            .then(left.entry.since_ms.total_cmp(&right.entry.since_ms))
    });
    advance_resumes(&mut others);
    advance_own_messages(&mut others);
    waiters.extend(masters);
    waiters.extend(others);
    renumber(
        waiters
            .iter_mut()
            .map(|waiter: &mut Waiter| &mut waiter.entry),
    );
}

/// Rein: In jeder Gruppe gleicher Stufe und gleichen Vorrangs rücken die Fortsetzen direkt vor die erste
/// Station (Countdown oder Neustart) der Gruppe und behalten ihre Reihenfolge; alles andere bleibt, wo
/// es war. Die Wartenden sind schon nach Stufe, Vorrang und Wartezeit sortiert, die Gruppen also
/// zusammenhängend.
fn advance_resumes(waiters: &mut [Waiter]) {
    let mut start = 0;
    while start < waiters.len() {
        let group_of = |waiter: &Waiter| (waiter.entry.priority, waiter.entry.station_priority);
        let group = group_of(&waiters[start]);
        let len = waiters[start..]
            .iter()
            .take_while(|waiter: &&Waiter| group_of(waiter) == group)
            .count();
        let members = &mut waiters[start..start + len];
        if let Some(first_station) = members
            .iter()
            .position(|waiter: &Waiter| waiter.entry.kind == QueueKind::Station)
        {
            // Stabil: Fortsetzen (false) vor den übrigen (true) ab der ersten Station.
            members[first_station..]
                .sort_by_key(|waiter: &Waiter| waiter.entry.kind != QueueKind::Resume);
        }
        start += len;
    }
}

/// Rein: ordnet die schon nach Stufe, Vorrang und Wartezeit sortierten Wartenden um. Vor dem ersten
/// Wartenden eines Vorhabens, der keine eigene Nachricht ist, stehen danach alle eigenen Nachrichten
/// dieses Vorhabens in ihrer bisherigen Reihenfolge; die übrigen Wartenden behalten ihre Reihenfolge
/// zueinander (sie rücken nur nach hinten, wo Nachrichten vor sie treten).
fn advance_own_messages(waiters: &mut Vec<Waiter>) {
    if !waiters.iter().any(Waiter::advances) {
        return;
    }
    let mut slots: Vec<Option<Waiter>> = std::mem::take(waiters).into_iter().map(Some).collect();
    // Vorhaben oder Sprint: Wer zum selben gehört, rückt zusammen.
    let mut seen_projects: HashSet<(Option<String>, Option<String>)> = HashSet::new();
    for index in 0..slots.len() {
        let Some(current) = slots[index].as_ref() else {
            continue;
        };
        if current.advances() {
            waiters.extend(slots[index].take());
            continue;
        }
        let home = (
            current.entry.project_id.clone(),
            current.entry.sprint_id.clone(),
        );
        if seen_projects.insert(home.clone()) {
            for later in &mut slots[index + 1..] {
                if later.as_ref().is_some_and(|waiter: &Waiter| {
                    waiter.advances()
                        && waiter.entry.project_id == home.0
                        && waiter.entry.sprint_id == home.1
                }) {
                    waiters.extend(later.take());
                }
            }
        }
        waiters.extend(slots[index].take());
    }
}

/// Die Stufe, mit der der wartende Compact eines Vorhabens in die Warteschlange geht: Er geht auch in
/// einem pausierten Vorhaben durch (Taiga 288), das Tor hält nur `Paused`, ein Fortsetzen nach dem
/// Kontingent trägt sie darum unverändert.
pub fn compact_stage(priority: ProjectPriority) -> ProjectPriority {
    match priority {
        ProjectPriority::Paused => ProjectPriority::Low,
        other => other,
    }
}

fn renumber<'a>(entries: impl Iterator<Item = &'a mut QueueEntry>) {
    for (index, entry) in entries.enumerate() {
        entry.position = u32::try_from(index + 1).unwrap_or(u32::MAX);
    }
}

/// Belegt eine Session einen Platz (Regel a): Der Agent hat einen Zug; oder er hat abgegeben und wartet
/// auf einen Subagenten oder ein Skript, nach dem er von selbst weitermacht, ohne Tor. Eine pausierte
/// Session belegt nie einen Platz, ob ihr Zeitgeber scharf ist, der Haken noch entscheidet oder das
/// Fortsetzen fällig ist (Taiga #227): Sie wartet auf das Kontingent, nicht auf einen Platz, und ihr
/// fälliges Fortsetzen ist ein Wartender, bis das Tor ihm einen gibt. Eine Rückfrage, Fehler, Abbruch,
/// Ende und eine neue Session belegen ebenfalls keinen.
pub fn holds_slot(status: SessionStatus, awaits_background: bool) -> bool {
    match status {
        SessionStatus::Starting | SessionStatus::Running => true,
        SessionStatus::Completed => awaits_background,
        SessionStatus::Paused
        | SessionStatus::Waiting
        | SessionStatus::Error
        | SessionStatus::Cancelled
        | SessionStatus::New => false,
    }
}

/// Ein Fortsetzen wartet nur, solange seine Session keinen Platz belegt (Regel a). Zählen und Sammeln
/// eines Durchgangs nutzen dieselbe Uhr, sperren die Session aber je für sich; stünde sie trotzdem in
/// `busy` und unter den Wartenden, ginge ihr Fortsetzen ohne Platzprüfung durch `pass`.
pub fn without_held_resumes(waiters: Vec<Waiter>, busy: &[String]) -> Vec<Waiter> {
    waiters
        .into_iter()
        .filter(|waiter: &Waiter| {
            waiter.entry.kind != QueueKind::Resume || !busy.contains(&waiter.key)
        })
        .collect()
}

/// Wartet eine Session auf einen Platz, weil sie bei vollem Tor geöffnet wurde: neu, und ihre erste
/// Nachricht liegt im Posteingang. Die Session-Werkzeuge nennen sie und reihen Nachrichten an sie ein.
pub fn waits_for_slot(status: SessionStatus, has_waiting_message: bool) -> bool {
    status == SessionStatus::New && has_waiting_message
}

/// Ist bei `used` belegten Plätzen einer frei (Regel f: ohne Grenze immer).
pub fn has_room(limit: Option<u32>, used: usize) -> bool {
    limit.is_none_or(|limit: u32| used < usize::try_from(limit).unwrap_or(usize::MAX))
}

/// Was ein Durchgang beansprucht hat: der Wartende und die Marke seines Countdowns (sonst 0).
pub type Claimed = (Waiter, u64);

impl Countdowns {
    /// Belegte Plätze: Countdowns und Starts von Stationen, Ansprüche von Sessions und die Sessions
    /// aus `busy`, die keiner dieser Ansprüche schon zählt (eine gebundene Station, eine beanspruchte
    /// Session).
    pub fn used(&self, busy: &[String]) -> usize {
        self.occupants(busy).len()
    }

    /// Die Belegung je Anbieter nach demselben Zählen wie `used`; ein Platz ohne bekannten Anbieter fehlt.
    pub fn used_by_provider(&self, busy: &[String], gate: &ProviderGate) -> HashMap<String, u32> {
        let mut used: HashMap<String, u32> = HashMap::new();
        for occupant in self.occupants(busy) {
            if let Some(provider) = self.provider_of(occupant, gate) {
                *used.entry(provider.to_owned()).or_default() += 1;
            }
        }
        used
    }

    /// Der Anbieter eines Platzes: der beim Beanspruchen gemerkte, sonst der des Tors.
    fn provider_of<'a>(&'a self, key: &str, gate: &'a ProviderGate) -> Option<&'a str> {
        self.slot_providers
            .get(key)
            .or_else(|| gate.providers.get(key))
            .map(String::as_str)
    }

    /// Die belegten Plätze, einer je Eintrag (Station, Anspruch oder Session).
    fn occupants<'a>(&'a self, busy: &'a [String]) -> Vec<&'a str> {
        let stations: HashSet<&str> = self
            .running
            .keys()
            .chain(self.starting.iter())
            .map(String::as_str)
            .collect();
        let held: HashSet<&str> = self
            .claims
            .iter()
            .chain(self.bound.values())
            .map(String::as_str)
            .collect();
        let sessions: HashSet<&str> = busy
            .iter()
            .map(String::as_str)
            .filter(|id: &&str| !held.contains(id))
            .collect();
        stations
            .into_iter()
            .chain(self.claims.iter().map(String::as_str))
            .chain(sessions)
            .collect()
    }

    /// Der Durchgang unter dieser einen Sperre (Regel d, e): nur wenn seit `seen` (gelesen vor dem
    /// Zählen von `busy`) kein Anspruch frei wurde, sonst `None`, und der Aufrufer zählt neu. Ordnet
    /// `waiters` (`rank`), beansprucht der Reihe nach, solange Platz ist, und merkt sich die übrigen als
    /// Warteschlange. Ein Wartender, dessen Session schon zählt, braucht keinen weiteren Platz; ein
    /// fälliges Fortsetzen zählt nicht mehr (`holds_slot`) und braucht einen. Eine Station mit Countdown oder Start und eine
    /// beanspruchte Session sind nicht wartend. Gilt ein Halt (`set_quota_hold`), bekommt keine Station
    /// (Countdown, Neustart) einen Platz; sie wartet mit ihrem Rang, Sessions rücken an ihr vorbei.
    pub fn pass(
        &mut self,
        seen: u64,
        limit: Option<u32>,
        busy: &[String],
        waiters: Vec<Waiter>,
        now: f64,
        ends_at: f64,
    ) -> Option<Vec<Claimed>> {
        self.pass_with(
            seen,
            limit,
            &ProviderGate::default(),
            busy,
            waiters,
            now,
            ends_at,
        )
    }

    /// `pass` mit der Grenze je Anbieter: Ein Wartender, dessen Anbieter voll ist, wartet, ohne die
    /// Wartenden anderer Anbieter aufzuhalten; innerhalb eines Anbieters bleibt die Reihenfolge.
    #[allow(clippy::too_many_arguments)]
    pub fn pass_with(
        &mut self,
        seen: u64,
        limit: Option<u32>,
        gate: &ProviderGate,
        busy: &[String],
        mut waiters: Vec<Waiter>,
        now: f64,
        ends_at: f64,
    ) -> Option<Vec<Claimed>> {
        if self.releases != seen {
            return None;
        }
        let skipped: HashSet<String> = std::mem::take(&mut self.skipped);
        waiters.retain(|waiter: &Waiter| {
            !self.is_claimed(&waiter.key)
                && !skipped.contains(&waiter.key)
                && !(waiter.start == Start::Countdown && self.held.contains_key(&waiter.key))
        });
        let keys: HashSet<String> = waiters
            .iter()
            .map(|waiter: &Waiter| waiter.key.clone())
            .collect();
        self.waiting_since
            .retain(|key: &String, _| keys.contains(key));
        for waiter in &mut waiters {
            // Eine Nachricht wartet seit ihrem Eingang, ein Fortsetzen seit es fällig ist, eine
            // Station seit diesem Durchgang.
            if waiter.entry.kind == QueueKind::Station {
                waiter.entry.since_ms =
                    *self.waiting_since.entry(waiter.key.clone()).or_insert(now);
            }
        }
        rank(&mut waiters);
        let mut used = self.used(busy);
        let mut used_by: HashMap<String, u32> = self.used_by_provider(busy, gate);
        let mut claimed: Vec<Claimed> = Vec::new();
        let mut waiting: Vec<QueueEntry> = Vec::new();
        let mut paused: Vec<QueueEntry> = Vec::new();
        let mut quota_held = false;
        for waiter in waiters {
            // Vorhaben pausiert (Taiga 288): hält jeden Wartenden, alle `Start`-Arten, ohne Platz und
            // ohne jemanden aufzuhalten. Geht dem Halt des Kontingents vor. Den Compact nimmt
            // `waiters` aus (sein Eintrag trägt dort die Stufe `Low`).
            if waiter.entry.priority == ProjectPriority::Paused {
                paused.push(waiter.entry);
                continue;
            }
            // Ein Master unter `Outside` braucht keinen Platz und keine Grenze; sein Anspruch zählt nicht
            // (`outside_claims`), schützt ihn aber vor einem zweiten Start.
            if gate.is_outside(&waiter.key) {
                self.outside_claims.insert(waiter.key.clone());
                self.waiting_since.remove(&waiter.key);
                claimed.push((waiter, 0));
                continue;
            }
            let holds = busy.contains(&waiter.key);
            let provider: Option<String> = gate.providers.get(&waiter.key).cloned();
            // A11: Der Halt hält nur Stationen des Anbieters, dessen Kontingent knapp ist.
            let is_scarce = match (&gate.scarce, &provider) {
                (Some(scarce), Some(provider)) => scarce == provider,
                _ => true,
            };
            let station_held =
                self.quota_hold.is_some() && waiter.start != Start::Session && is_scarce;
            let provider_full = provider.as_ref().is_some_and(|provider: &String| {
                !has_room(
                    gate.limit_of(provider),
                    used_by.get(provider).copied().unwrap_or(0) as usize,
                )
            });
            if station_held || (!holds && (!has_room(limit, used) || provider_full)) {
                quota_held |= station_held;
                waiting.push(waiter.entry);
                continue;
            }
            let token = match waiter.start {
                Start::Countdown => self.begin(&waiter.key, ends_at),
                Start::Restart => {
                    self.starting.insert(waiter.key.clone());
                    if let Some(session_id) = &waiter.entry.session_id {
                        self.bound.insert(waiter.key.clone(), session_id.clone());
                    }
                    0
                }
                Start::Session => {
                    self.claims.insert(waiter.key.clone());
                    0
                }
            };
            if let Some(provider) = &provider {
                self.slot_providers
                    .insert(waiter.key.clone(), provider.clone());
                if !holds {
                    *used_by.entry(provider.clone()).or_default() += 1;
                }
            }
            if !holds {
                used += 1;
            }
            self.waiting_since.remove(&waiter.key);
            claimed.push((waiter, token));
        }
        renumber(waiting.iter_mut());
        // Gemerkt bleibt nur, was noch einen Platz belegt.
        let live: HashSet<String> = self
            .occupants(busy)
            .into_iter()
            .map(str::to_owned)
            .collect();
        self.slot_providers
            .retain(|key: &String, _| live.contains(key));
        // Die Gehaltenen stehen hinter allen anderen, ohne Platz (`position` 0).
        for entry in &mut paused {
            entry.position = 0;
        }
        waiting.extend(paused);
        self.queue = AgentQueue {
            limit,
            used: u32::try_from(used).unwrap_or(u32::MAX),
            entries: waiting,
            quota_until: self
                .quota_hold
                .as_ref()
                .filter(|_| quota_held)
                .map(|hold: &QuotaHold| hold.until.clone()),
            masters: gate.masters_running,
        };
        Some(claimed)
    }

    /// Das Tor für einen einzelnen Start einer Session außerhalb des Durchgangs (Zustellung,
    /// Fortsetzen, erste Nachricht): `None` wie bei `pass`; `Some(false)`, wenn kein Platz frei ist oder
    /// die Session schon beansprucht ist. Zählt `busy` die Session schon, braucht sie keinen Platz.
    pub fn claim_session(
        &mut self,
        seen: u64,
        limit: Option<u32>,
        busy: &[String],
        session_id: &str,
    ) -> Option<bool> {
        self.claim_session_with(seen, limit, &ProviderGate::default(), busy, session_id)
    }

    /// `claim_session` mit der Grenze je Anbieter der Session.
    pub fn claim_session_with(
        &mut self,
        seen: u64,
        limit: Option<u32>,
        gate: &ProviderGate,
        busy: &[String],
        session_id: &str,
    ) -> Option<bool> {
        if self.releases != seen {
            return None;
        }
        if self.claims.contains(session_id) || self.outside_claims.contains(session_id) {
            return Some(false);
        }
        // Ein Master unter `Outside` startet sofort, ohne Platz und ohne Grenze.
        if gate.is_outside(session_id) {
            self.outside_claims.insert(session_id.to_owned());
            return Some(true);
        }
        let provider: Option<&String> = gate.providers.get(session_id);
        if !busy.iter().any(|id: &String| id == session_id) {
            let used_by = self.used_by_provider(busy, gate);
            let has_provider_room = |provider: Option<&String>| {
                provider.is_none_or(|provider: &String| {
                    has_room(
                        gate.limit_of(provider),
                        used_by.get(provider).copied().unwrap_or(0) as usize,
                    )
                })
            };
            if !has_room(limit, self.used(busy)) || !has_provider_room(provider) {
                return Some(false);
            }
            // `First`: Ein wartender Master, der den Platz bekäme, geht vor; ein Master selbst
            // beansprucht wie bisher.
            if !gate.masters.contains(session_id)
                && gate.masters_waiting.iter().any(|master: &String| {
                    !busy.contains(master)
                        && !self.claims.contains(master)
                        && has_provider_room(gate.providers.get(master))
                })
            {
                return Some(false);
            }
        }
        if let Some(provider) = provider {
            self.slot_providers
                .insert(session_id.to_owned(), provider.clone());
        }
        self.claims.insert(session_id.to_owned());
        Some(true)
    }

    /// Gibt den Anspruch einer Session frei, nach dem Senden oder sofort bei einem Fehler. Ab dann
    /// zählt die Session nach ihrem Status.
    pub fn release_session(&mut self, session_id: &str) {
        if self.claims.remove(session_id) | self.outside_claims.remove(session_id) {
            self.releases += 1;
        }
    }

    /// Der Start einer beanspruchten Session scheiterte, ihre Nachricht bleibt: Der Anspruch wird frei,
    /// und der nächste Durchgang überspringt sie, damit die Wartenden dahinter nachrücken; erst ein
    /// späterer versucht sie wieder. So hängt die Warteschlange nicht an ihr, und ein Fehlschlag löst
    /// höchstens einen Durchgang aus.
    pub fn start_failed(&mut self, session_id: &str) {
        self.skipped.insert(session_id.to_owned());
        self.release_session(session_id);
    }

    /// Die Session einer startenden Station ist gebunden: Bis `release_start` zählt der Start, nicht
    /// die Session.
    pub fn bind(&mut self, station_id: &str, session_id: &str) {
        if self.starting.contains(station_id) {
            self.bound
                .insert(station_id.to_owned(), session_id.to_owned());
        }
    }

    /// Ab jetzt zählen bereite Stationen dieser Umsetzung als Wartende (ADR 068). Nach einem App-Neustart
    /// ist keine Umsetzung so markiert: Ihre Stationen starten erst nach einem Ereignis in ihr
    /// (Critical Rule 4). Ein per „Abbrechen“ angehaltener Countdown (`hold`) wartet ab hier wieder.
    pub fn arm(&mut self, implementation_id: &str) {
        self.armed.insert(implementation_id.to_owned());
        self.held
            .retain(|_, held_in: &mut String| held_in != implementation_id);
    }

    /// „Abbrechen“ am Countdown: Er endet, und die Station bleibt bereit, ohne zu warten, bis ein
    /// Ereignis ihrer Umsetzung sie wieder einreiht (`arm`), wie vor der globalen Warteschlange. Sonst
    /// begänne der nächste Durchgang irgendwo in der App den Countdown neu. `true`, wenn einer lief.
    pub fn hold(&mut self, implementation_id: &str, station_id: &str) -> bool {
        self.held
            .insert(station_id.to_owned(), implementation_id.to_owned());
        self.cancel(station_id)
    }

    pub fn armed(&self) -> HashSet<String> {
        self.armed.clone()
    }

    /// Die Warteschlange des letzten Durchgangs.
    pub fn queue(&self) -> &AgentQueue {
        &self.queue
    }

    /// Halt bei knappem Kontingent für die folgenden Durchgänge (`usage::hold_until`); `None` hebt ihn
    /// auf. Er hält nur zurück, er startet und beendet nichts.
    pub fn set_quota_hold(&mut self, hold: Option<QuotaHold>) {
        self.quota_hold = hold;
    }

    pub fn quota_hold(&self) -> Option<&QuotaHold> {
        self.quota_hold.as_ref()
    }

    fn is_claimed(&self, key: &str) -> bool {
        self.running.contains_key(key)
            || self.starting.contains(key)
            || self.claims.contains(key)
            || self.outside_claims.contains(key)
    }
}

/// Trägt die Plätze der globalen Warteschlange in die Ansicht einer Umsetzung ein: je Station ihren
/// Platz (1-basiert über die ganze App), `queued` = wartende Stationen dieser Umsetzung.
pub fn apply_queue(view: &mut ImplementationView, queue: &AgentQueue) {
    let mut queued: u32 = 0;
    for station in view
        .phases
        .iter_mut()
        .flat_map(|phase| phase.stations.iter_mut())
    {
        station.queue_position = queue
            .entries
            .iter()
            .find(|entry: &&QueueEntry| entry.station_id.as_deref() == Some(station.id.as_str()))
            .map(|entry: &QueueEntry| entry.position);
        queued += u32::from(station.queue_position.is_some());
    }
    view.queued = queued;
}

/// Die Stationen einer Umsetzung, die warten: vor dem Neustart nach „Bei Fehler“ (Fehler in diesem
/// Lauf der App) und, nur wenn die Umsetzung markiert ist und läuft, die bereiten mit „Automatisch
/// starten“ in Vorrang- und Planreihenfolge. Abgebrochen oder mit offener Anfrage wartet nichts.
pub fn station_waiters(
    view: &ImplementationView,
    is_armed: bool,
    priority: ProjectPriority,
) -> Vec<Waiter> {
    let mut waiters: Vec<Waiter> = Vec::new();
    if start::is_held(view).is_some() {
        return waiters;
    }
    let waiter = |_: &PhaseView, station: &StationView, start: Start| Waiter {
        entry: QueueEntry {
            position: 0,
            kind: QueueKind::Station,
            project_id: view.project_id.clone(),
            sprint_id: view.sprint_id.clone(),
            session_id: station.session_id.clone(),
            implementation_id: Some(view.id.clone()),
            station_id: Some(station.id.clone()),
            title: format!(
                "{} · {}",
                view.name,
                station_label(&station.plan_id, &station.stage)
            ),
            priority,
            station_priority: station.priority,
            since_ms: 0.0,
            from_user: false,
        },
        key: station.id.clone(),
        start,
        master: false,
    };
    for phase in &view.phases {
        for station in phase.stations.iter().filter(|station| station.restarting) {
            waiters.push(waiter(phase, station, Start::Restart));
        }
    }
    if is_armed && !view.stop_after_current && view.finished_at.is_none() {
        for (phase, station) in schedule::due_for_countdown(&view.phases) {
            waiters.push(waiter(phase, station, Start::Countdown));
        }
    }
    waiters
}
