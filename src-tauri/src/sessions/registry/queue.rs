//! Die globale Warteschlange in der Registry (ADR 068): belegte Plätze zählen, die Wartenden aus Plan,
//! Posteingang und pausierten Sessions sammeln und den Durchgang unter dem Tor laufen lassen. Das Tor
//! selbst ist rein (`implementation::slots`) und liegt in `Countdowns`, der Blattsperre.
//!
//! Sperren: Sessions werden einzeln und kurz gesperrt, nie zusammen mit dem Tor; gestartet wird erst
//! nach dem Freigeben des Tors, über den eigenen Weg des Wartenden.
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::thread;

use tauri::{AppHandle, Emitter, Manager};

use super::session_tools::{takes_oldest, takes_user_messages};
use super::{Session, SessionRegistry, now_ms};
use crate::db::session_inbox;
use crate::db::sprints as sprint_rows;
use crate::endpoints::model::EndpointChoice;
use crate::endpoints::{self, Provider};
use crate::implementation::model::ImplementationView;
use crate::implementation::slots::{
    self, AgentQueue, Claimed, ProviderGate, ProviderSlots, ProviderSlotsKind, QueueEntry,
    QueueKind, Start, Waiter, apply_queue, station_waiters,
};
use crate::implementation::{
    IS_CANCELLED, START_DELAY, announce, command_run, message, project_station, start,
};
use crate::projects::model::ProjectPriority;
use crate::sessions::auto_resume::RESUME_TEXT;
use crate::settings::{
    self,
    model::{MasterQueue, OperatingMode},
};
use crate::usage::{self, QUOTA_STALE, QuotaHold, RefreshInput, UsageService};

/// Die Liste der Wartenden oder die Zahl der belegten Plätze hat sich geändert; ohne Nutzlast.
pub const AGENT_QUEUE_CHANGED_EVENT: &str = "agent_queue://changed";

impl SessionRegistry {
    /// Sessions, die einen Platz belegen (Regel a; `SessionState::holds_slot`), jede kurz und einzeln
    /// gesperrt. Unter „Außerhalb der Warteschlange“ ohne die Master.
    pub(crate) fn busy_sessions(&self) -> Vec<String> {
        self.slot_holders().0
    }

    /// Die Sessions mit Platz und die Zahl der laufenden Master, die nicht zählen (nur `Outside`, sonst 0).
    /// Nie unter einer Sperre aufrufen.
    pub(super) fn slot_holders(&self) -> (Vec<String>, u32) {
        let sessions: Vec<Arc<Session>> = self.lock_sessions().values().cloned().collect();
        let holding: Vec<String> = sessions
            .iter()
            .filter(|session: &&Arc<Session>| session.lock().holds_slot())
            .map(|session: &Arc<Session>| session.id.clone())
            .collect();
        if self.master_queue() != MasterQueue::Outside {
            return (holding, 0);
        }
        let masters = self.master_sessions();
        let (outside, busy): (Vec<String>, Vec<String>) = holding
            .into_iter()
            .partition(|id: &String| masters.contains(id));
        (busy, u32::try_from(outside.len()).unwrap_or(u32::MAX))
    }

    /// „Master-Sessions“; eine unlesbare Einstellung gilt als Standard.
    fn master_queue(&self) -> MasterQueue {
        settings::load(&self.database).map_or(
            settings::DEFAULT_SETTINGS.master_queue,
            |loaded: settings::model::Settings| loaded.master_queue,
        )
    }

