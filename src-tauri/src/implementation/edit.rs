//! Plan-Änderung als Delta (ADR 061, Werkzeuge): `implementation_edit` legt sie als Vorschlag ab
//! (Karte „Plan ändern?“), der Befehl `implementation_edit_plan` wendet sie für den Benutzer direkt an.
//! Beide gehen durch `edited_plan`: Delta → neuer Plan, geprüft. Gestartete und fertige Stationen und
//! ihre Kanten ändern sich nie; `remove` löscht eine nicht begonnene Station und verwirft eine gescheiterte
//! (Taiga 426).
use std::collections::HashSet;

use tauri::{AppHandle, Manager};

use super::changes::describe;
use super::model::{
    ChangeSummary, ChangeView, ImplementationView, KIND_PROJECT, PendingChange, PhaseMark,
    PhaseView, PlanEdit, ProjectInput, StationAddition, StationInput, StationKind, StationPatch,
    StationState, StationView, check_agent, refuse_taken_aliases, stations_in, validate_in,
    validate_station,
};
use super::{
    announce, assigned_text, lane_keys, message, now_ms, number_stations, phase_rows, rename_after,
    replans_after_plan_change, schedule, start, station_row, used_ids,
};
use crate::agent_types::model::AgentType;
use crate::db::implementations::{
    ChangeRow, CommandRow, MessageRow, PhaseRow, ProjectStationRow, StationRow,
};
use crate::error::CommandError;
use crate::sessions::registry::SessionRegistry;

const EMPTY_EDIT: &str = "Die Änderung ist leer: nenne lanes, add, change oder remove.";
const IS_FINISHED: &str = "Die Umsetzung ist fertig; es gibt nichts mehr zu ändern.";
pub const BEGUN_MEANWHILE: &str =
    "Eine Station hat inzwischen begonnen; die Änderung ist nicht übernommen.";

/// Was ein Delta an den gespeicherten Zeilen ändert. `phases` sind die neuen Lanes (Positionen ab 0,
/// der Speicher setzt sie hinter die bestehenden), `inserted` alle neuen Stationen, `updated` die
/// geänderten als ganze Zeile, `removed` und `removed_phases` die `id` der entfernten Stationen und der
/// Lanes, die danach leer sind. `discarded` sind die `id` der verworfenen Stationen: Ihre Zeilen bleiben, der
/// Speicher setzt `discarded_at` auf `discarded_at` (in `plan` steht es schon). `named` nennt die neuen
/// Stationen für den Planer (`assigned_text`).
#[derive(Debug, Clone)]
pub struct EditedPlan {
    pub phases: Vec<PhaseRow>,
    pub inserted: Vec<StationRow>,
    pub named: String,
    pub updated: Vec<StationRow>,
    pub removed: Vec<String>,
    pub discarded: Vec<String>,
    pub discarded_at: f64,
    pub removed_phases: Vec<String>,
    pub summary: ChangeSummary,
    /// Alle Stationen danach, für Prüfungen über den ganzen Plan (ein Schreiber je Worktree, ADR 093).
    pub plan: Vec<StationRow>,
}

/// Delta → neuer Plan, geprüft. `phases` und `rows` sind der heutige Stand (Ansicht und gespeicherte
/// Zeilen), `types` die Agententypen für das Feld `agent`. Der Fehler ist ein Satz mit dem Feld; der
/// Zyklussatz nennt die Stationen. Ohne übernommene Änderungen; mit ihnen `edited_plan_after`.
pub fn edited_plan(
    implementation_id: &str,
    phases: &[PhaseView],
    rows: &[StationRow],
    edit: &PlanEdit,
    types: &[AgentType],
) -> Result<EditedPlan, String> {
    edited_plan_after(implementation_id, phases, rows, &[], edit, types)
}

