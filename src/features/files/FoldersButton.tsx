import { open } from '@tauri-apps/plugin-dialog';
import { useEffect, useRef, useState } from 'react';
import type { ReactElement } from 'react';
import {
  folderCountText,
  folderOriginText,
  isFolderRemovable,
  shortFolderPath,
} from '@/features/files/folderTexts';
import type { SessionFolder } from '@/lib/bindings/SessionFolder';
import { commandErrorText } from '@/lib/errors';
import { changeSessionFolders, sessionFoldersStart } from '@/lib/sessionFolders';
import './FoldersButton.css';

interface FoldersButtonProps {
  sessionId: string;
  folders: readonly SessionFolder[];
}

/** Knopf „Ordner“ der Leiste im Ort Session mit Klappfenster (ADR 094): die Ordner, deren Änderungen die Session
 *  zusätzlich zeigt. Die Liste kommt von außen und lädt bei `session-folders://changed` neu. */
export function FoldersButton({ sessionId, folders }: FoldersButtonProps): ReactElement {
  const [isOpen, setOpen] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);
  const addRef = useRef<HTMLButtonElement>(null);

  function close(): void {
    setOpen(false);
    setError(null);
  }

  useEffect(() => {
    if (!isOpen) {
      return undefined;
    }
    popoverRef.current?.focus();
    function handlePointerDown(event: PointerEvent): void {
      const target: EventTarget | null = event.target;
      if (
        target instanceof Node &&
        popoverRef.current?.contains(target) !== true &&
        buttonRef.current?.contains(target) !== true
      ) {
        close();
      }
    }
    // Capture-Phase wie `Popover.tsx`: Escape gilt auch, wenn der Fokus mit der Zeile verschwand (×), und der Chat
    // (Escape pausiert die Session) sieht es nicht.
    function handleKeyDown(event: KeyboardEvent): void {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        close();
        buttonRef.current?.focus({ focusVisible: true });
      }
    }
    document.addEventListener('pointerdown', handlePointerDown);
    document.addEventListener('keydown', handleKeyDown, true);
    return (): void => {
      document.removeEventListener('pointerdown', handlePointerDown);
      document.removeEventListener('keydown', handleKeyDown, true);
    };
    // `close` nutzt nur Setter.
  }, [isOpen]);

  function change(add: string[], remove: string[]): void {
    setError(null);
    changeSessionFolders(sessionId, add, remove).catch((reason: unknown) => {
      setError(commandErrorText(reason));
    });
  }

  function pick(): void {
    setError(null);
    // Der Dialog startet im ersten Repository der Session (ADR 094). Ohne Startordner öffnet GTK „Zuletzt
    // verwendet“, dort greift ein getippter Pfad nicht; scheitert die Abfrage, öffnet er trotzdem.
    sessionFoldersStart(sessionId)
      .catch((reason: unknown) => {
        console.error('Startordner nicht gelesen', reason);
        return null;
      })
      .then((defaultPath: string | null) =>
        open({
          directory: true,
          multiple: false,
          title: 'Ordner zuweisen',
          ...(defaultPath === null ? {} : { defaultPath }),
        }),
      )
      .then((path: string | null) => {
        if (path !== null) {
          change([path], []);
        }
      })
      .catch((reason: unknown) => {
        console.error('Ordnerauswahl nicht geöffnet', reason);
        setError(`Ordnerauswahl nicht geöffnet: ${commandErrorText(reason)}`);
      });
  }

  function renderRow(folder: SessionFolder): ReactElement {
    return (
      <li key={folder.path} className="folders-popover__row">
        <span className="folders-popover__path" title={folder.path}>
          {shortFolderPath(folder.path)}
        </span>
        <span className="folders-popover__origin">{folderOriginText(folder.origin)}</span>
        {isFolderRemovable(folder.origin) ? (
          <button
            type="button"
            className="folders-popover__remove"
            aria-label={`${folder.path} entfernen`}
            title="Entfernen"
            onClick={(): void => {
              addRef.current?.focus({ focusVisible: true });
              change([], [folder.path]);
            }}
          >
            ×
          </button>
        ) : (
          <span className="folders-popover__lock" title="Gehört automatisch dazu">
            🔒
          </span>
        )}
      </li>
    );
  }

  const assigned: SessionFolder[] = folders.filter((folder: SessionFolder) =>
    isFolderRemovable(folder.origin),
  );
  const automatic: SessionFolder[] = folders.filter(
    (folder: SessionFolder) => !isFolderRemovable(folder.origin),
  );
  const count: string = folderCountText(folders.length);
  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        className={`files-button${folders.length > 0 || isOpen ? ' files-button--on' : ''}`}
        aria-haspopup="dialog"
        aria-expanded={isOpen}
        title="Ordner, deren Änderungen diese Session zusätzlich zeigt"
        onClick={(): void => {
          if (isOpen) {
            close();
          } else {
            setOpen(true);
          }
        }}
      >
        <span>Ordner</span>
        {count !== '' && <span className="folders-button__count">{count}</span>}
        <span aria-hidden="true">▾</span>
      </button>
      {isOpen && (
        <div
          ref={popoverRef}
          className="folders-popover"
          role="dialog"
          aria-label="Zugewiesene Ordner"
          tabIndex={-1}
        >
          <p className="folders-popover__head">
            Änderungen in diesen Ordnern zeigt diese Session zusätzlich zu ihren eigenen.
          </p>
          {folders.length === 0 && (
            <p className="folders-popover__empty">
              Keine Ordner. Die Ansicht zeigt nur, was die Session selbst geändert hat.
            </p>
          )}
          {assigned.length > 0 && (
            <>
              <div className="folders-popover__group">Zugewiesen</div>
              <ul className="folders-popover__list">{assigned.map(renderRow)}</ul>
            </>
          )}
          {automatic.length > 0 && (
            <>
              <div className="folders-popover__group">Worktrees · automatisch</div>
              <ul className="folders-popover__list">{automatic.map(renderRow)}</ul>
            </>
          )}
          {error !== null && (
            <p className="folders-popover__error" role="alert">
              {error}
            </p>
          )}
          <div className="folders-popover__foot">
            <button ref={addRef} type="button" className="folders-popover__add" onClick={pick}>
              + Ordner …
            </button>
          </div>
        </div>
      )}
    </>
  );
}
