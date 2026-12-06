// Selbsttest der Eingabe unter „Worktrees“: `node src/features/settings/worktreeNumberText.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import { parseWorktreeNumber, worktreeNumberInvalidText } from './worktreeNumberText.ts';

const cases: { name: string; actual: () => unknown; expected: unknown }[] = [
  {
    name: 'worktree_number_valid',
    actual: () => parseWorktreeNumber('worktreeMinNeedGb', ' 10 '),
    expected: 10,
  },
  {
    name: 'worktree_number_lower_bound',
    actual: () => parseWorktreeNumber('worktreeCheckMinutes', '1'),
    expected: 1,
  },
  {
    name: 'worktree_number_zero_is_invalid',
    actual: () => parseWorktreeNumber('worktreeCheckMinutes', '0'),
    expected: undefined,
  },
  {
    name: 'worktree_check_upper_bound',
    actual: () => parseWorktreeNumber('worktreeCheckMinutes', '60'),
    expected: 60,
  },
  {
    name: 'worktree_check_above_range_is_invalid',
    actual: () => parseWorktreeNumber('worktreeCheckMinutes', '61'),
    expected: undefined,
  },
  {
    name: 'worktree_min_need_upper_bound',
    actual: () => parseWorktreeNumber('worktreeMinNeedGb', '1000'),
    expected: 1000,
  },
  {
    name: 'worktree_min_need_above_range_is_invalid',
    actual: () => parseWorktreeNumber('worktreeMinNeedGb', '1001'),
    expected: undefined,
  },
  {
    name: 'worktree_warn_upper_bound',
    actual: () => parseWorktreeNumber('worktreeWarnBelowGb', '10000'),
    expected: 10000,
  },
  {
    name: 'worktree_warn_above_range_is_invalid',
    actual: () => parseWorktreeNumber('worktreeWarnBelowGb', '10001'),
    expected: undefined,
  },
  {
    name: 'worktree_number_empty_is_invalid',
    actual: () => parseWorktreeNumber('worktreeWarnBelowGb', '  '),
    expected: undefined,
  },
  {
    name: 'worktree_number_text_is_invalid',
    actual: () => parseWorktreeNumber('worktreeWarnBelowGb', 'viel'),
    expected: undefined,
  },
  {
    name: 'worktree_number_fraction_is_invalid',
    actual: () => parseWorktreeNumber('worktreeWarnBelowGb', '1.5'),
    expected: undefined,
  },
  {
    name: 'worktree_number_invalid_text_names_the_bounds',
    actual: () => worktreeNumberInvalidText('worktreeCheckMinutes'),
    expected: 'Eine ganze Zahl von 1 bis 60.',
  },
];

let failed = 0;
for (const { name, actual, expected } of cases) {
  const result: unknown = actual();
  if (result === expected) {
    console.log(`PASS ${name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${name}: erwartet ${String(expected)}, bekommen ${String(result)}`);
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(cases.length)} Fällen gescheitert`);
}
