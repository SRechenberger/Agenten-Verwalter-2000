import { invoke } from '@tauri-apps/api/core';

/** Die Adresse der Betrachter-Seite einer Datei im Vorhaben oder im Scratchpad der Session (ADR 091). `path` ist
 *  absolut. Die Adresse gilt nur bis zum Neustart der App; wer sie braucht, fragt jedes Mal neu.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `sessionNotFound`, `fileNotFound` (keine Datei),
 *    `fileNotAllowed` (außerhalb des Vorhabens und des Scratchpads), `io` (Server nicht gestartet) */
export async function fileViewUrl(sessionId: string, path: string): Promise<string> {
  return invoke<string>('file_view_url', { sessionId, path });
}

/** Öffnet die Datei mit dem Standardprogramm. Der Core sperrt Typen, die ein Programm starten könnten.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `sessionNotFound`, `fileNotFound`,
 *    `fileNotAllowed` (außerhalb der Grenze oder gesperrt), `io` (Öffnen gescheitert) */
export async function openFileDefault(sessionId: string, path: string): Promise<void> {
  await invoke('file_open_default', { sessionId, path });
}
