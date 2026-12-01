// Selbsttest der Modellzeilen im Dialog eines Endpunkts: `node src/features/endpoints/modelRows.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import { NO_TOOLS_HINT, smallWindowHint, unknownWindowHint } from './endpointTexts.ts';
import {
  hintOf,
  isSmallWindow,
  mergeQuery,
  parseWindow,
  rowsOfEndpoint,
  selectedModels,
} from './modelRows.ts';
import type { ModelRow } from './modelRows.ts';
import type { Endpoint } from '@/lib/bindings/Endpoint';

function saved(models: Endpoint['models']): Endpoint {
  return {
    id: '1',
    name: 'GPU',
    kind: 'vllm',
    baseUrl: 'http://gpu:8000',
    keyVariable: null,
    maxAgents: null,
    models,
  };
}

function row(id: string, patch: Partial<ModelRow> = {}): ModelRow {
  return {
    id,
    isSelected: true,
    contextWindow: '40960',
    hasVision: false,
    hasTools: true,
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
    name: 'a_saved_model_stays_selected_when_a_new_query_reports_no_tools',
    actual: () =>
      mergeQuery(
        rowsOfEndpoint(
          saved([{ id: 'gemma3:4b', contextWindow: 4096, hasVision: true, hasTools: true }]),
        ),
        {
          models: [
            {
              id: 'gemma3:4b',
              contextWindow: null,
              hasVision: true,
              hasTools: false,
              warning: 'x',
            },
            { id: 'neu', contextWindow: 8192, hasVision: false, hasTools: false, warning: 'x' },
          ],
          error: null,
        },
      ).map((entry: ModelRow) => [entry.id, entry.isSelected, entry.hasTools, entry.isReported]),
    expected: [
      ['gemma3:4b', true, false, true],
      ['neu', false, false, true],
    ],
  },
  {
    name: 'a_saved_model_without_tools_shows_the_hint_when_the_dialog_reopens',
    actual: () =>
      rowsOfEndpoint(
        saved([
          { id: 'ohne', contextWindow: 40960, hasVision: false, hasTools: false },
          { id: 'mit', contextWindow: 40960, hasVision: false, hasTools: true },
        ]),
      ).map((entry: ModelRow) => hintOf(entry, 'vllm')),
    expected: [NO_TOOLS_HINT, null],
  },
  {
    name: 'a_model_unticked_by_hand_shows_the_hint_after_the_window_sentence',
    actual: () => hintOf(row('m', { hasTools: false, contextWindow: '8192' }), 'vllm'),
    expected: `${smallWindowHint(8192)} ${NO_TOOLS_HINT}`,
  },
  {
    name: 'a_reported_model_without_tools_shows_the_hint_once',
    actual: () => hintOf(row('m', { hasTools: false, isReported: true }), 'ollama'),
    expected: NO_TOOLS_HINT,
  },
  {
    name: 'an_entered_window_replaces_the_unknown_window_sentence',
    actual: () => [
      hintOf(row('gemma3:4b', { contextWindow: '' }), 'ollama'),
      hintOf(row('gemma3:4b', { contextWindow: '4096' }), 'ollama'),
    ],
    expected: [
      unknownWindowHint('ollama'),
      'Kontextfenster 4 096 unter 32 768: der Systemprompt des eigenen Agenten samt Werkzeugen braucht davon rund 2 500 Tokens.',
    ],
  },
  {
    name: 'a_saved_small_window_shows_its_sentence_when_the_dialog_reopens',
    actual: () =>
      rowsOfEndpoint(
        saved([{ id: 'Llama-3.2', contextWindow: 16384, hasVision: false, hasTools: true }]),
      ).map((entry: ModelRow) => hintOf(entry, 'vllm')),
    expected: [smallWindowHint(16384)],
  },
  {
    name: 'a_window_sentence_groups_thousands',
    actual: () => [smallWindowHint(16384), smallWindowHint(512)],
    expected: [
      'Kontextfenster 16 384 unter 32 768: der Systemprompt des eigenen Agenten samt Werkzeugen braucht davon rund 2 500 Tokens.',
      'Kontextfenster 512 unter 32 768: der Systemprompt des eigenen Agenten samt Werkzeugen braucht davon rund 2 500 Tokens.',
    ],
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
