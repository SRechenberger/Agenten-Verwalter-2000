import type { SkinPack } from '@/lib/bindings/SkinPack';
import type { StyleData } from '@/lib/bindings/StyleData';

/** Die Stildaten eines Pakets; `null` ohne Paket. */
export function styleOf(pack: SkinPack | null): StyleData | null {
  if (pack === null) {
    return null;
  }
  return pack.data.data;
}
