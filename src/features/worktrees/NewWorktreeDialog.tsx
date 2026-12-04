import { useState } from 'react';
import type { ChangeEvent, ReactElement, SyntheticEvent } from 'react';
import { Dialog } from '@/components/Dialog';
import { useKnownRepositories } from '@/features/repositories/useKnownRepositories';
import { useWorktrees } from '@/features/worktrees/useWorktrees';
import { gbText } from '@/features/worktrees/worktreeTexts';
import type { DiskSpace } from '@/lib/bindings/DiskSpace';
import type { KnownRepository } from '@/lib/bindings/KnownRepository';
import { commandErrorText } from '@/lib/errors';
import { createWorktree } from '@/lib/worktrees';
import { useSettingsStore } from '@/stores/settings';
import './WorktreeDialog.css';

const TITLE_ID = 'new-worktree-title';
const BASES_ID = 'new-worktree-bases';

interface NewWorktreeDialogProps {
  projectId: string;
  projectName: string;
  /** Die Repositories mit Git, in denen ein Worktree möglich ist; leer, bis die Liste des Vorhabens geladen ist. */
  repositories: readonly string[];
  /** Vorgewählt; fehlt es oder steht es nicht in `repositories`, gilt das erste. */
  initialRepository?: string;
  initialBranch?: string;
  /** Vorschläge für die Basis (`origin/<Branch>`), etwa die Remote-Branches aus dem Branch-Menü. */
  bases?: readonly string[];
  onClose: () => void;
}

/** „Neuer Worktree“ (ADR 093): Repository, Branch und Basis, Einrichtungsbefehl und Platzprüfung. Die Übersicht und das
 *  Branch-Menü der Changes öffnen denselben Dialog. */
export function NewWorktreeDialog({
  projectId,
  projectName,
  repositories,
  initialRepository,
  initialBranch = '',
  bases = [],
  onClose,
}: NewWorktreeDialogProps): ReactElement {
  const { data } = useWorktrees(projectId);
  const { repositories: known } = useKnownRepositories();
  const setup: Record<string, string> = useSettingsStore(
    (state) => state.settings?.worktreeSetup ?? {},
  );
  const [chosen, setChosen] = useState<string | null>(initialRepository ?? null);
  const [branch, setBranch] = useState<string>(initialBranch);
  const [base, setBase] = useState<string>('');
  const [isBusy, setIsBusy] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  const repository: string | undefined =
    chosen !== null && repositories.includes(chosen) ? chosen : repositories[0];
  const disk: DiskSpace | undefined = data?.disks.find(
    (candidate: DiskSpace) => candidate.repository === repository,
  );
  const hasSpace: boolean = disk === undefined || disk.freeBytes >= disk.needBytes;
  const path: string | undefined = known.find(
    (candidate: KnownRepository) => candidate.name === repository,
  )?.path;
  const command: string = (path === undefined ? undefined : setup[path]) ?? '';
  const canCreate: boolean =
    !isBusy && repository !== undefined && branch.trim() !== '' && hasSpace;

  function create(event: SyntheticEvent): void {
    event.preventDefault();
    if (!canCreate || repository === undefined) {
      return;
    }
    setIsBusy(true);
    setError(null);
    const trimmedBase: string = base.trim();
    createWorktree(projectId, repository, branch.trim(), trimmedBase === '' ? null : trimmedBase)
      .then(onClose)
      .catch((reason: unknown): void => {
        // Scheitert nur das Einrichten, steht der Worktree trotzdem; die Karte lädt über das Ereignis neu.
        setError(commandErrorText(reason));
        setIsBusy(false);
      });
  }

  return (
    <Dialog labelledBy={TITLE_ID} className="worktree-dialog" onClose={onClose}>
      <form className="worktree-dialog__form" onSubmit={create}>
        <h3 id={TITLE_ID} className="worktree-dialog__title">
          Neuer Worktree
        </h3>
        <p className="worktree-dialog__note">
          Gehört dem Vorhaben „{projectName}“. Denselben Dialog öffnet „Neuer Branch als Worktree …“
          im Branch-Menü der Changes.
        </p>
        <label className="worktree-dialog__field">
          Repository
          <select
            className="worktree-dialog__input"
            value={repository ?? ''}
            disabled={isBusy}
            onChange={(event: ChangeEvent<HTMLSelectElement>): void => {
              setChosen(event.target.value);
            }}
          >
            {repositories.map((name: string) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
        </label>
        <label className="worktree-dialog__field">
          Branch
          <input
            type="text"
            className="worktree-dialog__input worktree-dialog__input--mono"
            value={branch}
            placeholder="feat/mein-thema"
            disabled={isBusy}
            onChange={(event: ChangeEvent<HTMLInputElement>): void => {
              setBranch(event.target.value);
            }}
          />
        </label>
        <label className="worktree-dialog__field">
          Basis
          <input
            type="text"
            className="worktree-dialog__input worktree-dialog__input--mono"
            list={BASES_ID}
            value={base}
            placeholder="leer = origin/ + Branch des Haupt-Checkouts"
            disabled={isBusy}
            onChange={(event: ChangeEvent<HTMLInputElement>): void => {
              setBase(event.target.value);
            }}
          />
          <datalist id={BASES_ID}>
            {bases.map((name: string) => (
              <option key={name} value={name} />
            ))}
          </datalist>
        </label>
        <p className="worktree-dialog__note">
          Gibt es den Branch schon, lokal oder auf origin, wird er ausgecheckt; die Basis gilt nur
          für einen neuen.
        </p>
        <p className="worktree-dialog__note">
          Einrichten: {command === '' ? 'kein Befehl eingestellt' : <code>{command}</code>}
        </p>
        {disk !== undefined && (
          <p
            className={`worktree-dialog__space worktree-dialog__space--${hasSpace ? 'ok' : 'low'}`}
          >
            {hasSpace ? '✓' : '✕'} Platz: {gbText(disk.freeBytes)} frei, Bedarf ≈{' '}
            {gbText(disk.needBytes)}
            {hasSpace ? '' : ' · Aufräumen im Postfach'}
          </p>
        )}
        {error !== null && (
          <p className="worktree-dialog__error" role="alert">
            {error}
          </p>
        )}
        <div className="worktree-dialog__actions">
          <button
            type="button"
            className="worktree-dialog__button"
            title="Schließt den Dialog, ohne einen Worktree anzulegen"
            aria-label="Abbrechen"
            onClick={onClose}
          >
            {error === null ? 'Abbrechen' : 'Schließen'}
          </button>
          <button
            type="submit"
            className="worktree-dialog__button worktree-dialog__button--primary"
            title={
              hasSpace
                ? 'Legt den Worktree von origin/<Basis> an und führt den Einrichtungsbefehl aus'
                : 'Der Platz reicht nicht'
            }
            aria-label="Anlegen"
            disabled={!canCreate}
          >
            {isBusy ? 'Legt an …' : 'Anlegen'}
          </button>
        </div>
      </form>
    </Dialog>
  );
}
