import { useCallback, useId, useRef, useState } from 'react';
import type { ReactElement, RefObject } from 'react';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { ExecutableLockHint } from '@/components/ExecutableLockHint';
import type { StopHandle } from '@/features/changes/stopNavigation';
import { PLACE_LABELS } from '@/features/files/buildSessionRows';
import { FileContentView, modifiedText, sizeText } from '@/features/files/FileViewer';
import { useFileContent } from '@/features/files/useFileContent';
import type { FileContentState } from '@/features/files/useFileContent';
import { useSessionIsRemote } from '@/features/remote/useProjectAccess';
import { ViewerFrame } from '@/features/viewer/ViewerFrame';
import type { SessionFile } from '@/lib/bindings/SessionFile';
import type { SessionFileGroup } from '@/lib/bindings/SessionFileGroup';
import { openFileInEditor } from '@/lib/sessionFiles';
import { useActionError } from '@/lib/useActionError';
import { openFileDefault } from '@/lib/viewer';
import './FileViewer.css';

const COPIED_TEXT = 'Pfad kopiert';
const COPIED_DURATION_MS = 2000;

interface SessionFileViewerProps {
  /** Besitzer der Datei: die Session der Gruppe, bei einem Link die Session des Links. Über sie liest und öffnet
   *  der Core, und für sie gilt seine Grenze. */
  sessionId: string;
  /** Absoluter Pfad der Datei. */
  path: string;
  line: number | null;
  /** Gruppe, unter der die Datei gewählt wurde; `undefined`, solange die Liste fehlt. */
  group: SessionFileGroup | undefined;
  /** Eintrag der Liste; `undefined`, solange sie fehlt oder die Datei nicht mehr führt. */
  file: SessionFile | undefined;
  /** Ohne Repository gibt es keine Übersicht: der Knopf schließt nur die Datei. */
  hasOverview: boolean;
  onOverview: () => void;
}

