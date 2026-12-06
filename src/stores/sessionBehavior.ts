import { create } from 'zustand';
import type { BehaviorOverrides } from '@/lib/bindings/BehaviorOverrides';
import type { SessionBehavior } from '@/lib/bindings/SessionBehavior';
import { rememberBefore } from '@/features/behavior/behaviorTexts';
import { sessionBehavior, sessionSetBehavior } from '@/lib/behavior';

interface SessionBehaviorState {
  /** Zuletzt gelesene Regeln je Session; Chip, Popover und Hinweisleiste teilen sie. */
  bySession: Record<string, SessionBehavior>;
  /** Die Ebene Session vor der ersten Änderung, die der Hinweis noch trägt, für „Rückgängig“; geht mit dem Neuladen verloren. */
  before: Record<string, BehaviorOverrides | undefined>;
  load: (sessionId: string) => Promise<void>;
  /** Schreibt die Ebene Session und liest neu. */
  set: (sessionId: string, overrides: BehaviorOverrides, isUndo?: boolean) => Promise<void>;
}

export const useSessionBehaviorStore = create<SessionBehaviorState>((set, get) => ({
  bySession: {},
  before: {},
  load: async (sessionId: string): Promise<void> => {
    const loaded: SessionBehavior = await sessionBehavior(sessionId);
    set((state) => ({
      bySession: { ...state.bySession, [sessionId]: loaded },
      // Ohne Hinweis ist nichts mehr zurückzunehmen.
      before:
        loaded.pendingHint === undefined
          ? { ...state.before, [sessionId]: undefined }
          : state.before,
    }));
  },
  set: async (sessionId: string, overrides: BehaviorOverrides, isUndo = false): Promise<void> => {
    const current: BehaviorOverrides | undefined = get().bySession[sessionId]?.overrides;
    await sessionSetBehavior(sessionId, overrides);
    set((state) => {
      const remembered: BehaviorOverrides | undefined = state.before[sessionId];
      return {
        before: {
          ...state.before,
          [sessionId]: isUndo ? undefined : rememberBefore(remembered, current),
        },
      };
    });
    await get().load(sessionId);
  },
}));
