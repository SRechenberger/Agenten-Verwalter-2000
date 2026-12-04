import type { StyleColors } from '@/lib/bindings/StyleColors';

/** Darunter warnt der Editor: Schrift und Akzent gegen den Grund (WCAG für große Schrift und Bedienelemente). */
export const MIN_CONTRAST = 3;

const SRGB_LINEAR_CUTOFF = 0.03928;
const HEX_PAIR = /[0-9a-f]{2}/gi;

function linearChannel(channel: number): number {
  const fraction: number = channel / 255;
  if (fraction <= SRGB_LINEAR_CUTOFF) {
    return fraction / 12.92;
  }
  return Math.pow((fraction + 0.055) / 1.055, 2.4);
}

/** Relative Leuchtdichte einer `#rrggbb`-Farbe nach WCAG. */
function luminance(hex: string): number {
  const pairs: string[] = hex.match(HEX_PAIR) ?? [];
  const [red, green, blue]: number[] = pairs.map((pair: string) =>
    linearChannel(parseInt(pair, 16)),
  );
  return 0.2126 * (red ?? 0) + 0.7152 * (green ?? 0) + 0.0722 * (blue ?? 0);
}

/** Kontrastverhältnis zweier `#rrggbb`-Farben (1 bis 21), unabhängig von der Reihenfolge. */
export function contrastRatio(first: string, second: string): number {
  const firstLuminance: number = luminance(first);
  const secondLuminance: number = luminance(second);
  const lighter: number = Math.max(firstLuminance, secondLuminance);
  const darker: number = Math.min(firstLuminance, secondLuminance);
  return (lighter + 0.05) / (darker + 0.05);
}

/** Auf eine Nachkommastelle abgeschnitten, damit „3,0 : 1 – unter 3 : 1“ nie vorkommt. */
function formatRatio(ratio: number): string {
  return (Math.floor(ratio * 10) / 10).toFixed(1).replace('.', ',');
}

export type ContrastField = keyof StyleColors;

/**
 * Hinweis für eine Farbe, die zum Grund weniger als 3 : 1 Kontrast hat; `null`, wenn sie reicht
 * oder für das Feld keine Regel gilt (nur Schrift, gedämpfte Schrift und Akzent).
 */
export function contrastWarning(colors: StyleColors, field: ContrastField): string | null {
  if (field !== 'fg' && field !== 'muted' && field !== 'accent') {
    return null;
  }
  const ratio: number = contrastRatio(colors[field], colors.base);
  return ratio < MIN_CONTRAST ? `Kontrast zum Grund ${formatRatio(ratio)} : 1` : null;
}
