import { create } from 'zustand';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { Settings } from '@/lib/bindings/Settings';

interface SettingsState {
  /** Flüchtige Kopie des Stands, den der Core zuletzt geliefert hat; `null`, bis er geladen ist. */
  settings: Settings | null;
  /** Die eigenen Endpunkte (ADR 083), wie `endpoints://changed` sie zuletzt gemeldet hat; leer bis geladen. */
  endpoints: Endpoint[];
  setSettings: (settings: Settings) => void;
  setEndpoints: (endpoints: Endpoint[]) => void;
}

export const useSettingsStore = create<SettingsState>((set) => ({
  settings: null,
  endpoints: [],
  setSettings: (settings: Settings): void => {
    set({ settings });
  },
  setEndpoints: (endpoints: Endpoint[]): void => {
    set({ endpoints });
  },
}));
