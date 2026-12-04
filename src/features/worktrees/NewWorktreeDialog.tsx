import { useEffect, useState } from 'react';
import type { ChangeEvent, ReactElement, SyntheticEvent } from 'react';
import { Dialog } from '@/components/Dialog';
import { useKnownRepositories } from '@/features/repositories/useKnownRepositories';
import { useWorktrees } from '@/features/worktrees/useWorktrees';
import { gbText, needsBasePick } from '@/features/worktrees/worktreeTexts';
import type { DiskSpace } from '@/lib/bindings/DiskSpace';
import type { KnownRepository } from '@/lib/bindings/KnownRepository';
import { commandErrorText } from '@/lib/errors';
import type { WorktreeBases } from '@/lib/bindings/WorktreeBases';
import { createWorktree, listWorktreeBases } from '@/lib/worktrees';
import { useSettingsStore } from '@/stores/settings';
import './WorktreeDialog.css';

const TITLE_ID = 'new-worktree-title';

interface NewWorktreeDialogProps {
  projectId: string;
  projectName: string;
  /** Die Repositories mit Git, in denen ein Worktree möglich ist; leer, bis die Liste des Vorhabens geladen ist. */
  repositories: readonly string[];
  /** Vorgewählt; fehlt es oder steht es nicht in `repositories`, gilt das erste. */
  initialRepository?: string;
  initialBranch?: string;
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
  onClose,
}: NewWorktreeDialogProps): ReactElement {
  const { data } = useWorktrees(projectId);
  const { repositories: known } = useKnownRepositories();
  const setup: Record<string, string> = useSettingsStore(
    (state) => state.settings?.worktreeSetup ?? {},
  );
  const [chosen, setChosen] = useState<string | null>(initialRepository ?? null);
  const [branch, setBranch] = useState<string>(initialBranch);
  // `null`: die Vorwahl `origin/<Branch des Haupt-Checkouts>`; der Kern setzt sie bei `base: null` selbst ein (D5).
  // Beides gehört zu einem Repository; ein Wechsel verwirft die Wahl und die geladene Liste, ohne im Effekt zu setzen.
  const [picked, setPicked] = useState<{ repository: string; base: string | null } | null>(null);
  const [loaded, setLoaded] = useState<{
    repository: string;
    choices: WorktreeBases | null;
    error: string | null;
  } | null>(null);
  const [isBusy, setIsBusy] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  const repository: string | undefined =
    chosen !== null && repositories.includes(chosen) ? chosen : repositories[0];
  const disk: DiskSpace | undefined = data?.disks.find(
    (candidate: DiskSpace) => candidate.repository === repository,
  );
  useEffect((): (() => void) => {
    let isCurrent = true;
    if (repository !== undefined) {
      listWorktreeBases(projectId, repository)
        .then((choices: WorktreeBases): void => {
          if (isCurrent) {
            setLoaded({ repository, choices, error: null });
          }
        })
        .catch((reason: unknown): void => {
          // Ohne Liste bleibt nur die Vorwahl.
          if (isCurrent) {
            setLoaded({ repository, choices: null, error: commandErrorText(reason) });
          }
        });
    }
    return (): void => {
      isCurrent = false;
    };
  }, [projectId, repository]);

  const current = loaded?.repository === repository ? loaded : null;
  const choices: WorktreeBases | null = current?.choices ?? null;
  const baseError: string | null = current?.error ?? null;
  const base: string | null =
    picked !== null && picked.repository === repository ? picked.base : null;
  const defaultBase: string | undefined = choices?.defaultBase;
  const baseOptions: string[] = [
    ...(defaultBase === undefined ? [] : [defaultBase]),
    ...(choices?.bases ?? []).filter((name: string) => name !== defaultBase),
  ];
  const mustPickBase: boolean = needsBasePick(defaultBase, baseOptions);
  const hasSpace: boolean = disk === undefined || disk.freeBytes >= disk.needBytes;
  const path: string | undefined = known.find(
    (candidate: KnownRepository) => candidate.name === repository,
  )?.path;
  const command: string = (path === undefined ? undefined : setup[path]) ?? '';
  const canCreate: boolean =
    !isBusy &&
    repository !== undefined &&
    branch.trim() !== '' &&
    hasSpace &&
    !(mustPickBase && base === null);

  function create(event: SyntheticEvent): void {
    event.preventDefault();
    if (!canCreate || repository === undefined) {
      return;
    }
    setIsBusy(true);
    setError(null);
    createWorktree(projectId, repository, branch.trim(), base)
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
          <select
            className="worktree-dialog__input worktree-dialog__input--mono"
            value={base ?? defaultBase ?? ''}
            disabled={isBusy || baseOptions.length === 0}
            onChange={(event: ChangeEvent<HTMLSelectElement>): void => {
              if (repository !== undefined) {
                setPicked({
                  repository,
                  base:
                    event.target.value === '' || event.target.value === defaultBase
                      ? null
                      : event.target.value,
                });
              }
            }}
          >
            {mustPickBase && <option value="">Basis wählen …</option>}
            {baseOptions.length === 0 && (
              <option value="">{current === null ? 'Lädt …' : 'Branch des Haupt-Checkouts'}</option>
            )}
            {baseOptions.map((name: string) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
        </label>
        {baseError !== null && (
          <p className="worktree-dialog__error" role="alert">
            {baseError}
          </p>
        )}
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