    /// Alle Master (ADR 068, Nachtrag „Master-Sessions“): der Master jeder Umsetzung, die nicht fertig und
    /// nicht abgebrochen ist (`finished_at` leer), und `sprint_masters` jedes laufenden Sprints, also Sprint-
    /// Master und Kind-Master gestarteter Sprint-Stationen, auch im Planungszug vor ihrer ersten Umsetzung.
    /// Nie unter einer Sperre aufrufen.
    pub fn master_sessions(&self) -> HashSet<String> {
        let mut masters: HashSet<String> = self
            .implementation_views()
            .unwrap_or_default()
            .into_iter()
            .filter(|view: &ImplementationView| view.finished_at.is_none())
            .filter_map(|view: ImplementationView| view.master_session_id)
            .collect();
        let sprints = self
            .database
            .with(|connection| sprint_rows::load_all(connection))
            .unwrap_or_default();
        for sprint in sprints {
            masters.extend(self.sprint_masters(&sprint.id));
        }
        masters
    }

    /// „Gleichzeitige Agenten max.“; eine unlesbare Einstellung gilt als Standard.
    fn max_agents(&self) -> Option<u32> {
        settings::load(&self.database).map_or(
            settings::DEFAULT_SETTINGS.max_agents,
            |loaded: settings::model::Settings| loaded.max_agents,
        )
    }

    /// Die Grenzen je Anbieter und wer zu welchem gehört (ADR 083): jede Session nach `provider_of`, jede
    /// wartende Station nach ihrer Session (Neustart) oder nach dem Anbieter einer neuen Session. Nie
    /// unter einer Sperre aufrufen; die Sessions sperrt es kurz und einzeln.
    pub(super) fn provider_gate(&self, waiters: &[Waiter]) -> ProviderGate {
        let loaded = settings::load(&self.database).unwrap_or(settings::DEFAULT_SETTINGS);
        let mut gate = ProviderGate {
            scarce: Some(Provider::Claude.key()),
            master_queue: loaded.master_queue,
            masters: self.master_sessions(),
            ..ProviderGate::default()
        };
        let mut limits = vec![
            (Provider::Claude.key(), loaded.max_agents_claude),
            (Provider::Codex.key(), loaded.max_agents_codex),
        ];
        limits.extend(
            endpoints::list(&self.database)
                .unwrap_or_default()
                .into_iter()
                .map(|endpoint| (endpoint.id, endpoint.max_agents)),
        );
        gate.limits = limits
            .into_iter()
            .filter_map(|(provider, limit): (String, Option<u32>)| Some((provider, limit?)))
            .collect();
        let sessions: Vec<Arc<Session>> = self.lock_sessions().values().cloned().collect();
        for session in &sessions {
            let endpoint = session.lock().endpoint.clone();
            gate.providers.insert(
                session.id.clone(),
                Provider::of(loaded.operating_mode, endpoint.as_ref()).key(),
            );
        }
        let new_session =
            Provider::of(loaded.operating_mode, loaded.default_endpoint.as_ref()).key();
        // Eine neue Station mit Endpunkt-Modell (Station oder Typ) belegt einen Platz ihres Endpunkts,
        // nicht den der Betriebsart (A11); die aufgelöste Wahl steht an `StationView.agent_endpoint`.
        let mut station_endpoints: Option<HashMap<String, EndpointChoice>> = None;
        for waiter in waiters
            .iter()
            .filter(|waiter: &&Waiter| waiter.start != Start::Session)
        {
            let own = waiter
                .entry
                .session_id
                .as_ref()
                .and_then(|session_id: &String| gate.providers.get(session_id))
                .filter(|_| waiter.start == Start::Restart)
                .cloned()
                .or_else(|| {
                    let station_id = waiter.entry.station_id.as_ref()?;
                    let choices = station_endpoints.get_or_insert_with(|| {
                        self.implementation_views()
                            .unwrap_or_default()
                            .into_iter()
                            .flat_map(|view| view.phases)
                            .flat_map(|phase| phase.stations)
                            .filter_map(|station| Some((station.id, station.agent_endpoint?)))
                            .collect()
                    });
                    let choice = choices.get(station_id)?;
                    Some(Provider::of(loaded.operating_mode, Some(choice)).key())
                });
            gate.providers.insert(
                waiter.key.clone(),
                own.unwrap_or_else(|| new_session.clone()),
            );
        }
        gate
    }

