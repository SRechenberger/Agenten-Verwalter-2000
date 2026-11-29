// Eingabe von „Master warmhalten bis … Stunden Ruhe“ (ADR 082). Importiert nichts: `pnpm selftest` fährt
// `masterWarmText.selftest.ts` direkt mit Node.

const MIN_HOURS = 1;
const MAX_HOURS = 24;

/** Leer = Aus (`null`), sonst eine ganze Zahl von 1 bis 24; `undefined` = ungültig. */
export function parseMasterWarmHours(text: string): number | null | undefined {
  const trimmed: string = text.trim();
  if (trimmed === '') {
    return null;
  }
  if (!/^\d{1,2}$/.test(trimmed)) {
    return undefined;
  }
  const value: number = Number(trimmed);
  return value >= MIN_HOURS && value <= MAX_HOURS ? value : undefined;
}

export const MASTER_WARM_INVALID_TEXT = 'Eine ganze Zahl von 1 bis 24; leer = Aus.';
