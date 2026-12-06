import { useState } from 'react';
import type { MouseEvent, ReactElement, ReactNode } from 'react';
import { openFromLink } from '@/features/files/openFromLink';
import type { LinkSession } from '@/features/files/openFromLink';
import type { FileLinkTarget } from '@/lib/bindings/FileLinkTarget';
import { commandErrorText } from '@/lib/errors';
import { fileHrefOf, openFileLink, resolveFileLink } from '@/lib/fileLinks';
import { useSessionErrorsStore } from '@/stores/sessionErrors';
import './FileLink.css';

interface FileLinkProps {
  session: LinkSession;
  path: string;
  children: ReactNode;
}

// Je Session und Pfad einmal gefragt, solange die Anwendung läuft; ein Fehler wird nicht gemerkt.
const resolved = new Map<string, Promise<FileLinkTarget>>();

function resolveOnce(sessionId: string, path: string): Promise<FileLinkTarget> {
  const key = `${sessionId}\n${path}`;
  let pending: Promise<FileLinkTarget> | undefined = resolved.get(key);
  if (pending === undefined) {
    pending = resolveFileLink(sessionId, path);
    resolved.set(key, pending);
    pending.catch(() => {
      resolved.delete(key);
    });
  }
  return pending;
}

/** Dateiverweis im Chat: Quelltext, Dokumente und Session-Dateien öffnen in „Dateien“, Artefakte in „Artefakte“,
 *  HTML und PDF im Standardprogramm. Wohin
 *  der Link führt und ob er im Vorhaben liegt, entscheidet erst der Core beim Klick. */
export function FileLink({ session, path, children }: FileLinkProps): ReactElement {
  const { sessionId } = session;
  const reportSessionError = useSessionErrorsStore((state) => state.report);
  const clearSessionError = useSessionErrorsStore((state) => state.clear);

  // Die Beschriftung kommt vom Core, nicht von der Endung: erst beim Zeigen oder Fokus gefragt.
  const [target, setTarget] = useState<FileLinkTarget | null>(null);

  function resolveLabel(): void {
    if (target !== null) {
      return;
    }
    resolveOnce(sessionId, path)
      .then(setTarget)
      .catch(() => {
        // Ohne Auskunft bleibt der neutrale Titel; der Klick meldet den Fehler selbst.
      });
  }

  async function follow(): Promise<void> {
    const target: FileLinkTarget = await resolveOnce(sessionId, path);
    if (target.kind === 'external') {
      await openFileLink(sessionId, path);
    } else {
      openFromLink(session, target);
    }
  }

  function open(event: MouseEvent<HTMLAnchorElement>): void {
    // Ohne preventDefault würde das App-Fenster selbst navigieren.
    event.preventDefault();
    follow()
      .then(() => {
        clearSessionError(sessionId);
      })
      .catch((reason: unknown) => {
        console.error('Datei nicht geöffnet', reason);
        reportSessionError(sessionId, `Datei nicht geöffnet: ${commandErrorText(reason)}`);
      });
  }

  const href: string | undefined = fileHrefOf(path);
  const isExternal: boolean = target?.kind === 'external';
  let title: string = path;
  if (target?.kind === 'external') {
    title = `Im Standardprogramm öffnen: ${path}`;
  } else if (target?.kind === 'view') {
    title =
      target.line === undefined
        ? 'In Dateien öffnen'
        : `In Dateien öffnen · Zeile ${String(target.line)}`;
  } else if (target?.kind === 'sessionFile') {
    title =
      target.line === undefined
        ? 'In Dateien öffnen'
        : `In Dateien öffnen · Zeile ${String(target.line)}`;
  } else if (target?.kind === 'artifact') {
    title = 'In Artefakte öffnen';
  } else if (target?.kind === 'name') {
    title = `Datei suchen: ${path}`;
  }
  return (
    <a
      className="file-link"
      href={href}
      role={href === undefined ? 'link' : undefined}
      tabIndex={href === undefined ? 0 : undefined}
      title={title}
      onMouseEnter={resolveLabel}
      onFocus={resolveLabel}
      onClick={open}
      onAuxClick={open}
      onKeyDown={(event) => {
        if (href === undefined && event.key === 'Enter') {
          event.currentTarget.click();
        }
      }}
    >
      {children}
      {isExternal && (
        <span className="file-link__external" aria-hidden="true">
          {' ↗'}
        </span>
      )}
    </a>
  );
}
