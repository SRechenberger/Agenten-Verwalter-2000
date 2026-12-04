import { useCallback, useEffect, useState } from 'react';
import type { ProjectWorktrees } from '@/lib/bindings/ProjectWorktrees';
import { commandErrorText } from '@/lib/errors';
import { listWorktrees, onWorktreesChanged } from '@/lib/worktrees';

interface UseWorktrees {
  /** `null`, bis die Liste geladen ist. */
  data: ProjectWorktrees | null;
  /** Satz, warum die Liste nicht lädt; `null` ohne Fehler. */
  error: string | null;
  /** Setzt den Stand, den ein Befehl schon zurückgegeben hat (Übernehmen, Austragen). */
  setData: (data: ProjectWorktrees) => void;
}

/** Die Worktrees eines Vorhabens (ADR 093); lädt neu bei `worktrees://changed` dieses Vorhabens. */
export function useWorktrees(projectId: string): UseWorktrees {
  const [data, setData] = useState<ProjectWorktrees | null>(null);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback((): void => {
    listWorktrees(projectId)
      .then((loaded: ProjectWorktrees): void => {
        setData(loaded);
        setError(null);
      })
      .catch((reason: unknown): void => {
        setError(`Worktrees nicht ladbar: ${commandErrorText(reason)}`);
      });
  }, [projectId]);

  useEffect((): (() => void) => {
    reload();
    let unlisten: (() => void) | null = null;
    let isDone = false;
    onWorktreesChanged((event): void => {
      if (event.projectId === projectId) {
        reload();
      }
    })
      .then((stop: () => void): void => {
        if (isDone) {
          stop();
        } else {
          unlisten = stop;
        }
      })
      .catch((reason: unknown): void => {
        console.error('worktrees://changed nicht abonniert', reason);
      });
    return (): void => {
      isDone = true;
      unlisten?.();
    };
  }, [projectId, reload]);

  return { data, error, setData };
}
