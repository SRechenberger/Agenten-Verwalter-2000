import { convertFileSrc } from '@tauri-apps/api/core';
import type { SkinPack } from '@/lib/bindings/SkinPack';
import { joinPath } from '@/lib/paths';

/** Adresse einer Bilddatei im Paketordner; `changedAt` hängt dran, damit ein ersetztes Bild nicht aus dem Cache kommt. */
export function skinImageUrl(pack: SkinPack, file: string): string {
  return `${convertFileSrc(joinPath(pack.dir, file))}?v=${encodeURIComponent(pack.changedAt)}`;
}
