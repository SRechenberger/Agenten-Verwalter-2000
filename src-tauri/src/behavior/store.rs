//! Verhalten und Datenbank (ADR 092): die vier Ebenen einer Session lesen, die Aufzeichnung des
//! Systemprompts führen und den Hinweis auf geänderte Regeln bilden. Ohne `Session` und ohne Tauri.
use chrono::{SecondsFormat, Utc};
use rusqlite::Connection;

use super::{
    Behavior, BehaviorOverrides, EffectiveBehavior, PromptHint, SystemPromptRecord, hint_text,
    origin, resolve,
};
use crate::agent_types::model::AgentType;
use crate::db::agent_types as agent_type_rows;
use crate::db::behavior as behavior_rows;
use crate::error::CommandError;
use crate::guide::prompt::PromptPart;
use crate::settings;

/// Was die vier Ebenen für eine Session ergeben, dazu der Name des Typs der Station.
pub struct Rules {
    pub effective: EffectiveBehavior,
    pub agent_type: Option<String>,
}

impl Rules {
    /// Die Herkunft des Teils „Verhalten“: die beteiligten Ebenen.
    pub fn origin(&self) -> String {
        origin(&self.effective.sources, self.agent_type.as_deref())
    }
}

pub fn timestamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Die Ebenen einer Session: global, ihr Vorhaben (nicht im Sprint), der Typ ihrer Station und sie
/// selbst. Ein Typ, den es nicht mehr gibt, überspringt seine Ebene.
pub fn rules(
    connection: &Connection,
    session_id: &str,
    project_id: Option<&str>,
) -> Result<Rules, CommandError> {
    let global = settings::load_behavior(connection)?;
    let project = match project_id {
        Some(project_id) => behavior_rows::project(connection, project_id)?,
        None => None,
    };
    let own = behavior_rows::session(connection, session_id)?;
    let agent_type: Option<AgentType> = match behavior_rows::station_agent(connection, session_id)?
    {
        Some(name) => agent_type_rows::list(connection)?
            .into_iter()
            .find(|found: &AgentType| found.name.eq_ignore_ascii_case(&name)),
        None => None,
    };
    let type_overrides: Option<BehaviorOverrides> =
        agent_type.as_ref().and_then(|found| found.behavior);
    Ok(Rules {
        effective: resolve(
            &global,
            project.as_ref(),
            type_overrides.as_ref(),
            own.as_ref(),
        ),
        agent_type: agent_type.map(|found: AgentType| found.name),
    })
}

/// Schreibt die Aufzeichnung des Starts (P12): die Teile des Systemprompts und die Regeln, die der
/// Agent damit kennt; die Hinweise beginnen von vorn.
pub fn record_start(
    connection: &Connection,
    session_id: &str,
    parts: Vec<PromptPart>,
    rules: &Behavior,
) -> Result<(), CommandError> {
    behavior_rows::set_record(
        connection,
        session_id,
        &SystemPromptRecord {
            started_at: timestamp(),
            parts,
            rules: *rules,
            hints: Vec::new(),
        },
    )
}

/// Der Hinweis, den die nächste Nachricht bekäme: der Unterschied zwischen den Regeln, die der Agent
/// kennt (Aufzeichnung des Starts samt den Hinweisen seither), und den wirksamen. `None` ohne
/// Unterschied oder ohne Aufzeichnung.
pub fn pending_hint(
    connection: &Connection,
    session_id: &str,
    now: &Behavior,
) -> Result<Option<String>, CommandError> {
    Ok(behavior_rows::record(connection, session_id)?
        .and_then(|record: SystemPromptRecord| hint_text(&record.rules, now)))
}

/// Die Regeln, die der Agent kennt: die der Aufzeichnung. `None` ohne Aufzeichnung.
pub fn known_rules(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<Behavior>, CommandError> {
    Ok(behavior_rows::record(connection, session_id)?
        .map(|record: SystemPromptRecord| record.rules))
}

/// Der Hinweis ging mit der Nachricht an den Agenten: Die Aufzeichnung kennt die neuen Regeln und
/// führt den Hinweis unter „Seit dem Start“.
pub fn record_hint(
    connection: &Connection,
    session_id: &str,
    hint: &str,
    now: &Behavior,
) -> Result<(), CommandError> {
    if let Some(mut record) = behavior_rows::record(connection, session_id)? {
        record.rules = *now;
        record.hints.push(PromptHint {
            at: timestamp(),
            text: hint.to_owned(),
        });
        behavior_rows::set_record(connection, session_id, &record)?;
    }
    Ok(())
}