    /// Belegung je Anbieter für die Leiste (ADR 083); leer, solange es keinen Endpunkt gibt (A13).
    pub fn provider_slots(&self) -> Vec<ProviderSlots> {
        let loaded = settings::load(&self.database).unwrap_or(settings::DEFAULT_SETTINGS);
        let endpoints = endpoints::list(&self.database).unwrap_or_default();
        if endpoints.is_empty() {
            return Vec::new();
        }
        let gate = self.provider_gate(&[]);
        let busy = self.busy_sessions();
        let used = self.lock_countdowns().used_by_provider(&busy, &gate);
        let used_of = |key: &str| used.get(key).copied().unwrap_or(0);
        let mut rows: Vec<ProviderSlots> = Vec::new();
        for (provider, label, kind, limit, is_mode) in [
            (
                Provider::Claude,
                "Claude",
                ProviderSlotsKind::Claude,
                loaded.max_agents_claude,
                loaded.operating_mode == OperatingMode::Claude,
            ),
            (
                Provider::Codex,
                "Codex",
                ProviderSlotsKind::Codex,
                loaded.max_agents_codex,
                loaded.operating_mode == OperatingMode::Codex,
            ),
        ] {
            let key = provider.key();
            // Der Anbieter der anderen Betriebsart erscheint nur, solange bei ihm etwas läuft.
            if is_mode || used_of(&key) > 0 {
                rows.push(ProviderSlots {
                    used: used_of(&key),
                    id: key,
                    label: label.to_owned(),
                    kind,
                    limit,
                });
            }
        }
        rows.extend(endpoints.into_iter().map(|endpoint| ProviderSlots {
            used: used_of(&endpoint.id),
            id: endpoint.id,
            label: endpoint.name,
            kind: ProviderSlotsKind::Endpoint,
            limit: endpoint.max_agents,
        }));
        rows
    }

    /// Fälligkeiten (`auto_resume::due_at`) der Rücksetzzeiten aller Sessions, die am Kontingent
    /// pausieren, jede kurz und einzeln gesperrt (Taiga #227).
    fn quota_pause_due_ats(&self) -> Vec<f64> {
        let sessions: Vec<Arc<Session>> = self.lock_sessions().values().cloned().collect();
        sessions
            .iter()
            .filter_map(|session: &Arc<Session>| session.lock().quota_pause_due_at())
            .collect()
    }

    /// Der Halt bei knappem Kontingent jetzt: der spätere von `usage::hold_until` (Stand, Schwelle und
    /// Betriebsart) und `usage::pause_hold_until` (Rücksetzzeiten der Meldungen, `due_ats`; sie gelten
    /// auch ohne Stand). Eine unlesbare Einstellung gilt als Standard.
    fn quota_hold(&self, app: &AppHandle, due_ats: &[f64], now: f64) -> Option<QuotaHold> {
        let loaded = settings::load(&self.database).unwrap_or(settings::DEFAULT_SETTINGS);
        let by_stand = app.state::<UsageService>().status().snapshot.and_then(
            |snapshot: usage::model::UsageSnapshot| {
                usage::hold_until(
                    loaded.operating_mode,
                    &snapshot.limits,
                    loaded.quota_hold_percent,
                    now,
                )
            },
        );
        let by_pauses = usage::pause_hold_until(
            loaded.operating_mode,
            loaded.quota_hold_percent,
            due_ats,
            now,
        );
        usage::later_hold(by_stand, by_pauses)
    }

