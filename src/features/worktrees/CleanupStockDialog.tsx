import { useEffect, useState } from 'react';
import type { ReactElement } from 'react';
import { Dialog } from '@/components/Dialog';
import {
  isStockLocked,
  isStockPreselected,
  shortFolder,
  sizeText,
  stockDeleteLabel,
  stockFailedPaths,
  stockNote,
  stockStatusLine,
} from '@/features/worktrees/worktreeTexts';
import type { DiskCleanup } from '@/lib/bindings/DiskCleanup';
import type { StockCleanup } from '@/lib/bindings/StockCleanup';
import type { UnmanagedWorktree } from '@/lib/bindings/UnmanagedWorktree';
import { commandErrorText } from '@/lib/errors';
import { deleteStock } from '@/lib/worktrees';
import './WorktreeDialog.css';

const TITLE_ID = 'cleanup-stock-title';

interface CleanupStockDialogProps {
  projectId: string;
  prepared: Promise<StockCleanup>;
  onClose: () => void;
}

/** „Bestand aufräumen“ (Story 503, Mock Variante A): `git worktree prune` und `git fetch origin` laufen beim Klick der
 *  Karte, der Dialog zeigt ihr Ergebnis, den frischen Bestand; sauberer und gemergter ist vorgewählt, einer mit
 *  ungesicherten Dateien nicht wählbar. */
export function CleanupStockDialog({
  projectId,
  prepared,
  onClose,
}: CleanupStockDialogProps): ReactElement {
  const [stock, setStock] = useState<StockCleanup | null>(null);
  const [items, setItems] = useState<readonly UnmanagedWorktree[]>([]);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [isBusy, setIsBusy] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  useEffect((): (() => void) => {
    let isCurrent = true;
    prepared
      .then((result: StockCleanup): void => {
        if (!isCurrent) {
          return;
        }
        setStock(result);
        setItems(result.items);
        setSelected(
          new Set(
            result.items
              .filter((item: UnmanagedWorktree) => isStockPreselected(item.state))
              .map((item: UnmanagedWorktree) => item.path),
          ),
        );
      })
      .catch((reason: unknown): void => {
        if (isCurrent) {
          setError(commandErrorText(reason));
        }
      });
    return (): void => {
      isCurrent = false;
    };
  }, [prepared]);

  function toggle(path: string, isChecked: boolean): void {
    const next = new Set(selected);
    if (isChecked) {
      next.add(path);
    } else {
      next.delete(path);
    }
    setSelected(next);
  }

  const chosen: UnmanagedWorktree[] = items.filter((item: UnmanagedWorktree) =>
    selected.has(item.path),
  );
  const chosenBytes: number = chosen.reduce(
    (sum: number, item: UnmanagedWorktree) => sum + (item.sizeBytes ?? 0),
    0,
  );

  function remove(): void {
    setIsBusy(true);
    setError(null);
    deleteStock(
      projectId,
      chosen.map((item: UnmanagedWorktree) => item.path),
    )
      .then((cleaned: DiskCleanup): void => {
        if (cleaned.failed.length === 0) {
          onClose();
          return;
        }
        const failed: string[] = stockFailedPaths(cleaned.failed);
        setItems(items.filter((item: UnmanagedWorktree) => failed.includes(item.path)));
        setSelected(new Set());
        setError(`Nicht gelöscht: ${failed.map(shortFolder).join(', ')}`);
        setIsBusy(false);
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
          Bestand aufräumen
        </h3>
        <p className="worktree-dialog__note">
          Diese Ordner (<code>.worktrees/</code> im Repository oder <code>-wt-</code> daneben) kennt
          Git, der Verwalter führt sie nicht. Gelöscht wird mit <code>git worktree remove</code>{' '}
          ohne <code>--force</code>; der Branch bleibt.
        </p>
        <p className="worktree-dialog__status" role="status">
          {stock === null
            ? 'Ruft origin ab und bereinigt Einträge ohne Ordner …'
            : stockStatusLine(stock.fetched, stock.fetchFailed, stock.pruned.length)}
        </p>
        <ul className="worktree-dialog__list">
          {items.map((item: UnmanagedWorktree) => {
            const isLocked: boolean = isStockLocked(item.state);
            return (
              <li key={item.path}>
                <label className="worktree-dialog__choice">
                  <input
                    type="checkbox"
                    checked={selected.has(item.path)}
                    disabled={isBusy || isLocked}
                    onChange={(event): void => {
                      toggle(item.path, event.target.checked);
                    }}
                  />
                  <span className="worktree-dialog__choice-text">
                    <span className="worktree-dialog__mono" title={item.path}>
                      {shortFolder(item.path)}
                    </span>
                    <span
                      className={`worktree-dialog__note${isLocked ? ' worktree-dialog__note--warn' : ''}`}
                    >
                      {item.branch ?? 'losgelöst'} · {stockNote(item.state)}
                    </span>
                  </span>
                  <span className="worktree-dialog__size">{sizeText(item.sizeBytes)}</span>
                </label>
              </li>
            );
          })}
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
            title="Schließt den Dialog, ohne etwas zu löschen"
            aria-label="Abbrechen"
            onClick={onClose}
          >
            Abbrechen
          </button>
          <button
            type="button"
            className="worktree-dialog__button worktree-dialog__button--primary"
            title="Entfernt die gewählten Ordner mit git worktree remove ohne --force; der Branch bleibt"
            aria-label={stockDeleteLabel(chosen.length, chosenBytes)}
            disabled={isBusy || stock === null || chosen.length === 0}
            onClick={remove}
          >
            {stockDeleteLabel(chosen.length, chosenBytes)}
          </button>
        </div>
      </div>
    </Dialog>
  );
}
