import { useEffect, useState } from 'react';
import type { ChangesReach } from '@/lib/bindings/ChangesReach';
import type { ProjectHistory } from '@/lib/bindings/ProjectHistory';
import { commandErrorText } from '@/lib/errors';
import { loadHistory } from '@/lib/files';

export interface HistoryState {
  /** `null`, solange der Verlauf nicht gelesen ist. */
  history: ProjectHistory | null;
  error: string | null;
}

interface Loaded extends HistoryState {
  requestKey: string;
}

/** Liest den Verlauf der Reichweite beim Öffnen des Reiters und erneut, sobald sich die Zahl der eigenen Commits
 *  in den Changes ändert (`commitStamp`). Der alte Verlauf bleibt bis zur Antwort stehen. */
export function useHistory(
  sessionId: string,
  reach: ChangesReach,
  commitStamp: number | null,
): HistoryState {
  const requestKey = `${reach}:${sessionId}`;
  const [loaded, setLoaded] = useState<Loaded | null>(null);

  useEffect(() => {
    if (commitStamp === null) {
      return undefined;
    }
    const controller = new AbortController();
    loadHistory(sessionId, reach)
      .then((history: ProjectHistory) => {
        if (!controller.signal.aborted) {
          setLoaded({ requestKey, history, error: null });
        }
      })
      .catch((reason: unknown) => {
        if (!controller.signal.aborted) {
          setLoaded((current: Loaded | null) => ({
            requestKey,
            history: current?.requestKey === requestKey ? current.history : null,
            error: commandErrorText(reason),
          }));
        }
      });
    return (): void => {
      controller.abort();
    };
  }, [sessionId, reach, requestKey, commitStamp]);

  if (loaded === null || loaded.requestKey !== requestKey) {
    return { history: null, error: null };
  }
  return { history: loaded.history, error: loaded.error };
}