    /// Ruft den Stand ab, wenn `usage::refresh_due` es verlangt. Nie unter einer Sperre aufrufen.
    fn refresh_quota_if_due(
        &self,
        app: &AppHandle,
        station_waits: bool,
        station_claimed: bool,
        hold_reached: bool,
        now: f64,
    ) {
        // Spart das Lesen von Einstellung und Stand in jedem Durchgang ohne Station.
        if !(station_waits || station_claimed) {
            return;
        }
        let loaded = settings::load(&self.database).unwrap_or(settings::DEFAULT_SETTINGS);
        let usage = app.state::<UsageService>();
        let input = RefreshInput {
            station_waits,
            station_claimed,
            hold_reached,
            operating_mode: loaded.operating_mode,
            threshold: loaded.quota_hold_percent,
            fetched_at: usage
                .status()
                .snapshot
                .map(|snapshot: usage::model::UsageSnapshot| snapshot.fetched_at),
            started_recently: usage.started_within(QUOTA_STALE),
        };
        if usage::refresh_due(&input, now) {
            usage.refresh(app, false);
        }
    }

    /// Vom Reaper bei jedem Tick (Taiga-Story 130): Ist der Halt erreicht, folgt ein Durchgang. Wartet
    /// eine Station, hält es den Stand aktuell (`usage::refresh_due`).
    pub(crate) fn quota_tick(&self, app: &AppHandle) {
        let now = now_ms();
        let (reached, station_waits) = {
            let countdowns = self.lock_countdowns();
            let reached = countdowns.queue().quota_until.is_some()
                && countdowns
                    .quota_hold()
                    .is_some_and(|hold: &QuotaHold| hold.until_ms <= now);
            let station_waits = countdowns
                .queue()
                .entries
                .iter()
                .any(|entry: &QueueEntry| entry.kind == QueueKind::Station);
            (reached, station_waits)
        };
        if reached {
            schedule_pass(app);
        }
        self.refresh_quota_if_due(app, station_waits, false, reached, now);
    }

    /// Ab jetzt warten die bereiten Stationen dieser Umsetzung in der globalen Warteschlange.
    pub fn arm_implementation(&self, implementation_id: &str) {
        self.lock_countdowns().arm(implementation_id);
    }

    /// Die Session einer startenden Station ist gebunden (`slots::Countdowns::bind`).
    pub fn note_station_session(&self, station_id: &str, session_id: &str) {
        self.lock_countdowns().bind(station_id, session_id);
    }

    /// Ein Durchgang (Regel d): zählt, sammelt die Wartenden, beansprucht unter dem Tor höchstens die
    /// freien Plätze und startet jeden über seinen eigenen Weg: eine Station mit Countdown, ein Neustart
    /// und jede Session im eigenen Thread. Nie unter einer Sperre aufrufen. Gibt das Beanspruchte zurück.
    pub fn run_pass(&self, app: &AppHandle) -> Vec<Claimed> {
        // Wartet eine Station auf Platz oder einen Schreiber, sieht dieser Durchgang neu nach (ADR 093).
        self.recheck_station_waits();
        let previous: AgentQueue = self.lock_countdowns().queue().clone();
        let claimed: Vec<Claimed> = loop {
            let seen: u64 = self.lock_countdowns().releases();
            let limit = self.max_agents();
            // Eine Uhr je Durchgang: Zählen und Sammeln sehen dieselbe Fälligkeit.
            let now = now_ms();
            let (busy, masters_running) = self.slot_holders();
            let waiters = slots::without_held_resumes(self.waiters(now), &busy);
            let ends_at = now + START_DELAY.as_secs_f64() * 1000.0;
            let hold = self.quota_hold(app, &self.quota_pause_due_ats(), now);
            let mut gate = self.provider_gate(&waiters);
            gate.masters_running = masters_running;
            let mut countdowns = self.lock_countdowns();
            countdowns.set_quota_hold(hold);
            if let Some(claimed) =
                countdowns.pass_with(seen, limit, &gate, &busy, waiters, now, ends_at)
            {
                break claimed;
            }
        };
        let current: AgentQueue = self.lock_countdowns().queue().clone();
        // Bekommt eine Station einen Platz, soll der Stand für die nächste aktuell sein: Ein Fenster,
        // dessen Reset seit dem letzten Abruf verstrich, hält sonst nie (Taiga-Story 130).
        let station_claimed = claimed
            .iter()
            .any(|(waiter, _): &Claimed| waiter.start != Start::Session);
        self.refresh_quota_if_due(app, false, station_claimed, false, now_ms());
        // Befehls-Stationen, Stationen „Nachricht“ und Sprint-Stationen brauchen keinen Platz (ADR 073,
        // 084): Sie starten gleich, ohne das Tor. Nur scharfe Umsetzungen: Nach einem Neustart der App
        // startet keine von selbst, bevor ein Ereignis ihrer Umsetzung kommt (Critical Rule 4).
        let armed: HashSet<String> = self.lock_countdowns().armed();
        let views: Vec<ImplementationView> = self.implementation_views().unwrap_or_default();
        for view in &views {
            if armed.contains(&view.id) {
                command_run::start_due(app, view);
                message::start_due(app, view);
            }
        }
        project_station::start_due(app, &project_station::due_in_pass(self, &views, &armed));
        for (waiter, token) in &claimed {
            start_waiter(app, waiter, *token);
        }
        let touched: HashSet<&str> = previous
            .entries
            .iter()
            .chain(current.entries.iter())
            .chain(claimed.iter().map(|(waiter, _): &Claimed| &waiter.entry))
            .filter_map(|entry: &QueueEntry| entry.implementation_id.as_deref())
            .collect();
        for implementation_id in touched {
            if let Ok(view) = self.implementation_view(implementation_id) {
                announce(app, &view);
            }
        }
        if current != previous {
            let _ = app.emit(AGENT_QUEUE_CHANGED_EVENT, ());
        }
        self.announce_inbox_if_changed(app);
        claimed
    }

