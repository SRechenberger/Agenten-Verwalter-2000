import { useEffect, useState } from 'react';
import type { UnlistenFn } from '@tauri-apps/api/event';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import { commandErrorText } from '@/lib/errors';
import { listEndpoints, onEndpointsChanged } from '@/lib/endpoints';

export interface Endpoints {
  /** Alle Endpunkte in Anlegereihenfolge; `null`, solange die Liste noch nicht geladen ist. */
  endpoints: Endpoint[] | null;
  /** Satz zum Lade- oder Abo-Fehler (Ladefehler zuerst); `null` ohne Fehler. */
  error: string | null;
}

export function useEndpoints(): Endpoints {
  const [endpoints, setEndpoints] = useState<Endpoint[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [subscribeError, setSubscribeError] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    let unlisten: UnlistenFn | null = null;
    // Ein Ereignis trägt die volle Liste und ist neuer als jede Antwort von `listEndpoints`, die danach eintrifft.
    let hasEvent = false;

    // Erst abonnieren, dann laden: ein Ereignis zwischen beiden Schritten geht sonst verloren.
    onEndpointsChanged((changed: Endpoint[]) => {
      hasEvent = true;
      setEndpoints(changed);
    })
      .then((stop: UnlistenFn) => {
        if (controller.signal.aborted) {
          stop();
          return;
        }
        unlisten = stop;
      })
      .catch((reason: unknown) => {
        console.error('Ereignisse der Endpunkte nicht abonnierbar', reason);
        setSubscribeError(`Endpunkte werden nicht mehr aktualisiert: ${commandErrorText(reason)}`);
      });

    listEndpoints()
      .then((listed: Endpoint[]) => {
        if (!controller.signal.aborted && !hasEvent) {
          setEndpoints(listed);
        }
      })
      .catch((reason: unknown) => {
        console.error('Endpunkte nicht geladen', reason);
        if (!controller.signal.aborted) {
          setLoadError(`Endpunkte nicht geladen: ${commandErrorText(reason)}`);
        }
      });

    return (): void => {
      controller.abort();
      if (unlisten !== null) {
        unlisten();
      }
    };
  }, []);

  return { endpoints, error: loadError ?? subscribeError };
}
