import { useCallback, useEffect, useRef, useState } from 'react';
import type { SessionFolder } from '@/lib/bindings/SessionFolder';
import { commandErrorText } from '@/lib/errors';
import { listSessionFolders, onSessionFoldersChanged } from '@/lib/sessionFolders';

const NO_FOLDERS: readonly SessionFolder[] = [];

/** Die zugewiesenen Ordner einer Session (ADR 094); `null` ohne Session. Lädt neu bei `session-folders://changed`
 *  dieser Session und ruft danach `onChanged`, damit Changes und Baum nachladen. */
export function useSessionFolders(
  sessionId: string | null,
  onChanged: () => void,
): readonly SessionFolder[] {
  const [loaded, setLoaded] = useState<{ sessionId: string; folders: SessionFolder[] } | null>(
    null,
  );
  const onChangedRef = useRef<() => void>(onChanged);
  useEffect((): void => {
    onChangedRef.current = onChanged;
  }, [onChanged]);

  const load = useCallback((): Promise<void> => {
    if (sessionId === null) {
      return Promise.resolve();
    }
    return listSessionFolders(sessionId)
      .then((folders: SessionFolder[]): void => {
        setLoaded({ sessionId, folders });
      })
      .catch((reason: unknown): void => {
        console.error(`Ordner nicht ladbar: ${commandErrorText(reason)}`);
      });
  }, [sessionId]);

  useEffect((): (() => void) => {
    void load();
    let unlisten: (() => void) | null = null;
    let isDone = false;
    onSessionFoldersChanged((event): void => {
      if (event.sessionId === sessionId) {
        void load().then((): void => {
          onChangedRef.current();
        });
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
        console.error('session-folders://changed nicht abonniert', reason);
      });
    return (): void => {
      isDone = true;
      unlisten?.();
    };
  }, [sessionId, load]);

  return loaded !== null && loaded.sessionId === sessionId ? loaded.folders : NO_FOLDERS;
}
