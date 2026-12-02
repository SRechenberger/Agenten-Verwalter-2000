import { useNow } from '@/features/background/useNow';
import { runView, RUN_VISIBLE_AFTER_MS } from '@/features/runs/runTexts';
import type { RunInput, RunView } from '@/features/runs/runTexts';

/** Der Stand eines Laufs im Sekundentakt; `null` ohne Lauf und solange er jünger als `RUN_VISIBLE_AFTER_MS` ist. */
export function useRunView(run: RunInput | null): RunView | null {
  const now: number = useNow(run !== null);
  if (run === null || now - run.startedAt < RUN_VISIBLE_AFTER_MS) {
    return null;
  }
  return runView(run, now);
}
