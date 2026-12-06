// Eingabe der drei Zahlen unter „Worktrees“ (ADR 093). Importiert nichts: `pnpm selftest` fährt
// `worktreeNumberText.selftest.ts` direkt mit Node.

export type WorktreeNumberField =
  'worktreeMinNeedGb' | 'worktreeWarnBelowGb' | 'worktreeCheckMinutes';

/** Grenzen wie im Vertrag (`settings/model.rs`). */
export const WORKTREE_NUMBER_BOUNDS: Record<WorktreeNumberField, { min: number; max: number }> = {
  worktreeMinNeedGb: { min: 1, max: 1000 },
  worktreeWarnBelowGb: { min: 1, max: 10000 },
  worktreeCheckMinutes: { min: 1, max: 60 },
};

/** Eine ganze Zahl innerhalb der Grenzen des Felds; leer, Text, Bruch und außerhalb sind `undefined`. */
export function parseWorktreeNumber(field: WorktreeNumberField, text: string): number | undefined {
  const trimmed: string = text.trim();
  if (!/^\d{1,5}$/.test(trimmed)) {
    return undefined;
  }
  const value: number = Number(trimmed);
  const { min, max } = WORKTREE_NUMBER_BOUNDS[field];
  return value >= min && value <= max ? value : undefined;
}

export function worktreeNumberInvalidText(field: WorktreeNumberField): string {
  const { min, max } = WORKTREE_NUMBER_BOUNDS[field];
  return `Eine ganze Zahl von ${String(min)} bis ${String(max)}.`;
}
