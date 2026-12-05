import type { FileLinkTarget } from '@/lib/bindings/FileLinkTarget';
import { useArtifactsStore } from '@/stores/artifacts';
import { useFilesStore } from '@/stores/files';
import type { PendingLink } from '@/stores/files';
import { useSessionsStore } from '@/stores/sessions';

/** Ein Linkziel, das die App selbst zeigt; `external` öffnet der Aufrufer im Standardprogramm. */
export type ShownLinkTarget = Exclude<FileLinkTarget, { kind: 'external' }>;

/** Die Session, in deren Chat geklickt wurde, samt Vorhaben (`homeIdOf`). */
export interface LinkSession {
  sessionId: string;
  projectId: string;
}

/** Schlüssel der Auswahl, die zum Chat der Session gehört. */
export function filesViewKeyOfSession(sessionId: string): string {
  return `session:${sessionId}`;
}

function pendingLinkOf(target: Exclude<ShownLinkTarget, { kind: 'artifact' }>): PendingLink {
  switch (target.kind) {
    case 'view':
      return { kind: 'view', key: target.key, path: target.path, line: target.line ?? null };
    case 'name':
      return { kind: 'name', name: target.name };
    case 'sessionFile':
      return { kind: 'session', path: target.path, line: target.line ?? null };
  }
}

/** Führt zum Ziel eines Dateilinks: ein Artefakt wählt der Reiter „Artefakte“ aus; alles andere merkt sich der
 *  Reiter „Dateien“, und `FilesView` öffnet es, sobald die Changes (für einen Namen auch die Bäume aller
 *  Repositories) bzw. die Session-Dateien geladen sind. `external` öffnet der Aufrufer. */
export function openFromLink(session: LinkSession, target: ShownLinkTarget): void {
  const sessions = useSessionsStore.getState();
  if (target.kind === 'artifact') {
    useArtifactsStore.getState().select(session.projectId, target.file);
  } else {
    useFilesStore
      .getState()
      .update(filesViewKeyOfSession(session.sessionId), { pendingLink: pendingLinkOf(target) });
  }
  // Ein Link aus einem Popup des Dashboards führt zur Session des Popups; im Chat der gezeigten Session bleibt alles.
  if (sessions.activeSessionId !== session.sessionId || sessions.showDashboard) {
    sessions.selectSession(session.sessionId);
  }
  sessions.showView(target.kind === 'artifact' ? 'artifacts' : 'files');
}
