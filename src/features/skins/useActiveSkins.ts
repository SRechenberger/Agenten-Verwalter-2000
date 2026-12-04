import { useEffect, useEffectEvent, useRef } from 'react';
import type { UnlistenFn } from '@tauri-apps/api/event';
import type { SkinPack } from '@/lib/bindings/SkinPack';
import { getSkin, onSkinsChanged } from '@/lib/skins';
import { useSettingsStore } from '@/stores/settings';
import { useSkinsStore } from '@/stores/skins';
import { applySkinStyle } from './skinCss';

/** Paket zur ID laden; `null` ohne ID oder wenn das Paket fehlt (gelöscht, nicht mehr lesbar). */
async function loadPack(id: string | null): Promise<SkinPack | null> {
  if (id === null) {
    return null;
  }
  try {
    return await getSkin(id);
  } catch (reason: unknown) {
    console.error('Paket nicht ladbar', reason);
    return null;
  }
}

/**
 * Hält das aktive Theme und das aktive Klangthema im Store und am Dokument: sobald die Einstellungen geladen sind, wenn die
 * Auswahl wechselt und bei jeder Änderung an Paketen (`skins://changed`). Vorher bleibt der
 * Spiegel aus `main.tsx` stehen. Einmal in `App` aufrufen.
 */
export function useActiveSkins(): void {
  const areLoaded: boolean = useSettingsStore((state) => state.settings !== null);
  const styleId: string | null = useSettingsStore((state) => state.settings?.skinStyle ?? null);
  const soundId: string | null = useSettingsStore((state) => state.settings?.skinSound ?? null);

  const requestRef = useRef<number>(0);
  const soundRequestRef = useRef<number>(0);

  /** Nur die zuletzt gestartete Ladung wirkt; eine ältere, die später eintrifft, wird verworfen. */
  const reload = useEffectEvent((): void => {
    requestRef.current += 1;
    const request: number = requestRef.current;
    loadPack(styleId)
      .then((style: SkinPack | null) => {
        if (requestRef.current !== request) {
          return;
        }
        applySkinStyle(style);
        useSkinsStore.getState().setActiveStyle(style);
      })
      .catch((reason: unknown) => {
        console.error('Aktives Theme nicht ladbar', reason);
      });
    // Das Klangthema hat seine eigene Sperre: nur Pakete der Art `sound`, sonst `null`.
    soundRequestRef.current += 1;
    const soundRequest: number = soundRequestRef.current;
    loadPack(soundId)
      .then((pack: SkinPack | null) => {
        if (soundRequestRef.current !== soundRequest) {
          return;
        }
        useSkinsStore
          .getState()
          .setActiveSound(
            pack !== null && pack.data.kind === 'sound'
              ? { packId: pack.id, data: pack.data.data }
              : null,
          );
      })
      .catch((reason: unknown) => {
        console.error('Aktives Klangthema nicht ladbar', reason);
      });
  });

  useEffect(() => {
    if (areLoaded) {
      reload();
    }
  }, [areLoaded, styleId, soundId]);

  useEffect(() => {
    const controller = new AbortController();
    let unlisten: UnlistenFn | null = null;
    onSkinsChanged(() => {
      if (useSettingsStore.getState().settings !== null) {
        reload();
      }
    })
      .then((stop: UnlistenFn) => {
        if (controller.signal.aborted) {
          stop();
          return;
        }
        unlisten = stop;
      })
      .catch((reason: unknown) => {
        console.error('Änderungen an Themes nicht abonnierbar', reason);
      });
    return (): void => {
      controller.abort();
      if (unlisten !== null) {
        unlisten();
      }
    };
  }, []);
}
