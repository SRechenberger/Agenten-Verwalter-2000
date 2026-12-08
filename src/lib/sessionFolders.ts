import { invoke } from '@tauri-apps/api/core';
import { listen, type Event, type UnlistenFn } from '@tauri-apps/api/event';
import type { SessionFolder } from '@/lib/bindings/SessionFolder';
import type { SessionFoldersChangedEvent } from '@/lib/bindings/SessionFoldersChangedEvent';

const SESSION_FOLDERS_CHANGED_EVENT = 'session-folders://changed';

/** Die zugewiesenen Ordner der Session (ADR 094): erst die gespeicherten nach Zeitpunkt, dann die Worktrees der
 *  Session nach Pfad (`stationWorktree`, `projectWorktree`), die automatisch dazugehören.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `sessionNotFound`, `database` */
export function listSessionFolders(sessionId: string): Promise<SessionFolder[]> {
  return invoke<SessionFolder[]>('session_folders', { sessionId });
}

/** Startordner des Ordner-Dialogs: der Haupt-Checkout des ersten Repositorys der Session, `null` ohne Repository.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `sessionNotFound` */
export function sessionFoldersStart(sessionId: string): Promise<string | null> {
  return invoke<string | null>('session_folders_start', { sessionId });
}

/** Weist Ordner zu und nimmt andere heraus, beides oder nichts, mit der Herkunft `user`. Gibt die Liste danach zurück.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `io` mit dem ersten abgelehnten Eintrag
 *    („Abgelehnt: … ist kein vorhandener Ordner.“, „… liegt nicht im Vorhaben …“, „… ist ein Worktree dieser Session
 *    und gehört automatisch dazu.“), `sessionNotFound`, `database` */
export function changeSessionFolders(
  sessionId: string,
  add: string[],
  remove: string[],
): Promise<SessionFolder[]> {
  return invoke<SessionFolder[]>('session_folders_change', { sessionId, add, remove });
}

/** Hört auf `session-folders://changed`: nach jeder Änderung der zugewiesenen Ordner einer Session. */
export function onSessionFoldersChanged(
  callback: (event: SessionFoldersChangedEvent) => void,
): Promise<UnlistenFn> {
  return listen<SessionFoldersChangedEvent>(
    SESSION_FOLDERS_CHANGED_EVENT,
    (event: Event<SessionFoldersChangedEvent>) => {
      callback(event.payload);
    },
  );
}
