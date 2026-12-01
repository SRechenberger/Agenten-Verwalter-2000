import { masterCompactLimit } from '@/features/chat/compactTexts';
import { useSessionProvider } from '@/features/remote/useOperatingMode';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { useSettingsStore } from '@/stores/settings';

/** Die Grenze „Master zusammenfassen ab“ für Kontext-Panel und Kopf einer Session (Taiga 252). */
export function useMasterCompactLimit(
  session: Pick<SessionSummary, 'projectId' | 'endpoint'>,
  isMaster: boolean,
): number | null {
  const tokens: number | null = useSettingsStore(
    (state) => state.settings?.masterCompactTokens ?? null,
  );
  return masterCompactLimit(isMaster, useSessionProvider(session), tokens);
}
