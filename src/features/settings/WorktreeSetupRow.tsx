import { useState } from 'react';
import type { KeyboardEvent, ReactElement } from 'react';
import { useKnownRepositories } from '@/features/repositories/useKnownRepositories';
import { SettingRow } from '@/features/settings/SettingRow';
import type { KnownRepository } from '@/lib/bindings/KnownRepository';
import type { SettingsChange } from '@/lib/bindings/SettingsChange';
import './WorktreeSetupRow.css';

interface WorktreeSetupRowProps {
  /** Gespeicherte Befehle: Schlüssel ist der Pfad des Repositorys. */
  value: Readonly<Record<string, string>>;
  save: (change: SettingsChange) => Promise<boolean>;
}

/** „Einrichten je Repository“ (ADR 093): ein Textfeld je bekanntem Repository mit Git, leer = kein Befehl;
 *  gespeichert bei Enter und beim Verlassen des Felds, Esc nimmt die Eingabe zurück. */
export function WorktreeSetupRow({ value, save }: WorktreeSetupRowProps): ReactElement {
  const { repositories } = useKnownRepositories();
  const [drafts, setDrafts] = useState<Readonly<Record<string, string>>>({});
  const withGit: KnownRepository[] = repositories.filter(
    (repository: KnownRepository) => repository.kind === 'git' && !repository.isMissing,
  );

  function drop(path: string): void {
    setDrafts(Object.fromEntries(Object.entries(drafts).filter(([key]) => key !== path)));
  }

  function commit(path: string): void {
    const draft: string | undefined = drafts[path];
    if (draft === undefined) {
      return;
    }
    drop(path);
    if (draft.trim() !== (value[path] ?? '')) {
      save({ kind: 'worktreeSetup', repository: path, command: draft.trim() }).catch(
        () => undefined,
      );
    }
  }

  function handleKeyDown(event: KeyboardEvent<HTMLInputElement>, path: string): void {
    if (event.key === 'Enter') {
      commit(path);
    } else if (event.key === 'Escape') {
      drop(path);
    }
  }

  return (
    <SettingRow id="worktreeSetup" isWide>
      {withGit.length === 0 ? (
        <span className="worktree-setup-row__empty">Keine Repositories mit Git bekannt.</span>
      ) : (
        <table className="worktree-setup-row">
          <tbody>
            {withGit.map((repository: KnownRepository) => (
              <tr key={repository.id}>
                <td className="worktree-setup-row__name" title={repository.path}>
                  {repository.name}
                </td>
                <td>
                  <input
                    type="text"
                    className="worktree-setup-row__input"
                    aria-label={`Einrichtungsbefehl ${repository.name}`}
                    placeholder="kein Befehl"
                    value={drafts[repository.path] ?? value[repository.path] ?? ''}
                    onChange={(event): void => {
                      setDrafts({ ...drafts, [repository.path]: event.target.value });
                    }}
                    onBlur={(): void => {
                      commit(repository.path);
                    }}
                    onKeyDown={(event): void => {
                      handleKeyDown(event, repository.path);
                    }}
                  />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </SettingRow>
  );
}