    /// `agent_queue`: die Wartenden des letzten Durchgangs, Grenze und belegte Plätze jetzt.
    pub fn agent_queue(&self) -> AgentQueue {
        let limit = self.max_agents();
        let (busy, masters) = self.slot_holders();
        let countdowns = self.lock_countdowns();
        AgentQueue {
            limit,
            used: u32::try_from(countdowns.used(&busy)).unwrap_or(u32::MAX),
            entries: countdowns.queue().entries.clone(),
            quota_until: countdowns.queue().quota_until.clone(),
            masters,
        }
    }

    /// Trägt die Plätze der globalen Warteschlange in die Ansicht ein.
    pub(super) fn apply_agent_queue(&self, view: &mut ImplementationView) {
        let queue: AgentQueue = self.lock_countdowns().queue().clone();
        apply_queue(view, &queue);
    }

    /// Das Tor für einen einzelnen Start einer Session (Zustellung, Fortsetzen, erste Nachricht einer
    /// geöffneten Session): `true` = beansprucht, nach dem Senden mit `release_session_slot` freigeben.
    pub(crate) fn claim_session_slot(&self, session_id: &str) -> bool {
        loop {
            let seen: u64 = self.lock_countdowns().releases();
            let limit = self.max_agents();
            let busy = self.busy_sessions();
            let mut gate = self.provider_gate(&[]);
            // `First`: Wer kein Master ist, überholt keinen wartenden Master, der den Platz bekäme. Ein
            // pausiertes Vorhaben und ein gesperrter Compact stehen nicht unter den Wartenden.
            if gate.master_queue == MasterQueue::First
                && !gate.masters.is_empty()
                && !gate.masters.contains(session_id)
            {
                gate.masters_waiting = self
                    .waiters(now_ms())
                    .into_iter()
                    .filter(|waiter: &Waiter| {
                        waiter.master && waiter.entry.priority != ProjectPriority::Paused
                    })
                    .map(|waiter: Waiter| waiter.key)
                    .collect();
            }
            if let Some(claimed) = self
                .lock_countdowns()
                .claim_session_with(seen, limit, &gate, &busy, session_id)
            {
                return claimed;
            }
        }
    }

