// Selbsttest der Eingabe von „Master warmhalten“: `node src/features/settings/masterWarmText.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import { parseMasterWarmHours } from './masterWarmText.ts';

const cases: {
  name: string;
  actual: () => number | null | undefined;
  expected: number | null | undefined;
}[] = [
  { name: 'master_warm_empty_is_off', actual: () => parseMasterWarmHours('  '), expected: null },
  { name: 'master_warm_number', actual: () => parseMasterWarmHours(' 8 '), expected: 8 },
  { name: 'master_warm_lower_bound', actual: () => parseMasterWarmHours('1'), expected: 1 },
  {
    name: 'master_warm_zero_is_invalid',
    actual: () => parseMasterWarmHours('0'),
    expected: undefined,
  },
  { name: 'master_warm_upper_bound', actual: () => parseMasterWarmHours('24'), expected: 24 },
  {
    name: 'master_warm_above_range_is_invalid',
    actual: () => parseMasterWarmHours('25'),
    expected: undefined,
  },
  {
    name: 'master_warm_text_is_invalid',
    actual: () => parseMasterWarmHours('viel'),
    expected: undefined,
  },
  {
    name: 'master_warm_fraction_is_invalid',
    actual: () => parseMasterWarmHours('1.5'),
    expected: undefined,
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