/// Wie `edited_plan`; `changes` sind die übernommenen Änderungen. Neue Stationen bekommen ihre
/// Kennung `<Lane>-<n>` gegen diesen Stand (ADR 061, Nachtrag 2026-11-22): Auch die Nummern, die eine
/// Änderung entfernt hat, kommen nicht wieder.
pub fn edited_plan_after(
    implementation_id: &str,
    phases: &[PhaseView],
    rows: &[StationRow],
    changes: &[ChangeView],
    edit: &PlanEdit,
    types: &[AgentType],
) -> Result<EditedPlan, String> {
    if edit.is_empty() {
        return Err(EMPTY_EDIT.to_owned());
    }
    let existing: Vec<&str> = rows
        .iter()
        .map(|row: &StationRow| row.plan_id.as_str())
        .collect();
    refuse_taken_aliases(&edit.new_stations(), &existing)?;
    let used = used_ids(existing.iter().copied(), changes);
    let mut plan: Vec<StationRow> = rows.to_vec();
    let mut summary = ChangeSummary::default();
    let mut touched: HashSet<String> = HashSet::new();
    let mut removed: Vec<String> = Vec::new();
    let mut discarded: Vec<String> = Vec::new();
    let mut discarded_now: Vec<(usize, String)> = Vec::new();
    let discarded_at = now_ms();
    for (index, plan_id) in edit.remove.iter().enumerate() {
        let field = format!("remove[{index}]");
        let plan_id = plan_id.trim();
        let position = position_of(&plan, &field, plan_id)?;
        if is_begun(&plan[position]) {
            // Ein früherer Eintrag derselben Änderung hat sie schon verworfen; die Ansicht kennt den Stand davor.
            if plan[position].discarded_at.is_some() {
                return Err(format!("{field}: Station „{plan_id}“ ist schon verworfen."));
            }
            // Eine begonnene Station verwirft der Master nur, wenn sie gescheitert ist.
            let station = phases
                .iter()
                .flat_map(|phase: &PhaseView| phase.stations.iter())
                .find(|station: &&StationView| station.plan_id == plan_id);
            refuse_undiscardable(&field, plan_id, station)?;
            let reason = station.and_then(|station: &StationView| station.start_error.as_deref());
            summary.discarded.push(match reason {
                Some(reason) => format!("{plan_id} (Fehler: {reason})"),
                None => format!("{plan_id} (Fehler)"),
            });
            plan[position].discarded_at = Some(discarded_at);
            discarded.push(plan[position].id.clone());
            discarded_now.push((index, plan_id.to_owned()));
            continue;
        }
        let gone = plan.remove(position);
        // Die Nachfolger erben die Vorgänger: Die Kette bleibt geschlossen.
        for row in plan
            .iter_mut()
            .filter(|row: &&mut StationRow| !is_begun(row) && row.after.contains(&gone.plan_id))
        {
            row.after = inherited(&row.after, &gone);
            touched.insert(row.id.clone());
        }
        summary.removed.push(gone.plan_id.clone());
        removed.push(gone.id);
    }
    for (index, patch) in edit.change.iter().enumerate() {
        let field = format!("change[{index}]");
        let position = waiting_station(&plan, &format!("{field}.id"), patch.id.trim())?;
        patch_row(&mut plan[position], &field, patch, types)?;
        touched.insert(plan[position].id.clone());
        summary.changed.push(plan[position].plan_id.clone());
    }
    let mut inserted: Vec<StationRow> = Vec::new();
    let add_keys: Vec<&str> = edit
        .add
        .iter()
        .map(|addition: &StationAddition| addition.lane.trim())
        .collect();
    let mut add_ids = schedule::next_ids(&add_keys, &as_strs(&used)).into_iter();
    for (index, addition) in edit.add.iter().enumerate() {
        let add_id = add_ids.next().unwrap_or_default();
        let field = format!("add[{index}]");
        checked_station(&field, &addition.station, types)?;
        let key = addition.lane.trim();
        let Some(phase) = phases.iter().find(|phase: &&PhaseView| phase.key == key) else {
            return Err(format!("{field}.lane: Lane „{key}“ gibt es nicht."));
        };
        let position = plan
            .iter()
            .filter(|row: &&StationRow| row.phase_id == phase.id)
            .map(|row: &StationRow| row.position + 1)
            .max()
            .unwrap_or(0);
        // Ohne Alias gleich die Kennung, die die Station bekommt: Sie steht so in Fehlersätzen.
        let plan_id = match addition.station.id.as_deref() {
            Some(id) => id.trim().to_owned(),
            None => add_id,
        };
        let row = station_row(&phase.id, position, plan_id, &addition.station);
        plan.push(row.clone());
        inserted.push(row);
    }
    validate_in("lanes", &edit.lanes)?;
    for (index, lane) in edit.lanes.iter().enumerate() {
        let key = lane.key.trim();
        if phases.iter().any(|phase: &PhaseView| phase.key == key) {
            return Err(format!("lanes[{index}].key: Lane „{key}“ gibt es schon."));
        }
    }
    for (field, station) in stations_in("lanes", &edit.lanes) {
        if let Some(agent) = station.agent.as_deref() {
            check_agent(&field, agent, types)?;
        }
    }
    let (mut new_phases, lane_rows) = phase_rows(implementation_id, &edit.lanes, 0);
    plan.extend(lane_rows.iter().cloned());
    inserted.extend(lane_rows);
    let edges: Vec<(&str, &[String])> = plan
        .iter()
        .map(|row: &StationRow| (row.plan_id.as_str(), row.after.as_slice()))
        .collect();
    schedule::check_plan(&edges)?;
    // Vor der Nummerierung: Eine neue Station heißt in den Sätzen so, wie der Aufruf sie nennt.
    refuse_waiting_on_discarded(&plan, &discarded_now)?;
    let lanes = lane_keys(
        phases
            .iter()
            .map(|phase: &PhaseView| (phase.id.as_str(), phase.key.as_str()))
            .chain(
                new_phases
                    .iter()
                    .map(|phase: &PhaseRow| (phase.id.as_str(), phase.key.as_str())),
            ),
    );
    let renames = number_stations(&mut inserted, &lanes, &used, &[]);
    // Eine geänderte Station kann in `after` den Alias einer neuen nennen.
    rename_after(&mut plan, &renames);
    message::check_recipients(&plan)?;
    let named = assigned_text(renames.iter().zip(&inserted).map(
        |((alias, id), station): (&(String, String), &StationRow)| {
            (alias.as_str(), id.as_str(), station.stage.as_str())
        },
    ));
    summary.added.extend(
        inserted
            .iter()
            .take(edit.add.len())
            .map(|station: &StationRow| station.plan_id.clone()),
    );
    for phase in &mut new_phases {
        phase.mark = Some(PhaseMark::New);
        summary.added.push(phase.key.clone());
    }
    let removed_phases: Vec<String> = phases
        .iter()
        .filter(|phase: &&PhaseView| {
            !phase.stations.is_empty()
                && !plan.iter().any(|row: &StationRow| row.phase_id == phase.id)
        })
        .map(|phase: &PhaseView| phase.id.clone())
        .collect();
    let updated: Vec<StationRow> = plan
        .iter()
        .filter(|row: &&StationRow| touched.contains(&row.id))
        .cloned()
        .collect();
    Ok(EditedPlan {
        phases: new_phases,
        inserted,
        named,
        updated,
        removed,
        discarded,
        discarded_at,
        removed_phases,
        summary,
        plan,
    })
}