function nameOf(path: string): string {
  return path.slice(Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
}

interface SessionFileBodyProps {
  sessionId: string;
  path: string;
  line: number | null;
  file: SessionFile | undefined;
  handle: RefObject<StopHandle | null>;
  /** Der Betrachter der Artefakte zeigt die Datei; sonst der Inhalt aus dem Core. */
  hasViewer: boolean;
  isRemote: boolean;
}

/** Der Inhalt: Betrachter für Bild, Video, Ton und PDF (nur lokal), sonst Text, Bild oder „Keine Vorschau“. */
function SessionFileBody({
  sessionId,
  path,
  line,
  file,
  handle,
  hasViewer,
  isRemote,
}: SessionFileBodyProps): ReactElement {
  const ignorePosition = useCallback((): void => undefined, []);
  if (hasViewer && file !== undefined) {
    return (
      <ViewerFrame
        sessionId={sessionId}
        path={path}
        kind={file.kind}
        stamp={file.modifiedAt ?? 0}
      />
    );
  }
  return (
    <SessionFileContent
      sessionId={sessionId}
      path={path}
      line={line}
      stamp={file?.modifiedAt ?? 0}
      handle={handle}
      isRemote={isRemote}
      onPosition={ignorePosition}
    />
  );
}

interface SessionFileContentProps {
  sessionId: string;
  path: string;
  line: number | null;
  stamp: number;
  handle: RefObject<StopHandle | null>;
  isRemote: boolean;
  onPosition: () => void;
}

/** Liest die Datei erst hier, damit eine Datei im Betrachter nicht zusätzlich als Bild in den Speicher kommt. */
function SessionFileContent({
  sessionId,
  path,
  line,
  stamp,
  handle,
  isRemote,
  onPosition,
}: SessionFileContentProps): ReactElement {
  const content: FileContentState = useFileContent('session', sessionId, '', path, stamp);
  return (
    <FileContentView
      sessionId={sessionId}
      reach="project"
      file={content}
      path={path}
      entry={undefined}
      change={undefined}
      scope="all"
      highlightLine={line}
      handle={handle}
      onPosition={onPosition}
      isRemote={isRemote}
      isSessionFile
    />
  );
}

/** Eine offene Datei aus dem Knoten „Session-Dateien“: Pfadkette, vier Knöpfe und Inhalt. Der Gast liest über
 *  den Host, sieht aber nur „Pfad kopieren“ und keinen Betrachter. */
export function SessionFileViewer({
  sessionId,
  path,
  line,
  group,
  file,
  hasOverview,
  onOverview,
}: SessionFileViewerProps): ReactElement {
  const handleRef = useRef<StopHandle>(null);
  const lockId: string = useId();
  const [copiedPath, setCopiedPath] = useState<string | null>(null);
  const { error: actionError, run } = useActionError(path);
  const isRemote: boolean = useSessionIsRemote(sessionId);

  const name: string = file?.name ?? nameOf(path);
  const crumbs: string[] = ['Session-Dateien'];
  if (group !== undefined) {
    crumbs.push(`#${String(group.number)}`);
  }
  if (file !== undefined) {
    crumbs.push(PLACE_LABELS[file.origin]);
  }
  const isLocked: boolean = file?.executable === true;
  const hasViewer: boolean = !isRemote && file?.viewer === true;

  function copyPath(): void {
    navigator.clipboard
      .writeText(path)
      .then(() => {
        setCopiedPath(path);
        window.setTimeout(() => {
          setCopiedPath((current: string | null) => (current === path ? null : current));
        }, COPIED_DURATION_MS);
      })
      .catch((reason: unknown) => {
        console.error('Pfad kopieren fehlgeschlagen', reason);
      });
  }

  function renderMeta(entry: SessionFile): ReactElement {
    const modified = entry.modifiedAt === undefined ? null : modifiedText(entry.modifiedAt);
    return (
      <span className="file-viewer__meta">
        <b className="file-viewer__size">{sizeText(entry.bytes)}</b>
        {modified !== null && <span title={modified.title}> · geändert {modified.text}</span>}
      </span>
    );
  }

  function renderActions(): ReactElement {
    return (
      <>
        {!isRemote && (
          <>
            <button
              type="button"
              className="files-button files-button--small"
              onClick={(): void => {
                run(
                  () => openFileInEditor(sessionId, path, handleRef.current?.topLine() ?? null),
                  'VS Code öffnen fehlgeschlagen',
                );
              }}
            >
              In VS Code öffnen
            </button>
            <button
              type="button"
              className="files-button files-button--small"
              onClick={(): void => {
                run(() => revealItemInDir(path), 'Anzeigen fehlgeschlagen');
              }}
            >
              Im Ordner zeigen
            </button>
            <button
              type="button"
              className="files-button files-button--small"
              disabled={isLocked}
              aria-describedby={isLocked ? lockId : undefined}
              onClick={(): void => {
                run(() => openFileDefault(sessionId, path), 'Öffnen fehlgeschlagen');
              }}
            >
              Mit Standardprogramm öffnen
            </button>
          </>
        )}
        <button type="button" className="files-button files-button--small" onClick={copyPath}>
          Pfad kopieren
        </button>
        <span className="file-viewer__status" role="status">
          {copiedPath === path ? COPIED_TEXT : ''}
        </span>
      </>
    );
  }

  return (
    <div className="file-viewer">
      <div className="file-viewer__head">
        <button
          type="button"
          className="files-button files-button--small"
          title={hasOverview ? 'Zurück zur Übersicht mit Verlauf (Esc)' : 'Datei schließen (Esc)'}
          onClick={onOverview}
        >
          {hasOverview ? '← Übersicht' : '← Schließen'}
        </button>
        <span className="file-viewer__crumbs" title={path}>
          {crumbs.map((crumb: string) => (
            <span key={crumb} className="file-viewer__crumb-part">
              <span className="file-viewer__crumb-text">{crumb}</span>
              <span className="file-viewer__slash" aria-hidden="true">
                /
              </span>
            </span>
          ))}
          <b className="file-viewer__file-name">{name}</b>
        </span>
        {file !== undefined && renderMeta(file)}
      </div>
      <div className="file-viewer__actions">{renderActions()}</div>
      {!isRemote && isLocked && (
        <div className="file-viewer__lock">
          <ExecutableLockHint id={lockId} />
        </div>
      )}
      {actionError !== null && <p className="file-viewer__error">{actionError}</p>}
      <SessionFileBody
        key={path}
        sessionId={sessionId}
        path={path}
        line={line}
        file={file}
        handle={handleRef}
        hasViewer={hasViewer}
        isRemote={isRemote}
      />
    </div>
  );
}