    /// Steht das Vorhaben auf „pausiert“ (Taiga 288), oder ist der Sprint pausiert, der es angelegt hat
    /// (ADR 084)? Die einzige Abfrage dafür im Kern; ein unbekanntes Vorhaben gilt als nicht pausiert.
    /// Die eigene Stufe des Vorhabens bleibt dabei, wie sie ist. Nie unter einer Sperre aufrufen.
    pub fn project_is_paused(&self, project_id: &str) -> bool {
        let is_paused_itself = self
            .lock_projects()
            .get(project_id)
            .is_some_and(|project| project.priority == ProjectPriority::Paused);
        is_paused_itself
            || self
                .database
                .with(|connection| sprint_rows::project_sprint_paused(connection, project_id))
                .unwrap_or(false)
    }

    pub(crate) fn release_session_slot(&self, session_id: &str) {
        self.lock_countdowns().release_session(session_id);
    }

    /// Schickt den Fortsetz-Text, solange die Session noch mit scharfem Zeitgeber pausiert. Prüfen
    /// (unter der Sperre der Session) und Senden sind getrennt: Eine Nachricht des Users genau dazwischen
    /// ist akzeptiert, der Agent bekommt den Text dann zusätzlich. Die Prüfung muss vor `send` liegen,
    /// weil `send` eine beendete Session neu startet und dabei die Begründung löscht.
    pub(super) fn resume_claimed(&self, app: &AppHandle, session_id: &str) {
        let waits = self
            .get(session_id)
            .is_ok_and(|session: Arc<Session>| session.lock().waits_for_resume());
        if !waits {
            return;
        }
        // Station einer abgebrochenen Umsetzung (ADR 066): nichts schicken, der Schalter geht aus.
        match self.resume_is_cancelled(session_id) {
            Ok(false) => {}
            Ok(true) => {
                self.fail_auto_resume(app, session_id, IS_CANCELLED.to_owned());
                return;
            }
            Err(error) => {
                self.fail_auto_resume(app, session_id, error.to_string());
                return;
            }
        }
        // Angenommene Station (ADR 064): nichts schicken, der Schalter geht ohne Fehlerkarte aus.
        match self.resume_is_finished(session_id) {
            Ok(false) => {}
            Ok(true) => {
                // Ohne Pause oder Session gibt es nichts auszuschalten.
                let _ = self.set_auto_resume(app, session_id, false);
                return;
            }
            Err(error) => {
                self.fail_auto_resume(app, session_id, error.to_string());
                return;
            }
        }
        if let Err(error) = self.send_resume(app, session_id, RESUME_TEXT) {
            self.fail_auto_resume(app, session_id, error.to_string());
        }
    }

