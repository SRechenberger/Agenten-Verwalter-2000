import { useProjectIsRemote } from '@/features/remote/useProjectAccess';
import type { NotePlacement } from '@/lib/bindings/NotePlacement';
import { useSettingsStore } from '@/stores/settings';

/** Wo die Notiz des Vorhabens erscheint; `null`, wenn es keine gibt: ohne Vorhaben (Sprint) und bei einem
 *  Vorhaben eines anderen Rechners, dessen Notiz weder gezeigt noch gelesen oder geschrieben wird (ADR 087). */
export function useNotePlacement(projectId: string | null): NotePlacement | null {
  const placement: NotePlacement = useSettingsStore(
    (state) => state.settings?.notePlacement ?? 'dock',
  );
  const isRemote: boolean = useProjectIsRemote(projectId);
  return projectId === null || isRemote ? null : placement;
}
