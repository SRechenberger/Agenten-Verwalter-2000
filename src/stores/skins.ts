import { create } from 'zustand';
import type { SkinPack } from '@/lib/bindings/SkinPack';

interface SkinsState {
  /** Das aktive Theme; `null` = Standard. */
  activeStyle: SkinPack | null;
  /** Das Theme, das die Einstellungen gerade im Editor zeigen; `null` = die Liste. */
  editingPackId: string | null;
  setActiveStyle: (style: SkinPack | null) => void;
  setEditingPackId: (id: string | null) => void;
}

export const useSkinsStore = create<SkinsState>((set) => ({
  activeStyle: null,
  editingPackId: null,
  setActiveStyle: (style: SkinPack | null): void => {
    set({ activeStyle: style });
  },
  setEditingPackId: (id: string | null): void => {
    set({ editingPackId: id });
  },
}));
