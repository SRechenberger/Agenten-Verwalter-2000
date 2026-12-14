import { useState } from 'react';
import type { ReactElement } from 'react';
import { Dialog } from '@/components/Dialog';
import { shortFolder, sizeText, stateSentence } from '@/features/worktrees/worktreeTexts';
import type { ProjectWorktrees } from '@/lib/bindings/ProjectWorktrees';
import type { UnmanagedWorktree } from '@/lib/bindings/UnmanagedWorktree';
import { commandErrorText } from '@/lib/errors';
import { adoptWorktrees } from '@/lib/worktrees';
import './WorktreeDialog.css';

const TITLE_ID = 'adopt-worktrees-title';

interface AdoptDialogProps {
  projectId: string;
  unmanaged: readonly UnmanagedWorktree[];
  onClose: () => void;
  /** Der Stand nach dem Übernehmen, wie der Befehl ihn zurückgibt. */
  onAdopted: (data: ProjectWorktrees) => void;
}

/** „Bestand übernehmen“ (E14): Worktrees (`.worktrees/` oder `-wt-`), die Git kennt und der Verwalter nicht führt, mit Häkchen. */
export function AdoptDialog({
  projectId,
  unmanaged,
  onClose,
  onAdopted,
}: AdoptDialogProps): ReactElement {
  const [selected, setSelected] = useState<ReadonlySet<string>>(
    new Set(unmanaged.map((item: UnmanagedWorktree) => item.path)),
  );
  const [isBusy, setIsBusy] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  function toggle(path: string, isChecked: boolean): void {
    const next = new Set(selected);
    if (isChecked) {
      next.add(path);
    } else {
      next.delete(path);
    }
    setSelected(next);
  }

  function adopt(): void {
    setIsBusy(true);
    setError(null);
    adoptWorktrees(
      projectId,
      unmanaged.map((item: UnmanagedWorktree) => item.path).filter((p: string) => selected.has(p)),
    )
      .then((data: ProjectWorktrees): void => {
        onAdopted(data);
        onClose();
      })
      .catch((reason: unknown): void => {
        setError(commandErrorText(reason));
        setIsBusy(false);
      });
  }

  return (
    <Dialog labelledBy={TITLE_ID} className="worktree-dialog" onClose={onClose}>
      <div className="worktree-dialog__form">
        <h3 id={TITLE_ID} className="worktree-dialog__title">
          Bestand übernehmen
        </h3>
        <p className="worktree-dialog__note">
          Diese Ordner (<code>.worktrees/</code> im Repository oder <code>-wt-</code> daneben) hat
          ein Agent oder der Nutzer früher selbst angelegt. Übernommene verwaltet der Verwalter wie
          neue. Nicht übernommene bleiben liegen, und Agenten können darin nicht mehr schreiben.
        </p>
        <ul className="worktree-dialog__list">
          {unmanaged.map((item: UnmanagedWorktree) => (
            <li key={item.path}>
              <label className="worktree-dialog__choice">
                <input
                  type="checkbox"
                  checked={selected.has(item.path)}
                  disabled={isBusy}
                  onChange={(event): void => {
                    toggle(item.path, event.target.checked);
                  }}
                />
                <span className="worktree-dialog__choice-text">
                  <span className="worktree-dialog__mono" title={item.path}>
                    {shortFolder(item.path)}
                  </span>
                  <span className="worktree-dialog__note">
                    {item.branch ?? 'losgelöst'} · {stateSentence(item.state)}
                  </span>
                </span>
                <span className="worktree-dialog__size">{sizeText(item.sizeBytes)}</span>
              </label>
            </li>
          ))}
        </ul>
        {error !== null && (
          <p className="worktree-dialog__error" role="alert">
            {error}
          </p>
        )}
        <div className="worktree-dialog__actions">
          <button
            type="button"
            className="worktree-dialog__button"
            title="Schließt den Dialog, ohne etwas zu übernehmen"
            aria-label="Abbrechen"
            onClick={onClose}
          >
            Abbrechen
          </button>
          <button
            type="button"
            className="worktree-dialog__button worktree-dialog__button--primary"
            title="Nimmt die gewählten Ordner in die Buchführung des Vorhabens auf"
            aria-label={`Übernehmen (${String(selected.size)})`}
            disabled={isBusy || selected.size === 0}
            onClick={adopt}
          >
            Übernehmen ({selected.size})
          </button>
        </div>
      </div>
    </Dialog>
  );
}
