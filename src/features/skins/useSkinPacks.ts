import { useEffect, useEffectEvent, useState } from 'react';
import type { UnlistenFn } from '@tauri-apps/api/event';
import type { SkinPack } from '@/lib/bindings/SkinPack';
import { commandErrorText } from '@/lib/errors';
import { listSkins, onSkinsChanged } from '@/lib/skins';

interface SkinPacks {
  /** `null`, bis die Liste zum ersten Mal da ist. */
  packs: SkinPack[] | null;
  error: string | null;
}

/** Die Themes nach Name, neu geladen bei jeder Änderung (`skins://changed`). */
export function useSkinPacks(): SkinPacks {
  const [packs, setPacks] = useState<SkinPack[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const reload = useEffectEvent((): void => {
    listSkins()
      .then((list: SkinPack[]) => {
        setPacks(list);
        setError(null);
      })
      .catch((reason: unknown) => {
        console.error('Themes nicht ladbar', reason);
        setError(commandErrorText(reason));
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
  }, []);

  return { packs, error };
}
