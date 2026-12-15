import { useState } from 'react';
import type { ReactElement } from 'react';
import { AdoptDialog } from '@/features/worktrees/AdoptDialog';
import { CleanupStockDialog } from '@/features/worktrees/CleanupStockDialog';
import { DiskMeter } from '@/features/worktrees/DiskMeter';
import { ForceReleaseDialog } from '@/features/worktrees/ForceReleaseDialog';
import { NewWorktreeDialog } from '@/features/worktrees/NewWorktreeDialog';
import { useWorktrees } from '@/features/worktrees/useWorktrees';
import {
  deletedText,
  shortFolder,
  sizeText,
  stateMarks,
  type StateMark,
} from '@/features/worktrees/worktreeTexts';
import type { DiskSpace } from '@/lib/bindings/DiskSpace';
import type { ProjectWorktrees } from '@/lib/bindings/ProjectWorktrees';
import type { ReleaseOutcome } from '@/lib/bindings/ReleaseOutcome';
import type { StockCleanup } from '@/lib/bindings/StockCleanup';
import type { WorktreeView } from '@/lib/bindings/WorktreeView';
import { commandErrorText } from '@/lib/errors';
import { forgetWorktree, prepareStockCleanup, releaseWorktree } from '@/lib/worktrees';
import './WorktreesCard.css';

const EMPTY_TEXT =
  'Keine Worktrees. Agenten fordern sie mit worktree_request an, Stationen bekommen sie aus dem Plan.';
const HOW_TEXT =
  'Angelegt von origin/<Basis> nach Fetch, ohne Upstream. Freigeben: sauber und gepusht oder gemergt → sofort gelöscht; ein gemergter Branch wird mitgelöscht, ein nur gepushter bleibt.';

interface WorktreesCardProps {
  projectId: string;
  projectName: string;
  /** Das Vorhaben ist gesperrt (ein Gast steuert, der Host fehlt) oder gehört einem Host. */
  isLocked: boolean;
}

interface NotSafe {
  worktree: WorktreeView;
  files: string[];
  commits: string[];
}

