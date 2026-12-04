import { useEffect } from 'react';
import type { SessionBehavior } from '@/lib/bindings/SessionBehavior';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { useSessionBehaviorStore } from '@/stores/sessionBehavior';

/** Die Regeln der Session; `null`, bis sie gelesen sind. Liest neu, wenn der Agent seinen Zustand ändert
 *  (Status) oder eine Nachricht ging (der Hinweis ist dann angekommen). */
export function useSessionBehavior(session: SessionSummary): SessionBehavior | null {
  const load = useSessionBehaviorStore((state) => state.load);
  const value: SessionBehavior | undefined = useSessionBehaviorStore(
    (state) => state.bySession[session.id],
  );
  useEffect(() => {
    load(session.id).catch((reason: unknown) => {
      console.error('Verhalten der Session nicht ladbar', reason);
    });
  }, [load, session.id, session.status, session.lastActivityAt]);
  return value ?? null;
}