    /// Alle Wartenden: bereite Stationen markierter Umsetzungen, Stationen vor dem Neustart nach „Bei
    /// Fehler“, die wartenden eigenen Nachrichten einer ruhenden oder pausierten Session als ein Eintrag
    /// (`takes_user_messages`, Taiga-Story 190), sonst die älteste Nachricht jeder ruhenden Session (auch einer geöffneten, die noch nie lief)
    /// und fällige Fortsetzungen; dazu die pausierte Station ohne scharfen Zeitgeber, in deren Posteingang
    /// eine Nachricht ihres Masters seit Beginn der Pause liegt (`takes_oldest`). In der Reihenfolge des Sammelns; ordnen tut das Tor.
    pub(super) fn waiters(&self, now: f64) -> Vec<Waiter> {
        let mut priorities: HashMap<String, ProjectPriority> = self
            .lock_projects()
            .iter()
            .map(|(id, project)| (id.clone(), project.priority))
            .collect();
        // Ein Vorhaben eines pausierten Sprints wartet wie ein pausiertes (ADR 084); seine Stufe bleibt.
        for (project_id, priority) in &mut priorities {
            if *priority != ProjectPriority::Paused && self.project_is_paused(project_id) {
                *priority = ProjectPriority::Paused;
            }
        }
        // Ohne Vorhaben (Sprint, ADR 084) gilt die Stufe „normal“.
        let priority_of = |project_id: Option<&String>| {
            project_id
                .and_then(|project_id: &String| priorities.get(project_id))
                .copied()
                .unwrap_or_default()
        };
        let armed: HashSet<String> = self.lock_countdowns().armed();
        let mut waiters: Vec<Waiter> = Vec::new();
        for view in self.implementation_views().unwrap_or_default() {
            waiters.extend(station_waiters(
                &view,
                armed.contains(&view.id),
                priority_of(view.project_id.as_ref()),
            ));
        }
        // Vor den Session-Sperren: Die Master kommen aus der Datenbank.
        let masters = self.master_sessions();
        let with_messages: HashSet<String> = self
            .database
            .with(|connection| session_inbox::session_ids(connection))
            .unwrap_or_default()
            .into_iter()
            .collect();
        let sessions: Vec<Arc<Session>> = self.lock_sessions().values().cloned().collect();
        for session in sessions {
            let has_message = with_messages.contains(&session.id);
            // Vor der Session-Sperre: erst die Session kurz, dann die Datenbank.
            let master_waits = has_message && self.master_message_waits(&session);
            let (title, takes_user, takes_message, resume_due_at, compact_waits) = {
                let mut state = session.lock();
                (
                    state.name.clone(),
                    has_message
                        && !state.compact_locked()
                        && takes_user_messages(
                            state.status,
                            !state.pending.is_empty(),
                            state.holds_slot(),
                        ),
                    has_message
                        && !state.compact_locked()
                        && takes_oldest(
                            state.status,
                            state.rests(),
                            slots::waits_for_slot(state.status, has_message),
                            state.waits_for_resume(),
                            master_waits,
                        ),
                    state.resume_due_at().filter(|due_at: &f64| *due_at <= now),
                    state.compact_waiting_since(now),
                )
            };
            let is_master = masters.contains(&session.id);
            let entry = |kind: QueueKind, since_ms: f64| QueueEntry {
                position: 0,
                kind,
                project_id: session.project_id.clone(),
                sprint_id: session.sprint_id.clone(),
                session_id: Some(session.id.clone()),
                implementation_id: None,
                station_id: None,
                title: title.clone(),
                priority: priority_of(session.project_id.as_ref()),
                station_priority: 0,
                since_ms,
                from_user: false,
            };
            // Eigene Nachrichten (Taiga-Story 190) gehen vor den Nachrichten anderer Sessions an dieselbe
            // Session: Ein Eintrag je Session, die Freigabe schickt alle in ihrer Reihenfolge.
            let oldest_from_user = if takes_user {
                session
                    .database
                    .with(|connection| session_inbox::oldest_from_user(connection, &session.id))
                    .ok()
                    .flatten()
            } else {
                None
            };
            if let Some(row) = oldest_from_user {
                waiters.push(Waiter {
                    entry: QueueEntry {
                        from_user: true,
                        ..entry(QueueKind::Message, row.created_at)
                    },
                    key: session.id.clone(),
                    start: Start::Session,
                    master: is_master,
                });
            } else if takes_message {
                let oldest = session
                    .database
                    .with(|connection| session_inbox::oldest(connection, &session.id));
                if let Ok(Some(row)) = oldest {
                    waiters.push(Waiter {
                        entry: entry(QueueKind::Message, row.created_at),
                        key: session.id.clone(),
                        start: Start::Session,
                        master: is_master,
                    });
                }
            } else if let Some(due_at) = resume_due_at {
                waiters.push(Waiter {
                    entry: entry(QueueKind::Resume, due_at),
                    key: session.id.clone(),
                    start: Start::Session,
                    master: is_master,
                });
            } else if let Some(since) = compact_waits {
                // Der Compact nach der Meldung wartet wie ein Fortsetzen auf einen Platz (C9), seit der
                // Schritt fällig wurde. Er geht auch in einem pausierten Vorhaben durch (Taiga 288):
                // Sein Eintrag trägt dort die Stufe `Low`, das Tor hält nur `Paused`.
                let mut compact = entry(QueueKind::Resume, since);
                compact.priority = slots::compact_stage(compact.priority);
                waiters.push(Waiter {
                    entry: compact,
                    key: session.id.clone(),
                    start: Start::Session,
                    master: is_master,
                });
            }
        }
        waiters
    }
}

