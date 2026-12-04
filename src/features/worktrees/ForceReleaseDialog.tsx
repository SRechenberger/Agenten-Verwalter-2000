import type { ReactElement } from 'react';
import { Dialog } from '@/components/Dialog';
import { lossText, shortFolder } from '@/features/worktrees/worktreeTexts';
import './WorktreeDialog.css';

const TITLE_ID = 'force-release-title';

interface ForceReleaseDialogProps {
  path: string;
  branch: string;
  /** Zeilen aus `git status --porcelain` und `git log --oneline` (höchstens 20 je Liste). */
  files: readonly string[];
  commits: readonly string[];
  isBusy: boolean;
  onCancel: () => void;
  onDelete: () => void;
}

/** „Worktree trotzdem löschen?“ (E16): Dialog statt Karte, wenn der Nutzer selbst einen ungesicherten Worktree freigibt. */
export function ForceReleaseDialog({
  path,
  branch,
  files,
  commits,
  isBusy,
  onCancel,
  onDelete,
}: ForceReleaseDialogProps): ReactElement {
  const loss: string = lossText(files.length, commits.length);
  return (
    <Dialog labelledBy={TITLE_ID} className="worktree-dialog" onClose={onCancel}>
      <div className="worktree-dialog__form">
        <h3 id={TITLE_ID} className="worktree-dialog__title">
          Worktree trotzdem löschen?
        </h3>
        <p className="worktree-dialog__text">
          <code title={path}>{shortFolder(path)}</code> hat{' '}
          {loss === '' ? 'ungesicherte Arbeit' : loss}. Löschen verwirft die Änderungen im Ordner;
          der Branch <code>{branch}</code> bleibt mit seinen Commits erhalten.
        </p>
        {files.length > 0 && (
          <pre className="worktree-dialog__lines" aria-label="Nicht committet">
            {files.join('\n')}
          </pre>
        )}
        {commits.length > 0 && (
          <pre className="worktree-dialog__lines" aria-label="Nicht gepusht">
            {commits.join('\n')}
          </pre>
        )}
        <div className="worktree-dialog__actions">
          <button
            type="button"
            className="worktree-dialog__button"
            title="Behält den Worktree"
            aria-label="Abbrechen"
            onClick={onCancel}
          >
            Abbrechen
          </button>
          <button
            type="button"
            className="worktree-dialog__button worktree-dialog__button--danger"
            title="Löscht den Ordner samt ungesicherter Arbeit; der Branch bleibt"
            aria-label="Löschen"
            disabled={isBusy}
            onClick={onDelete}
          >
            Löschen
          </button>
        </div>
      </div>
    </Dialog>
  );
}
