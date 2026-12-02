import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { PackFile } from '@/lib/bindings/PackFile';
import type { SkinData } from '@/lib/bindings/SkinData';
import type { SkinKind } from '@/lib/bindings/SkinKind';
import type { SkinPack } from '@/lib/bindings/SkinPack';

// Themes und Paket-Kern (ADR 086). Jeder Aufruf kann mit einem `CommandError` der Art `skin` scheitern,
// dessen `message` ein ganzer Satz für den Benutzer ist.

/** Alle Pakete der angenommenen Arten nach Name. */
export function listSkins(): Promise<SkinPack[]> {
  return invoke<SkinPack[]>('skins_list');
}

export function getSkin(id: string): Promise<SkinPack> {
  return invoke<SkinPack>('skins_get', { id });
}

/** Legt ein Paket mit Standardwerten an; mit `copyOf` eine Kopie samt Dateien. */
export function createSkin(kind: SkinKind, name: string, copyOf: string | null): Promise<SkinPack> {
  return invoke<SkinPack>('skins_create', { kind, name, copyOf });
}

export function renameSkin(id: string, name: string): Promise<SkinPack> {
  return invoke<SkinPack>('skins_rename', { id, name });
}

/** Speichert die Daten, wenn sie die Prüfung bestehen; die Art muss zum Paket passen. */
export function saveSkin(id: string, data: SkinData): Promise<SkinPack> {
  return invoke<SkinPack>('skins_save', { id, data });
}

/** Legt die Datei unter `path` (ein Pfad auf dem Rechner) in der Rolle `target` im Paket ab. */
export function setSkinFile(id: string, target: PackFile, path: string): Promise<SkinPack> {
  return invoke<SkinPack>('skins_set_file', { id, target, path });
}

export function removeSkinFile(id: string, target: PackFile): Promise<SkinPack> {
  return invoke<SkinPack>('skins_remove_file', { id, target });
}

/** Löscht Zeile und Ordner endgültig. */
export async function deleteSkin(id: string): Promise<void> {
  await invoke('skins_delete', { id });
}

/** Schreibt das Paket als ZIP nach `dest` (endet der Name nicht auf `.zip`, wird es angehängt); liefert den Pfad. */
export function exportSkin(id: string, dest: string): Promise<string> {
  return invoke<string>('skins_export', { id, dest });
}

/** Legt aus einer ZIP-Datei immer ein neues Paket an. */
export function importSkin(path: string): Promise<SkinPack> {
  return invoke<SkinPack>('skins_import', { path });
}

/** Nach jeder Änderung an den Paketen, ohne Nutzlast; die Oberfläche liest dann neu. */
export function onSkinsChanged(handler: () => void): Promise<UnlistenFn> {
  return listen('skins://changed', (): void => {
    handler();
  });
}
