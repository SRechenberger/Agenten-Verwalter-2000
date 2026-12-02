import { create } from 'zustand';
import type { SoundTheme } from '@/features/sounds/soundChoice';
import type { SkinKind } from '@/lib/bindings/SkinKind';
import type { SkinPack } from '@/lib/bindings/SkinPack';

interface SkinsState {
  /** Das aktive Theme; `null` = Standard. */
  activeStyle: SkinPack | null;
  /** Das aktive Klangthema; `null` = Standard. */
  activeSound: SoundTheme | null;
  /** Das Theme, das die Einstellungen gerade im Editor zeigen; `null` = die Liste. */
  editingPackId: string | null;
  /** Die Art des Pakets im Editor; die Zeile der anderen Art zeigt ihre Liste weiter. */
  editingKind: SkinKind;
  setActiveStyle: (style: SkinPack | null) => void;
  setActiveSound: (theme: SoundTheme | null) => void;
  setEditingPackId: (id: string | null, kind?: SkinKind) => void;
}

export const useSkinsStore = create<SkinsState>((set) => ({
  activeStyle: null,
  activeSound: null,
  editingPackId: null,
  editingKind: 'style',
  setActiveStyle: (style: SkinPack | null): void => {
    set({ activeStyle: style });
  },
  setActiveSound: (theme: SoundTheme | null): void => {
    set({ activeSound: theme });
  },
  setEditingPackId: (id: string | null, kind: SkinKind = 'style'): void => {
    set({ editingPackId: id, editingKind: kind });
  },
}));