fn is_begun(row: &StationRow) -> bool {
    row.session_id.is_some() || row.started_at.is_some() || row.completed_at.is_some()
}

/// Index der Station mit dieser Plan-Kennung.
fn position_of(plan: &[StationRow], field: &str, plan_id: &str) -> Result<usize, String> {
    plan.iter()
        .position(|row: &StationRow| row.plan_id == plan_id)
        .ok_or_else(|| format!("{field}: Unbekannte Kennung „{plan_id}“."))
}

/// Index der Station mit dieser Plan-Kennung, solange sie weder eine Session hat noch fertig ist.
fn waiting_station(plan: &[StationRow], field: &str, plan_id: &str) -> Result<usize, String> {
    let position = position_of(plan, field, plan_id)?;
    if is_begun(&plan[position]) {
        return Err(format!(
            "{field}: Station „{plan_id}“ hat schon begonnen; sie und ihre Kanten bleiben, wie sie sind."
        ));
    }
    Ok(position)
}

/// Lehnt eine begonnene Station ab, die nicht gescheitert ist (Fehler ohne anstehenden Neustart): Verwerfen
/// geht nur bei ihr. Der Satz nennt, in welchem Zustand sie steht.
fn refuse_undiscardable(
    field: &str,
    plan_id: &str,
    station: Option<&StationView>,
) -> Result<(), String> {
    let reason = match station {
        Some(station) if station.state == StationState::Discarded => {
            return Err(format!("{field}: Station „{plan_id}“ ist schon verworfen."));
        }
        Some(station) if station.state == StationState::Done => "ist fertig",
        Some(station) if station.state == StationState::Reported || station.report.is_some() => {
            "ist gemeldet"
        }
        Some(station) if station.state == StationState::Error && station.restarting => {
            "wartet auf ihren Neustart „Bei Fehler“"
        }
        Some(station) if station.state == StationState::Error => return Ok(()),
        _ => "läuft",
    };
    Err(format!(
        "{field}: Station „{plan_id}“ {reason} und lässt sich nicht verwerfen; verwerfen lassen sich nur gescheiterte Stationen."
    ))
}

