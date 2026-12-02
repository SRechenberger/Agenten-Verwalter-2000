import { useNow } from '@/features/background/useNow';
import { runView, runVisible } from '@/features/runs/runTexts';
import type { RunInput, RunView } from '@/features/runs/runTexts';

/** Der Stand eines Laufs im Sekundentakt; `null` ohne Lauf und solange er für `runVisible` zu jung ist. */
export function useRunView(run: RunInput | null): RunView | null {
  const now: number = useNow(run !== null);
  if (run === null || !runVisible(run.startedAt, now)) {
    return null;
  }
  return runView(run, now);
}
