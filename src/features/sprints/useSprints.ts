import { useCallback, useEffect, useState } from 'react';
import type { UnlistenFn } from '@tauri-apps/api/event';
import { useRemoteChanged } from '@/features/remote/useRemoteChanged';
import type { Sprint } from '@/lib/bindings/Sprint';
import { commandErrorText } from '@/lib/errors';
import { listSprints, onSprintsChanged } from '@/lib/sprints';

export interface Sprints {
  sprints: Sprint[];
  /** Satz zum Lade- oder Abo-Fehler (Ladefehler zuerst); `null` ohne Fehler. */
  error: string | null;
}

/** Alle Sprints, neueste zuerst (ADR 084). Der Core meldet nach jeder Änderung die ganze Liste. */
export function useSprints(): Sprints {
  const [sprints, setSprints] = useState<Sprint[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [subscribeError, setSubscribeError] = useState<string | null>(null);
  const [generation, setGeneration] = useState<number>(0);

  const reload = useCallback((): void => {
    setGeneration((current: number) => current + 1);
  }, []);
  // Nach dem Neuverbinden fehlen Ereignisse.
  useRemoteChanged(reload);

  useEffect(() => {
    const controller = new AbortController();
    let unlisten: UnlistenFn | null = null;
    onSprintsChanged((list: Sprint[]): void => {
      setSprints(list);
    })
      .then((stop: UnlistenFn) => {
        if (controller.signal.aborted) {
          stop();
          return;
        }
        unlisten = stop;
      })
      .catch((reason: unknown) => {
        console.error('Sprints nicht abonnierbar', reason);
        setSubscribeError(`Sprints werden nicht mehr aktualisiert: ${commandErrorText(reason)}`);
      });
    listSprints()
      .then((list: Sprint[]) => {
        if (!controller.signal.aborted) {
          setSprints(list);
          setLoadError(null);
        }
      })
      .catch((reason: unknown) => {
        console.error('Sprints nicht ladbar', reason);
        if (!controller.signal.aborted) {
          setLoadError(`Sprints nicht ladbar: ${commandErrorText(reason)}`);
        }
      });
    return (): void => {
      controller.abort();
      if (unlisten !== null) {
        unlisten();
      }
    };
  }, [generation]);

  return { sprints, error: loadError ?? subscribeError };
}