/// Nach dem ganzen Delta darf keine nicht begonnene Station auf eine verworfene warten, ob sie in diesem
/// Aufruf (`now`: Index in `remove` und Kennung) oder früher verworfen wurde: Ihr Nachfolger würde nie fällig.
fn refuse_waiting_on_discarded(plan: &[StationRow], now: &[(usize, String)]) -> Result<(), String> {
    let waiting_on = |discarded: &str| -> Vec<&str> {
        plan.iter()
            .filter(|row: &&StationRow| {
                !is_begun(row) && row.after.iter().any(|before: &String| before == discarded)
            })
            .map(|row: &StationRow| row.plan_id.as_str())
            .collect()
    };
    for (index, discarded) in now {
        match waiting_on(discarded).as_slice() {
            [] => {}
            [only] => {
                return Err(format!(
                    "remove[{index}]: {discarded} wird verworfen, aber {only} wartet noch auf sie; hänge {only} mit change.after um oder entferne sie."
                ));
            }
            several => {
                return Err(format!(
                    "remove[{index}]: {discarded} wird verworfen, aber {} warten noch auf sie; hänge sie mit change.after um oder entferne sie.",
                    several.join(", ")
                ));
            }
        }
    }
    for row in plan.iter().filter(|row: &&StationRow| {
        row.discarded_at.is_some()
            && !now
                .iter()
                .any(|(_, plan_id): &(usize, String)| *plan_id == row.plan_id)
    }) {
        if let Some(waiting) = waiting_on(&row.plan_id).first() {
            return Err(format!(
                "{waiting} wartet auf {}, die verworfen ist; hänge {waiting} mit change.after um oder entferne sie.",
                row.plan_id
            ));
        }
    }
    Ok(())
}

/// Der Satz je Station, die nach der Änderung noch im Fehler steht (gescheitert, nicht verworfen), in der
/// Reihenfolge des Plans; er hängt an die Antwort von `implementation_edit`.
pub(super) fn still_failed(view: &ImplementationView, discarded: &[String]) -> String {
    view.phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .filter(|station: &&StationView| {
            station.state == StationState::Error
                && !station.restarting
                && !discarded.contains(&station.id)
        })
        .map(|station: &StationView| {
            format!(
                " {} steht noch im Fehler: verwirf sie mit remove, oder der Nutzer wiederholt sie mit ▶.",
                station.plan_id
            )
        })
        .collect()
}

/// `after` ohne `gone`, dafür mit dessen Vorgängern; ohne Doppel, in der Reihenfolge des Auftretens.
fn inherited(after: &[String], gone: &StationRow) -> Vec<String> {
    let mut result: Vec<String> = Vec::with_capacity(after.len());
    for before in after {
        let replacing: &[String] = if *before == gone.plan_id {
            &gone.after
        } else {
            std::slice::from_ref(before)
        };
        for kept in replacing {
            if !result.contains(kept) {
                result.push(kept.clone());
            }
        }
    }
    result
}

fn as_strs(texts: &[String]) -> Vec<&str> {
    texts.iter().map(String::as_str).collect()
}

fn checked_station(field: &str, station: &StationInput, types: &[AgentType]) -> Result<(), String> {
    validate_station(field, station)?;
    match station.agent.as_deref() {
        Some(agent) => check_agent(field, agent, types),
        None => Ok(()),
    }
}

