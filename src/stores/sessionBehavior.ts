import { create } from 'zustand';
import type { BehaviorOverrides } from '@/lib/bindings/BehaviorOverrides';
import type { SessionBehavior } from '@/lib/bindings/SessionBehavior';
import { sessionBehavior, sessionSetBehavior } from '@/lib/behavior';

interface SessionBehaviorState {
  /** Zuletzt gelesene Regeln je Session; Chip, Popover und Hinweisleiste teilen sie. */
  bySession: Record<string, SessionBehavior>;
  /** Die Ebene Session vor der letzten Änderung hier, für „Rückgängig“; geht mit dem Neuladen verloren. */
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
    set((state) => ({ bySession: { ...state.bySession, [sessionId]: loaded } }));
  },
  set: async (sessionId: string, overrides: BehaviorOverrides, isUndo = false): Promise<void> => {
    const previous: BehaviorOverrides | undefined = get().bySession[sessionId]?.overrides;
    await sessionSetBehavior(sessionId, overrides);
    set((state) => {
      return { before: { ...state.before, [sessionId]: isUndo ? undefined : previous } };
    });
    await get().load(sessionId);
  },
}));
