// Selbsttest der Modellzeilen im Dialog eines Endpunkts: `node src/features/endpoints/modelRows.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import { isSmallWindow, mergeQuery, parseWindow, selectedModels } from './modelRows.ts';
import type { ModelRow } from './modelRows.ts';

function row(id: string, patch: Partial<ModelRow> = {}): ModelRow {
  return {
    id,
    isSelected: true,
    contextWindow: '40960',
    hasVision: false,
    hasTools: true,
    warning: null,
    isReported: false,
    isStale: false,
    ...patch,
  };
}

const cases: { name: string; actual: () => unknown; expected: unknown }[] = [
  {
    name: 'a_window_is_a_whole_number_above_zero',
    actual: () => [parseWindow('40960'), parseWindow('0'), parseWindow('4k'), parseWindow('')],
    expected: [40960, null, null, null],
  },
  {
    name: 'a_window_ignores_thousands_separators',
    actual: () => parseWindow('131 072'),
    expected: 131072,
  },
  {
    name: 'a_window_under_32768_is_small',
    actual: () => [isSmallWindow('32767'), isSmallWindow('32768'), isSmallWindow('')],
    expected: [true, false, false],
  },
  {
    name: 'selected_models_need_a_window',
    actual: () => selectedModels([row('a'), row('b', { contextWindow: '' })]),
    expected: null,
  },
  {
    name: 'an_unselected_model_without_a_window_is_left_out',
    actual: () => selectedModels([row('a'), row('b', { isSelected: false, contextWindow: '' })]),
    expected: [{ id: 'a', contextWindow: 40960, hasVision: false, hasTools: true }],
  },
  {
    name: 'a_new_query_keeps_the_values_of_a_selected_model_and_marks_a_vanished_one_stale',
    actual: () =>
      mergeQuery([row('a', { contextWindow: '5000' }), row('gone')], {
        models: [
          { id: 'a', contextWindow: 40960, hasVision: null, hasTools: null, warning: null },
          { id: 'b', contextWindow: null, hasVision: null, hasTools: null, warning: 'unbekannt' },
        ],
        error: null,
      }).map((entry: ModelRow) => [entry.id, entry.isSelected, entry.contextWindow, entry.isStale]),
    expected: [
      ['a', true, '5000', false],
      ['b', false, '', false],
      ['gone', true, '40960', true],
    ],
  },
  {
    name: 'a_model_without_tools_stays_listed_but_unselected',
    actual: () =>
      mergeQuery([row('v')], {
        models: [{ id: 'v', contextWindow: 8192, hasVision: true, hasTools: false, warning: 'x' }],
        error: null,
      }).map((entry: ModelRow) => [entry.id, entry.isSelected, entry.hasTools, entry.isReported]),
    expected: [['v', false, false, true]],
  },
];

let failed = 0;
for (const { name, actual, expected } of cases) {
  const result: string = JSON.stringify(actual());
  if (result === JSON.stringify(expected)) {
    console.log(`PASS ${name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${name}: erwartet ${JSON.stringify(expected)}, bekommen ${result}`);
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(cases.length)} Fällen gescheitert`);
}
console.log(`Alle ${String(cases.length)} Fälle bestanden`);