/// Setzt die genannten Felder; geprüft wie eine neue Station.
fn patch_row(
    row: &mut StationRow,
    field: &str,
    patch: &StationPatch,
    types: &[AgentType],
) -> Result<(), String> {
    // Auch eine Station „durch dich“ bekommt keinen Worktree: Ihre Art steht in der Zeile, nicht in `by`.
    if patch.worktree.is_some() && row.kind != StationKind::Agent {
        return Err(super::model::worktree_only_at_agents(field));
    }
    if patch.folders.is_some() && row.kind != StationKind::Agent {
        return Err(super::model::FOLDERS_ONLY_AT_AGENTS.to_owned());
    }
    let input = StationInput {
        stage: patch.stage.clone().unwrap_or_else(|| row.stage.clone()),
        model: patch.model.clone(),
        endpoint: patch.endpoint.clone(),
        skill: patch.skill.clone(),
        brief: patch.brief.clone(),
        agent: patch.agent.clone(),
        effort: patch.effort.clone(),
        prompt: patch.prompt.clone(),
        after: patch.after.clone(),
        priority: patch.priority,
        // Eine Befehls-Station behält ihre Art: so gelten ihre Regeln auch für die Änderung.
        by: match row.kind {
            StationKind::Command => Some("command".to_owned()),
            StationKind::Message => Some("message".to_owned()),
            _ => None,
        },
        // Eine Station „Nachricht“ behält ihre Vorlage und ihren Empfänger, wo die Änderung sie nicht nennt.
        to: row
            .message
            .as_ref()
            .map(|message: &MessageRow| patch.to.clone().unwrap_or_else(|| message.to.clone()))
            .or_else(|| patch.to.clone()),
        text: row
            .message
            .as_ref()
            .map(|message: &MessageRow| patch.text.clone().unwrap_or_else(|| message.text.clone()))
            .or_else(|| patch.text.clone()),
        command: row
            .command
            .as_ref()
            .map(|run: &CommandRow| patch.command.clone().unwrap_or_else(|| run.steps.clone()))
            .or_else(|| patch.command.clone()),
        // Leer setzt eine Befehls-Station auf den Ordner des Vorhabens zurück; an anderen Stationen
        // bleibt es ein `cwd` und wird abgelehnt. Ohne Angabe bleibt das alte `cwd`.
        cwd: match patch.cwd.as_deref().map(str::trim) {
            Some("") if row.kind == StationKind::Command => None,
            Some(cwd) => Some(cwd.to_owned()),
            None => row
                .command
                .as_ref()
                .and_then(|run: &CommandRow| run.cwd.clone()),
        },
        // Eine Sprint-Station behält Art und Vorhaben: So gelten ihre Regeln auch für die Änderung (ADR 084).
        kind: (row.kind == StationKind::Project).then(|| KIND_PROJECT.to_owned()),
        project: row
            .project
            .as_ref()
            .map(|project: &ProjectStationRow| ProjectInput {
                name: project.name.clone(),
                repositories: project.repositories.clone(),
                group: project.group.clone(),
                priority: crate::db::enum_to_text(&project.priority).ok(),
            }),
        // Eine Agenten-Station behält ihren Worktree, wo die Änderung keinen nennt (ADR 093).
        worktree: patch.worktree.clone().or_else(|| row.worktree.clone()),
        // Die Ordner ersetzt die Änderung ganz, eine leere Liste entfernt sie (ADR 094).
        folders: patch.folders.clone().or_else(|| row.folders.clone()),
        ..StationInput::default()
    };
    checked_station(field, &input, types)?;
    row.stage = input.stage.trim().to_owned();
    // Modell und Endpunkt-Modell sind ein Platz (ADR 083): Was die Änderung nennt, ersetzt das andere.
    if input.model.is_some() {
        row.model = input.model_id();
        row.endpoint = None;
    }
    if input.endpoint.is_some() {
        row.endpoint = input.endpoint_choice();
        row.model = None;
    }
    if input.effort.is_some() {
        row.effort = input.effort_level();
    }
    if input.agent.is_some() {
        row.agent = input.agent_name();
    }
    if input.prompt.is_some() {
        row.prompt = input.prompt_text();
    }
    if input.skill.is_some() {
        row.skill = input.skill_name();
    }
    // Einen neuen Auftrag gibt der Planer: Ergänzungen der Vorgänger zum alten fallen weg.
    if let Some(brief) = &input.brief {
        row.brief = brief.trim().to_owned();
        row.brief_changes.clear();
    }
    if input.after.is_some() {
        row.after = input.after_ids();
    }
    if patch.worktree.is_some() {
        row.worktree = input.worktree_spec();
    }
    if patch.folders.is_some() {
        row.folders = input.folders_spec();
    }
    if let Some(run) = row.command.as_mut() {
        if let Some(steps) = &patch.command {
            run.steps = steps
                .iter()
                .map(|step: &String| step.trim().to_owned())
                .collect();
        }
        if let Some(cwd) = &patch.cwd {
            run.cwd = Some(cwd.trim().to_owned()).filter(|cwd: &String| !cwd.is_empty());
        }
    }
    if let Some(message) = row.message.as_mut() {
        if let Some(to) = &patch.to {
            to.trim().clone_into(&mut message.to);
        }
        if let Some(text) = &patch.text {
            text.clone_into(&mut message.text);
        }
    }
    if let Some(priority) = input.priority {
        row.priority = priority;
    }
    Ok(())
}