/** Die Karte „Worktrees“ der Übersicht, unter den Repositories (ADR 093, E12). */
export function WorktreesCard({
  projectId,
  projectName,
  isLocked,
}: WorktreesCardProps): ReactElement {
  const { data, error: loadError, setData } = useWorktrees(projectId);
  const [dialog, setDialog] = useState<'new' | 'adopt' | 'cleanup' | null>(null);
  const [stockPrepared, setStockPrepared] = useState<Promise<StockCleanup> | null>(null);
  const [notSafe, setNotSafe] = useState<NotSafe | null>(null);
  const [isBusy, setIsBusy] = useState<boolean>(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  function fail(reason: unknown): void {
    setActionError(commandErrorText(reason));
  }

  function release(worktree: WorktreeView, force: boolean): void {
    setIsBusy(true);
    setActionError(null);
    setNotice(null);
    releaseWorktree(projectId, worktree.id, force)
      .then((outcome: ReleaseOutcome): void => {
        setNotSafe(null);
        if (outcome.kind === 'deleted') {
          setNotice(deletedText(worktree.branch, outcome.branchDeleted, outcome.freedBytes));
        } else if (outcome.kind === 'notSafe') {
          setNotSafe({ worktree, files: outcome.files, commits: outcome.commits });
        } else {
          setActionError(outcome.reason);
        }
      })
      .catch(fail)
      .finally((): void => {
        setIsBusy(false);
      });
  }

  function forget(worktree: WorktreeView): void {
    setActionError(null);
    setNotice(null);
    forgetWorktree(projectId, worktree.id)
      .then((next: ProjectWorktrees): void => {
        setData(next);
        setNotice(`Ausgetragen: ${shortFolder(worktree.path)}`);
      })
      .catch(fail);
  }

  function renderRow(worktree: WorktreeView): ReactElement {
    const { station, state } = worktree;
    return (
      <tr key={worktree.id}>
        <td>
          <span className="worktrees-card__mono" title={worktree.path}>
            {shortFolder(worktree.path)}
          </span>
        </td>
        <td>
          <span className="worktrees-card__mono">{worktree.branch}</span>
          {worktree.base !== undefined && (
            <span className="worktrees-card__muted"> ← origin/{worktree.base}</span>
          )}
        </td>
        <td>
          {stateMarks(state).map((mark: StateMark) => (
            <span
              key={mark.text}
              className={`worktrees-card__mark worktrees-card__mark--${mark.tone}`}
            >
              {mark.text}
            </span>
          ))}
          {worktree.releaseRequested !== undefined && (
            <span
              className="worktrees-card__mark worktrees-card__mark--warn"
              title={worktree.releaseRequested.reason}
            >
              Freigabe angefragt
            </span>
          )}
        </td>
        <td className="worktrees-card__size">{sizeText(worktree.sizeBytes)}</td>
        <td>
          {station === undefined ? (
            <span className="worktrees-card__muted">—</span>
          ) : (
            <>
              {station.label}{' '}
              <span className="worktrees-card__muted">
                {station.access === 'write' ? 'schreibt' : 'liest'}
                {station.done ? ' · fertig' : ''}
              </span>
            </>
          )}
        </td>
        <td className="worktrees-card__action">
          {state.missing ? (
            <button
              type="button"
              className="worktrees-card__button"
              title="Trägt den Worktree aus, dessen Ordner fehlt"
              aria-label={`Austragen: ${worktree.path}`}
              disabled={isLocked}
              onClick={(): void => {
                forget(worktree);
              }}
            >
              Austragen
            </button>
          ) : (
            <button
              type="button"
              className="worktrees-card__button"
              title="Gibt den Worktree frei: sauber und gesichert wird er sofort gelöscht, sonst fragt ein Dialog nach"
              aria-label={`Freigeben: ${worktree.path}`}
              disabled={isLocked || isBusy}
              onClick={(): void => {
                release(worktree, false);
              }}
            >
              Freigeben
            </button>
          )}
        </td>
      </tr>
    );
  }

  function renderBody(loaded: ProjectWorktrees): ReactElement {
    // Eine Anzeige je Dateisystem: Repositories auf demselben `volume` teilen den Platz.
    const volumes: DiskSpace[] = loaded.disks.filter(
      (disk: DiskSpace, index: number) =>
        loaded.disks.findIndex((other: DiskSpace) => other.volume === disk.volume) === index,
    );
    return (
      <>
        {volumes.map((disk: DiskSpace) => (
          <DiskMeter key={disk.volume} disk={disk} />
        ))}
        {loaded.worktrees.length === 0 ? (
          <p className="worktrees-card__note">{EMPTY_TEXT}</p>
        ) : (
          <div className="worktrees-card__scroll">
            <table className="worktrees-card__table">
              <thead>
                <tr>
                  <th>Ordner</th>
                  <th>Branch</th>
                  <th>Zustand</th>
                  <th className="worktrees-card__size">Größe</th>
                  <th>Station</th>
                  <th />
                </tr>
              </thead>
              <tbody>{loaded.worktrees.map(renderRow)}</tbody>
            </table>
          </div>
        )}
        <p className="worktrees-card__note">{HOW_TEXT}</p>
      </>
    );
  }

  const unmanaged = data?.unmanaged ?? [];
  const repositories: string[] = (data?.disks ?? []).map((disk: DiskSpace) => disk.repository);

  return (
    <section className="worktrees-card" aria-label="Worktrees">
      <div className="worktrees-card__head">
        <h2 className="worktrees-card__title">Worktrees</h2>
        {unmanaged.length > 0 && (
          <button
            type="button"
            className="worktrees-card__button"
            title="Entfernt Bestand (.worktrees/ oder -wt-), den der Verwalter nicht führt: sauberer und gemergter Bestand ist vorgewählt"
            aria-label={`Bestand aufräumen (${String(unmanaged.length)})`}
            disabled={isLocked}
            onClick={(): void => {
              setStockPrepared(prepareStockCleanup(projectId));
              setDialog('cleanup');
            }}
          >
            Bestand aufräumen ({unmanaged.length}) …
          </button>
        )}
        {unmanaged.length > 0 && (
          <button
            type="button"
            className="worktrees-card__button"
            title="Nimmt vorhandene Worktrees (.worktrees/ oder -wt-) in die Buchführung des Vorhabens auf"
            aria-label={`Bestand übernehmen (${String(unmanaged.length)})`}
            disabled={isLocked}
            onClick={(): void => {
              setDialog('adopt');
            }}
          >
            Bestand übernehmen ({unmanaged.length}) …
          </button>
        )}
        <button
          type="button"
          className="worktrees-card__button"
          title="Legt einen neuen Worktree des Vorhabens an"
          aria-label="Neuer Worktree"
          disabled={isLocked || repositories.length === 0}
          onClick={(): void => {
            setDialog('new');
          }}
        >
          ＋ Worktree …
        </button>
      </div>
      {loadError !== null && <p className="worktrees-card__error">{loadError}</p>}
      {data !== null && renderBody(data)}
      {notice !== null && (
        <p className="worktrees-card__notice" role="status">
          {notice}
        </p>
      )}
      {actionError !== null && (
        <p className="worktrees-card__error" role="alert">
          {actionError}
        </p>
      )}
      {dialog === 'new' && (
        <NewWorktreeDialog
          projectId={projectId}
          projectName={projectName}
          repositories={repositories}
          onClose={(): void => {
            setDialog(null);
          }}
        />
      )}
      {dialog === 'cleanup' && stockPrepared !== null && (
        <CleanupStockDialog
          projectId={projectId}
          prepared={stockPrepared}
          onClose={(): void => {
            setDialog(null);
          }}
        />
      )}
      {dialog === 'adopt' && (
        <AdoptDialog
          projectId={projectId}
          unmanaged={unmanaged}
          onClose={(): void => {
            setDialog(null);
          }}
          onAdopted={setData}
        />
      )}
      {notSafe !== null && (
        <ForceReleaseDialog
          path={notSafe.worktree.path}
          branch={notSafe.worktree.branch}
          files={notSafe.files}
          commits={notSafe.commits}
          isBusy={isBusy}
          onCancel={(): void => {
            setNotSafe(null);
          }}
          onDelete={(): void => {
            release(notSafe.worktree, true);
          }}
        />
      )}
    </section>
  );
}
