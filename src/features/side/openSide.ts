import type { Provider } from '@/lib/provider';
import { useSideStore } from '@/stores/side';

export const SIDE_UNSUPPORTED_HINT = 'Nebenfragen gibt es nur in Claude-Sessions ohne Endpunkt.';

/** Nebenfragen laufen über die Claude-Kommandozeile: nur in einer Claude-Session ohne Endpunkt. */
export function supportsSide(provider: Provider): boolean {
  return provider === 'claude';
}

/**
 * Öffnet das Nebenfragen-Fenster der Session; bei einem Anbieter ohne Nebenfragen setzt es stattdessen
 * den Hinweis, den die Eingabeleiste zeigt. `quote` ist ein markierter Text aus dem Chat.
 */
export function openSide(sessionId: string, provider: Provider, quote?: string): void {
  const store = useSideStore.getState();
  if (!supportsSide(provider)) {
    store.setNotice(sessionId, SIDE_UNSUPPORTED_HINT);
    return;
  }
  store.open(sessionId, quote === undefined ? undefined : { quote });
}