pub(crate) fn plan_of(
    registry: &SessionRegistry,
    view: &ImplementationView,
    edit: &PlanEdit,
) -> Result<EditedPlan, CommandError> {
    let rows = registry.station_rows(&view.id)?;
    let types = registry.agent_types()?;
    registry
        .check_new_stations(view.home(), &edit.new_stations(), &edit.change)
        .map_err(CommandError::Implementation)?;
    let edited = edited_plan_after(&view.id, &view.phases, &rows, &view.changes, edit, &types)
        .map_err(CommandError::Implementation)?;
    let changed: Vec<StationRow> = edited
        .inserted
        .iter()
        .chain(edited.updated.iter())
        .cloned()
        .collect();
    registry
        .check_row_lengths(view.home(), &rows, &changed)
        .map_err(CommandError::Implementation)?;
    registry
        .check_worktree_writers(view.home(), &edited.plan)
        .map_err(CommandError::Implementation)?;
    Ok(edited)
}

/// `implementation_edit`: prüft das Delta gegen den heutigen Plan und legt es als Vorschlag ab; es
/// wirkt erst nach „Übernehmen“. Gibt den Satz für den Agenten zurück.
pub fn propose(app: &AppHandle, session_id: &str, edit: &PlanEdit) -> Result<String, String> {
    let registry = app.state::<SessionRegistry>();
    let view = registry
        .require_implementation_of_session(session_id)
        .map_err(|error: CommandError| error.to_string())?;
    if view.finished_at.is_some() {
        return Err(IS_FINISHED.to_owned());
    }
    let edited =
        plan_of(&registry, &view, edit).map_err(|error: CommandError| error.to_string())?;
    let pending = PendingChange {
        session_id: session_id.to_owned(),
        session_number: registry.session_number(session_id),
        at: now_ms(),
        summary: edited.summary.clone(),
        phases: Vec::new(),
        edit: Some(edit.clone()),
    };
    registry
        .store_pending_change(&view.id, Some(&pending))
        .and_then(|()| registry.implementation_view(&view.id))
        .map(|fresh: ImplementationView| announce(app, &fresh))
        .map_err(|error: CommandError| error.to_string())?;
    let named = if edited.named.is_empty() {
        String::new()
    } else {
        format!(
            " Die neuen Stationen bekämen nach heutigem Stand: {}.",
            edited.named
        )
    };
    Ok(format!(
        "Vorgeschlagen: {}; wartet auf Übernehmen.{named}{}",
        describe(&edited.summary),
        still_failed(&view, &edited.discarded)
    ))
}

