// Selbsttest der Zeile für „Ins Terminal“: `node src/features/notes/lineToSend.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Fehlschlag wirft.
import { lineToSend } from './lineToSend.ts';

const THREE = 'erste\nzweite Zeile\ndritte';
const CRLF = 'eins\r\nzwei\r\ndrei';

const CASES: { name: string; actual: () => unknown; expected: unknown }[] = [
  {
    name: 'a_selection_inside_one_line_is_sent_as_selected',
    actual: () => lineToSend(THREE, 6, 12),
    expected: { kind: 'ok', line: 'zweite' },
  },
  {
    name: 'without_a_selection_the_first_line_is_sent_whole',
    actual: () => lineToSend(THREE, 2, 2),
    expected: { kind: 'ok', line: 'erste' },
  },
  {
    name: 'without_a_selection_the_middle_line_is_sent_whole',
    actual: () => lineToSend(THREE, 9, 9),
    expected: { kind: 'ok', line: 'zweite Zeile' },
  },
  {
    name: 'without_a_selection_the_last_line_is_sent_whole_with_the_cursor_at_the_end',
    actual: () => lineToSend(THREE, THREE.length, THREE.length),
    expected: { kind: 'ok', line: 'dritte' },
  },
  {
    name: 'a_cursor_at_the_very_start_of_an_empty_first_line_is_empty',
    actual: () => lineToSend('\nabc', 0, 0),
    expected: { kind: 'empty' },
  },
  {
    name: 'crlf_lines_are_sent_without_the_carriage_return',
    actual: () => [lineToSend(CRLF, 1, 1), lineToSend(CRLF, 4, 4), lineToSend(CRLF, 7, 7)],
    expected: [
      { kind: 'ok', line: 'eins' },
      { kind: 'ok', line: 'eins' },
      { kind: 'ok', line: 'zwei' },
    ],
  },
  {
    name: 'a_crlf_selection_ending_at_the_line_break_drops_it',
    actual: () => lineToSend(CRLF, 6, 12),
    expected: { kind: 'ok', line: 'zwei' },
  },
  {
    name: 'a_selection_across_a_line_break_is_multiline',
    actual: () => [lineToSend(THREE, 0, 12), lineToSend(CRLF, 0, 8)],
    expected: [{ kind: 'multiline' }, { kind: 'multiline' }],
  },
  {
    name: 'a_line_of_only_whitespace_is_empty',
    actual: () => [
      lineToSend('a\n \t \nb', 3, 3),
      lineToSend('a\n \t \nb', 2, 5),
      lineToSend('', 0, 0),
    ],
    expected: [{ kind: 'empty' }, { kind: 'empty' }, { kind: 'empty' }],
  },
  {
    name: 'a_selection_ending_with_a_line_break_loses_it_and_stays_ok',
    actual: () => lineToSend(THREE, 0, 6),
    expected: { kind: 'ok', line: 'erste' },
  },
];

let failed = 0;
for (const testCase of CASES) {
  const actual: string = JSON.stringify(testCase.actual());
  const expected: string = JSON.stringify(testCase.expected);
  if (actual === expected) {
    console.log(`PASS ${testCase.name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${testCase.name}: ${actual} != ${expected}`);
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