/// Startet einen beanspruchten Wartenden über seinen eigenen Weg; der Anspruch endet dort.
fn start_waiter(app: &AppHandle, waiter: &Waiter, token: u64) {
    let entry = &waiter.entry;
    match (waiter.start, &entry.implementation_id, &entry.session_id) {
        (Start::Countdown, Some(implementation_id), _) => {
            if let Err(error) = start::run_timer(app, implementation_id, &waiter.key, token) {
                eprintln!("Countdown der Station nicht gestartet: {error}");
            }
        }
        (Start::Restart, Some(implementation_id), _) => {
            let implementation_id = implementation_id.clone();
            let station_id = waiter.key.clone();
            spawn_start(app, waiter, move |thread_app: &AppHandle| {
                start::restart_station(thread_app, &implementation_id, &station_id);
            });
        }
        (Start::Session, _, Some(session_id)) => {
            let session_id = session_id.clone();
            let kind = entry.kind;
            let from_user = entry.from_user;
            spawn_start(app, waiter, move |thread_app: &AppHandle| {
                let registry = thread_app.state::<SessionRegistry>();
                if kind == QueueKind::Resume {
                    registry.resume_or_compact_claimed(thread_app, &session_id);
                } else if let Ok(session) = registry.get(&session_id)
                    && !(if from_user {
                        registry
                            .deliver_user_messages(thread_app, &session, false)
                            .is_ok()
                    } else {
                        registry.deliver_oldest(thread_app, &session)
                    })
                {
                    // Die Wartenden dahinter rücken jetzt nach (`slots::Countdowns::start_failed`).
                    registry.lock_countdowns().start_failed(&session_id);
                    schedule_pass(thread_app);
                    return;
                }
                registry.release_session_slot(&session_id);
            });
        }
        // Ohne Umsetzung oder Session gibt es keinen Weg: den Anspruch zurückgeben.
        (Start::Countdown, None, _) => {
            let _ = app
                .state::<SessionRegistry>()
                .take_countdown(&waiter.key, token);
        }
        (Start::Restart, None, _) => app.state::<SessionRegistry>().release_start(&waiter.key),
        (Start::Session, _, None) => app
            .state::<SessionRegistry>()
            .release_session_slot(&waiter.key),
    }
}

/// Ein Start, der einen Agenten anlegt oder neu startet, im eigenen Thread: Er darf den Durchgang (oft
/// ein Befehl oder der MCP-Thread) nicht aufhalten. Ohne Thread wird der Anspruch sofort frei.
fn spawn_start(app: &AppHandle, waiter: &Waiter, run: impl FnOnce(&AppHandle) + Send + 'static) {
    let thread_app = app.clone();
    let spawned = thread::Builder::new()
        .name("agent-queue-start".to_owned())
        .spawn(move || run(&thread_app));
    if let Err(error) = spawned {
        eprintln!("Start aus der Warteschlange nicht begonnen: {error}");
        let registry = app.state::<SessionRegistry>();
        match waiter.start {
            Start::Session => registry.release_session_slot(&waiter.key),
            Start::Countdown | Start::Restart => registry.release_start(&waiter.key),
        }
    }
}

/// Ein Durchgang im eigenen Thread, etwa nach dem Ende eines Zugs (`update`): Er nimmt seine Sperren
/// selbst.
pub fn schedule_pass(app: &AppHandle) {
    let thread_app = app.clone();
    let spawned = thread::Builder::new()
        .name("agent-queue".to_owned())
        .spawn(move || {
            thread_app.state::<SessionRegistry>().run_pass(&thread_app);
        });
    if let Err(error) = spawned {
        eprintln!("Durchgang der Warteschlange nicht gestartet: {error}");
    }
}
