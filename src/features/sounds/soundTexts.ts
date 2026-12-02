import type { BuiltinSound } from '@/lib/bindings/BuiltinSound';

/** Namen der eingebauten Töne in der Oberfläche; die Reihenfolge ist die der Auswahl. */
export const SOUND_LABEL: Record<BuiltinSound, string> = {
  bell: 'Glocke',
  drop: 'Tropfen',
  knock: 'Klopfen',
  chirp: 'Zirpen',
  gong: 'Gong',
};

export const SOUND_IDS = Object.keys(SOUND_LABEL) as BuiltinSound[];
