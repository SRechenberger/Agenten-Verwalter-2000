import type { FileLinkTarget } from '@/lib/bindings/FileLinkTarget';
import { useFilesStore } from '@/stores/files';
import type { PendingLink } from '@/stores/files';
import { useSessionsStore } from '@/stores/sessions';

/** Schlüssel der Auswahl, die zum Chat der Session gehört. */
export function filesViewKeyOfSession(sessionId: string): string {
  return `session:${sessionId}`;
}

/** Merkt das Ziel eines Dateilinks und schaltet den Reiter „Dateien“ ein; `FilesView` öffnet es, sobald die
 *  Changes (und für einen Namen die Bäume aller Repositories) geladen sind. `external` öffnet der Aufrufer. */
export function openFromLink(
  sessionId: string,
  target: Exclude<FileLinkTarget, { kind: 'external' }>,
): void {
  let pending: PendingLink;
  if (target.kind === 'view') {
    pending = { kind: 'view', key: target.key, path: target.path, line: target.line ?? null };
  } else if (target.kind === 'name') {
    pending = { kind: 'name', name: target.name };
  } else {
    // `sessionFile` und `artifact`: die Oberfläche der Session-Dateien führt sie später aus.
    return;
  }
  useFilesStore.getState().update(filesViewKeyOfSession(sessionId), { pendingLink: pending });
  const sessions = useSessionsStore.getState();
  // Ein Link aus einem Popup des Dashboards führt zur Session des Popups; im Chat der gezeigten Session bleibt alles.
  if (sessions.activeSessionId !== sessionId || sessions.showDashboard) {
    sessions.selectSession(sessionId);
  }
  sessions.showView('files');
}
