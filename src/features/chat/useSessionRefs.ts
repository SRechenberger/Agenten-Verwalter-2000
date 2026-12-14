import { useMemo } from 'react';
import type { SessionRefs } from '@/components/SessionRefsContext';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { homeIdOf } from '@/lib/sessionHome';
import { useProjectAccessStore } from '@/stores/projectAccess';

/** Woraus „Session N“ und Session-IDs im Text der Session zu Links werden (Taiga 108); Namen der Vorhaben für den
 *  Tooltip. Der Verlauf und die Warteleiste teilen es. */
export function useSessionRefs(
  session: SessionSummary,
  sessions: readonly SessionSummary[],
): SessionRefs {
  const projects = useProjectAccessStore((state) => state.projects);
  return useMemo(
    () => ({
      sessions,
      projectId: homeIdOf(session),
      projectName: (projectId: string): string | null =>
        projects.find((project) => project.id === projectId)?.name ?? null,
    }),
    [sessions, session, projects],
  );
}
