import { create } from 'zustand';
import { setActivityOpen } from '@/lib/activityArea';
import type { BackgroundItem } from '@/lib/bindings/BackgroundItem';

export const BACKGROUND_TABS = ['activity', 'scratchpad', 'side'] as const;
export type BackgroundTab = (typeof BACKGROUND_TABS)[number];

/** Gewählter Eintrag je Reiter: Eintrags-ID (Aktivität, Nebenfragen) bzw. relativer Pfad (Scratchpad). */
export interface BackgroundSelection {
  activity: string | null;
  scratchpad: string | null;
  side: string | null;
}

const NO_SELECTION: BackgroundSelection = {
  activity: null,
  scratchpad: null,
  side: null,
};

/** Wie lange der Rahmen der angesprungenen Karte steht (die CSS-Animation dauert gleich lang). */
const HIGHLIGHT_MS = 1600;

/** Der Eintrag, der nach einem Sprung aus dem Chat kurz hervorgehoben wird. */
export interface ActivityHighlight {
  sessionId: string;
  id: string;
}

interface BackgroundState {
  tab: BackgroundTab;
  selections: Record<string, BackgroundSelection>;
  /** Aufgeklappte Karten je Session (Eintrags-IDs); nur im Speicher, damit sie beim Wechsel der Reiter oder Sessions stehen bleiben. */
  open: Record<string, readonly string[]>;
  highlight: ActivityHighlight | null;
  showTab: (tab: BackgroundTab) => void;
  select: (sessionId: string, tab: BackgroundTab, id: string) => void;
  /** Klappt die Karte `id` der Session auf bzw. zu. */
  toggleOpen: (sessionId: string, id: string) => void;
  /** Blendet den Bereich ein (nur auf diesen Klick hin), wählt „Aktivität“ und diesen Eintrag und hebt ihn hervor. */
  openItem: (sessionId: string, item: BackgroundItem) => void;
}

function withSelection(
  selections: Record<string, BackgroundSelection>,
  sessionId: string,
  tab: BackgroundTab,
  id: string,
): Record<string, BackgroundSelection> {
  const current: BackgroundSelection = selections[sessionId] ?? NO_SELECTION;
  return { ...selections, [sessionId]: { ...current, [tab]: id } };
}

export const useBackgroundStore = create<BackgroundState>((set, get) => ({
  tab: 'activity',
  selections: {},
  open: {},
  highlight: null,
  showTab: (tab: BackgroundTab): void => {
    set({ tab });
  },
  select: (sessionId: string, tab: BackgroundTab, id: string): void => {
    set((state: BackgroundState) => ({
      selections: withSelection(state.selections, sessionId, tab, id),
    }));
  },
  toggleOpen: (sessionId: string, id: string): void => {
    set((state: BackgroundState) => {
      const current: readonly string[] = state.open[sessionId] ?? [];
      return {
        open: {
          ...state.open,
          [sessionId]: current.includes(id)
            ? current.filter((openId: string) => openId !== id)
            : [...current, id],
        },
      };
    });
  },
  openItem: (sessionId: string, item: BackgroundItem): void => {
    const highlight: ActivityHighlight = { sessionId, id: item.id };
    set((state: BackgroundState) => ({
      tab: 'activity',
      selections: withSelection(state.selections, sessionId, 'activity', item.id),
      highlight,
    }));
    setActivityOpen(true);
    setTimeout(() => {
      if (get().highlight === highlight) {
        set({ highlight: null });
      }
    }, HIGHLIGHT_MS);
  },
}));