/// `implementation_edit` eines Kind-Masters an seiner Umsetzung im laufenden Sprint (ADR 084, F2): wirkt
/// sofort wie ein übernommener Vorschlag, ohne „Übernehmen“ des Benutzers.
pub fn apply_at_once(
    app: &AppHandle,
    implementation_id: &str,
    session_id: &str,
    edit: &PlanEdit,
) -> Result<String, String> {
    let (summary, named) = apply_marked(app, implementation_id, edit, Some(session_id), true)
        .map_err(|error: CommandError| error.to_string())?;
    // Nach der Änderung: Eine verworfene Station steht dort nicht mehr im Fehler.
    let failed = app
        .state::<SessionRegistry>()
        .implementation_view(implementation_id)
        .map(|view: ImplementationView| still_failed(&view, &[]))
        .map_err(|error: CommandError| error.to_string())?;
    let named = if named.is_empty() {
        String::new()
    } else {
        format!(" Neue Stationen: {named}.")
    };
    Ok(format!(
        "Übernommen: {}; im laufenden Sprint wirkt deine Änderung sofort.{named}{failed}",
        describe(&summary)
    ))
}

/// Wendet das Delta an, gegen den Stand von jetzt: direkt für den Benutzer (`proposed_by` = `None`)
/// oder als übernommener Vorschlag der Session `proposed_by` (dann vermerkt als Plan-Änderung). Plant
/// danach neu, sobald die Umsetzung begonnen hat und die Automatik an ist.
pub fn apply(
    app: &AppHandle,
    implementation_id: &str,
    edit: &PlanEdit,
    proposed_by: Option<&str>,
) -> Result<(ChangeSummary, String), CommandError> {
    apply_marked(app, implementation_id, edit, proposed_by, false)
}

/// `apply`; `at_once` vermerkt in der Plan-Änderung, dass kein Benutzer sie übernommen hat (B2).
fn apply_marked(
    app: &AppHandle,
    implementation_id: &str,
    edit: &PlanEdit,
    proposed_by: Option<&str>,
    at_once: bool,
) -> Result<(ChangeSummary, String), CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    if view.finished_at.is_some() {
        return Err(CommandError::Implementation(IS_FINISHED.to_owned()));
    }
    let mut edited = plan_of(&registry, &view, edit)?;
    edited.summary.at_once = at_once;
    for station_id in edited
        .removed
        .iter()
        .chain(edited.updated.iter().map(|row: &StationRow| &row.id))
    {
        let _ = registry.cancel_countdown(station_id);
    }
    let change = proposed_by.map(|session_id: &str| change_row(&view, &edited, session_id));
    let stored = registry.store_plan_edit(&view.id, &edited, change.as_ref());
    if !matches!(stored, Ok(true)) {
        // Die Countdowns sind schon beendet: Ihre Plätze gehen an die Warteschlange.
        super::replan_after_failed_change(app, &view.id);
    }
    if !stored? {
        return Err(CommandError::Implementation(BEGUN_MEANWHILE.to_owned()));
    }
    let fresh = registry.implementation_view(&view.id)?;
    announce(app, &fresh);
    // Macht erst das Verwerfen die Umsetzung fertig, endet sie hier wie nach der letzten Annahme.
    if super::finish_after_discarding(app, &view, &edited.discarded)? {
        return Ok((edited.summary, edited.named));
    }
    if replans_after_plan_change(&fresh) {
        start::schedule_ready(app, &view.id)?;
    } else {
        // Beendete Countdowns geben ihre Plätze frei (ADR 068).
        start::refill(app);
    }
    Ok((edited.summary, edited.named))
}

/// Die Marke steht nach der letzten fertigen Station zum Zeitpunkt der Übernahme.
pub(super) fn change_row(
    view: &ImplementationView,
    edited: &EditedPlan,
    session_id: &str,
) -> ChangeRow {
    let after_station_id: Option<String> = view
        .phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .rfind(|station: &&StationView| station.state == StationState::Done)
        .map(|station: &StationView| station.id.clone());
    let count = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    ChangeRow {
        id: uuid::Uuid::new_v4().to_string(),
        implementation_id: view.id.clone(),
        session_id: Some(session_id.to_owned()),
        at: now_ms(),
        summary: serde_json::to_string(&edited.summary).unwrap_or_default(),
        after_station_id,
        stations_before: view.stations_total,
        stations_after: (view.stations_total + count(edited.inserted.len()))
            .saturating_sub(count(edited.removed.len()))
            .saturating_sub(count(edited.discarded.len())),
    }
}
