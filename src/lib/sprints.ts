import { invoke } from '@tauri-apps/api/core';
import { listen, type Event, type UnlistenFn } from '@tauri-apps/api/event';
import type { Sprint } from '@/lib/bindings/Sprint';
import type { SprintCreated } from '@/lib/bindings/SprintCreated';
import type { SprintInput } from '@/lib/bindings/SprintInput';
import type { SprintPatch } from '@/lib/bindings/SprintPatch';

const SPRINTS_CHANGED_EVENT = 'sprints://changed';

/** Alle Sprints, neueste zuerst (ADR 084).
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `database` */
export function listSprints(): Promise<Sprint[]> {
  return invoke<Sprint[]>('sprint_list');
}

/** Legt Sprint, Workspace und Sprint-Master an. Der Planungsauftrag wartet auf einen Platz der globalen
 *  Warteschlange und geht dann als Planungszug wie „Plane Vorhaben“ an den Master.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `implementation` (Eingabe, Betriebsart),
 *  `claudeNotFound`, `io`, `database` */
export function createSprint(input: SprintInput): Promise<SprintCreated> {
  return invoke<SprintCreated>('sprint_create', { input });
}

/** Ändert Titel, Ziel, Zeitraum oder „Parallel max.“; ein fehlendes Feld bleibt, `null` leert es.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `implementation`, `database` */
export function updateSprint(id: string, patch: SprintPatch): Promise<Sprint> {
  return invoke<Sprint>('sprint_update', { id, patch });
}

/** Löscht den Sprint samt Master und Umsetzung, solange keine Station seiner Umsetzung gestartet ist.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `implementation`, `database` */
export async function deleteSprint(id: string): Promise<void> {
  await invoke('sprint_delete', { id });
}

/** Pausiert den Sprint oder setzt ihn fort: Pausiert startet keine neue Sprint-Station, und seine Vorhaben
 *  gelten als pausiert; ihre eigene Priorität bleibt. Fortgesetzt startet, was fällig ist.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `implementation`, `database` */
export function setSprintPaused(id: string, paused: boolean): Promise<Sprint> {
  return invoke<Sprint>('sprint_set_paused', { id, paused });
}

/** Meldet nach jeder Änderung die ganze Liste. */
export function onSprintsChanged(callback: (sprints: Sprint[]) => void): Promise<UnlistenFn> {
  return listen<Sprint[]>(SPRINTS_CHANGED_EVENT, (event: Event<Sprint[]>) => {
    callback(event.payload);
  });
}
