import { useEffect, useEffectEvent, useRef, useState } from 'react';
import type { UnlistenFn } from '@tauri-apps/api/event';
import type { PackFile } from '@/lib/bindings/PackFile';
import type { SkinData } from '@/lib/bindings/SkinData';
import type { SkinPack } from '@/lib/bindings/SkinPack';
import { commandErrorText } from '@/lib/errors';
import {
  getSkin,
  onSkinsChanged,
  removeSkinFile,
  renameSkin,
  saveSkin,
  setSkinFile,
} from '@/lib/skins';

/** Jede Änderung liefert den Fehlersatz des Kerns oder `null`, wenn sie gespeichert wurde. */
export interface SkinPackActions {
  /** Wendet `update` auf den neuesten Stand an; liefert `update` dieselbe Referenz zurück, wird nichts gespeichert. */
  save: (update: (current: SkinData) => SkinData) => Promise<string | null>;
  rename: (name: string) => Promise<string | null>;
  setFile: (target: PackFile, path: string) => Promise<string | null>;
  removeFile: (target: PackFile) => Promise<string | null>;
}

interface SkinPackState {
  /** `null`, bis das Paket da ist oder wenn es fehlt (dann steht `loadError`). */
  pack: SkinPack | null;
  loadError: string | null;
  actions: SkinPackActions;
}

/**
 * Ein Theme für den Editor: lädt es, hält es bei Änderungen von außen aktuell und führt Änderungen
 * nacheinander aus, jede auf dem Stand der vorigen.
 */
export function useSkinPack(id: string): SkinPackState {
  const [pack, setPack] = useState<SkinPack | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const packRef = useRef<SkinPack | null>(null);
  const queueRef = useRef<Promise<unknown>>(Promise.resolve());

  function adopt(next: SkinPack): void {
    packRef.current = next;
    setPack(next);
    setLoadError(null);
  }

  /** Läuft in `queueRef` wie jede Änderung, damit ein Nachladen nie neben einer Änderung läuft. */
  const reload = useEffectEvent((): void => {
    queueRef.current = queueRef.current.then(async (): Promise<void> => {
      try {
        adopt(await getSkin(id));
      } catch (reason: unknown) {
        console.error('Theme nicht ladbar', reason);
        packRef.current = null;
        setPack(null);
        setLoadError(commandErrorText(reason));
      }
    });
  });

  useEffect(() => {
    reload();
    const controller = new AbortController();
    let unlisten: UnlistenFn | null = null;
    onSkinsChanged(() => {
      reload();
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
  }, [id]);

  function run(operation: (current: SkinPack) => Promise<SkinPack | null>): Promise<string | null> {
    const result: Promise<string | null> = queueRef.current.then(
      async (): Promise<string | null> => {
        const current: SkinPack | null = packRef.current;
        if (current === null) {
          return 'Das Theme ist nicht geladen.';
        }
        try {
          const next: SkinPack | null = await operation(current);
          if (next !== null) {
            adopt(next);
          }
          return null;
        } catch (reason: unknown) {
          console.error('Theme nicht geändert', reason);
          return commandErrorText(reason);
        }
      },
    );
    queueRef.current = result;
    return result;
  }

  const actions: SkinPackActions = {
    save: (update: (current: SkinData) => SkinData): Promise<string | null> =>
      run(async (current: SkinPack): Promise<SkinPack | null> => {
        const data: SkinData = update(current.data);
        if (data === current.data) {
          return null;
        }
        return saveSkin(current.id, data);
      }),
    rename: (name: string): Promise<string | null> =>
      run((current: SkinPack): Promise<SkinPack> => renameSkin(current.id, name)),
    setFile: (target: PackFile, path: string): Promise<string | null> =>
      run((current: SkinPack): Promise<SkinPack> => setSkinFile(current.id, target, path)),
    removeFile: (target: PackFile): Promise<string | null> =>
      run((current: SkinPack): Promise<SkinPack> => removeSkinFile(current.id, target)),
  };

  return { pack, loadError, actions };
}
