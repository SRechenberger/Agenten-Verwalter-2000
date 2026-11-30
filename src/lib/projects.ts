import { invoke } from '@tauri-apps/api/core';
import { listen, type Event, type UnlistenFn } from '@tauri-apps/api/event';
import type { Effort } from '@/lib/bindings/Effort';
import type { EndpointChoice } from '@/lib/bindings/EndpointChoice';
import type { Mode } from '@/lib/bindings/Mode';
import type { ModelId } from '@/lib/bindings/ModelId';
import type { ProjectCreated } from '@/lib/bindings/ProjectCreated';
import type { ProjectPriority } from '@/lib/bindings/ProjectPriority';
import type { ProjectSummary } from '@/lib/bindings/ProjectSummary';
import type { SelfRelease } from '@/lib/bindings/SelfRelease';

const PROJECT_CHANGED_EVENT = 'project://changed';

/** Alle Vorhaben, neueste zuerst.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} wenn der Core ablehnt */
export function listProjects(): Promise<ProjectSummary[]> {
  return invoke<ProjectSummary[]>('project_list');
}

/** Legt ein Vorhaben mit seiner Session #1 an — liest die Basis jedes Repositorys, legt keine Worktrees an —,
 *  startet den Agenten und schickt die Aufgabe samt Anhängen als erste Nachricht. Scheitert ein Schritt,
 *  bleibt nichts zurück. `groupId` ist die Gruppe, in der das Vorhaben startet; `null` startet ohne Gruppe.
 *  `name` ist der Name aus der Namensvorlage (ADR 075): von Hand gesetzt, Haiku ersetzt ihn nicht; `null` oder
 *  leer nimmt wie bisher den ersten Satz des Auftrags.
 *  `endpoint` ist das Endpunkt-Modell der Session #1 (ADR 083); `null` = Claude oder Codex nach der Betriebsart.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `claudeNotFound`, `io`,
 *    `repositoryMissing`, `git`, `gitNotFound`, `internal` (unbekannte Gruppe), `endpoint` (Endpunkt
 *    fehlt, Modell nicht ausgewählt oder ohne Werkzeuge) */
export function createProject(
  task: string,
  name: string | null,
  attachmentIds: string[],
  repositoryIds: string[],
  model: ModelId,
  codexModel: string | null,
  endpoint: EndpointChoice | null,
  effort: Effort,
  mode: Mode,
  groupId: string | null,
): Promise<ProjectCreated> {
  return invoke<ProjectCreated>('project_create', {
    task,
    name,
    attachmentIds,
    repositoryIds,
    model,
    codexModel,
    endpoint,
    effort,
    mode,
    groupId,
  });
}

/** Ändert den Namen des Vorhabens (höchstens 60 Zeichen, leer ist ein Fehler); die Namen seiner Sessions bleiben.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `internal` (unbekanntes Vorhaben, leerer Name) */
export async function renameProject(projectId: string, name: string): Promise<void> {
  await invoke('project_rename', { projectId, name });
}

/** Speichert die Selbstfreigabe des Vorhabens; gilt ab dem nächsten Aufruf eines Session-Werkzeugs.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `internal` (unbekanntes Vorhaben) */
export function setProjectSelfRelease(
  projectId: string,
  value: SelfRelease,
): Promise<ProjectSummary> {
  return invoke<ProjectSummary>('project_set_self_release', { projectId, value });
}

/** Setzt die Stufe des Vorhabens in der globalen Warteschlange (ADR 068); die Liste ordnet sich sofort neu.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `internal` (unbekanntes Vorhaben) */
export function setProjectPriority(
  projectId: string,
  value: ProjectPriority,
): Promise<ProjectSummary> {
  return invoke<ProjectSummary>('project_set_priority', { projectId, value });
}

/** Hängt ein bekanntes Repository an alle Sessions des Vorhabens (Haupt-Checkout, Basis = letzter Commit vor dem
 *  Anlegen des Vorhabens); ein ruhender Agent startet mit der nächsten Nachricht neu und kennt es dann.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `repositoryMissing`, `git`, `gitNotFound`,
 *    `internal` (unbekanntes Vorhaben oder Repository, Repository schon im Vorhaben) */
export function addRepositoryToProject(
  projectId: string,
  repositoryId: string,
): Promise<ProjectSummary> {
  return invoke<ProjectSummary>('project_add_repository', { projectId, repositoryId });
}

/** Beendet die Agenten aller Sessions des Vorhabens und nimmt es samt Sessions aus der Liste; der Verlauf bleibt,
 *  Repositories und Worktrees bleiben unberührt (bei Sessions vor ADR 010 räumt der Core saubere App-Worktrees weg).
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `internal` (unbekanntes Vorhaben) */
export async function archiveProject(projectId: string): Promise<void> {
  await invoke('project_archive', { projectId });
}

/** Meldet jede Umbenennung eines Vorhabens und jedes angehängte Repository. */
export function onProjectChanged(callback: (summary: ProjectSummary) => void): Promise<UnlistenFn> {
  return listen<ProjectSummary>(PROJECT_CHANGED_EVENT, (event: Event<ProjectSummary>) => {
    callback(event.payload);
  });
}
