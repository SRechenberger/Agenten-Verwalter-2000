import { invoke } from '@tauri-apps/api/core';
import type { FileContent } from '@/lib/bindings/FileContent';
import type { SessionFilesListing } from '@/lib/bindings/SessionFilesListing';

/** Die Session-Dateien des Vorhabens, zu dem die Session gehört; ihre eigene Gruppe steht zuerst.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `sessionNotFound`, `internal` */
export function listSessionFiles(sessionId: string): Promise<SessionFilesListing> {
  return invoke<SessionFilesListing>('session_files_list', { sessionId });
}

/** Der Inhalt einer Session-Datei (`path` absolut): Text, Bild oder nur ihr Zustand.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `sessionNotFound`, `fileNotFound`,
 *    `fileNotAllowed` (keine Session-Datei des Vorhabens), `io`, `internal` */
export function readSessionFile(sessionId: string, path: string): Promise<FileContent> {
  return invoke<FileContent>('session_file_read', { sessionId, path });
}

/** Öffnet eine Session-Datei in VS Code, mit Zeile an dieser Stelle; `sessionId` ist der Besitzer der Datei.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `sessionNotFound`, `fileNotFound`,
 *    `fileNotAllowed` (außerhalb der Grenze der Session), `git` (VS Code nicht gefunden) */
export async function openFileInEditor(
  sessionId: string,
  path: string,
  line: number | null,
): Promise<void> {
  await invoke('file_open_in_editor', { sessionId, path, line });
}
