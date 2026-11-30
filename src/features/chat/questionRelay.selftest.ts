// Selbsttest der Rückfragen-Kette im Sprint: `node src/features/chat/questionRelay.selftest.ts` (`pnpm
// selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag. Node streicht die Typen; die geprüfte
// Datei importiert nur Typen.
import { relayChain, relayHead, relayHeldHint, relayNotes } from './questionRelay.ts';
import type { QuestionRelay } from '@/lib/bindings/QuestionRelay';

const MASTER = { id: 'k', number: 1, title: 'Plane Endpunkte' };
const SPRINT_MASTER = { id: 's', number: 1, title: 'Plane Release' };

const HELD: QuestionRelay = {
  questionId: 'ask-1',
  sprint: 'Release 0.81.0',
  asker: 'Station endpunkte-2 · Review',
  hops: [],
  holder: MASTER,
};

const AT_USER: QuestionRelay = {
  ...HELD,
  hops: [
    { master: MASTER, label: 'Master „Endpunkte“', note: 'Betrifft den Umfang.' },
    { master: SPRINT_MASTER, label: 'Sprint-Master', note: null },
  ],
  holder: null,
};

const CASES: { name: string; actual: () => unknown; expected: unknown }[] = [
  {
    name: 'chain_at_the_user_ends_with_you',
    actual: () => relayChain(AT_USER),
    expected: 'Station endpunkte-2 · Review → Master „Endpunkte“ → Sprint-Master → dich',
  },
  {
    name: 'chain_held_by_a_master_ends_with_the_asker',
    actual: () => relayChain(HELD),
    expected: 'Station endpunkte-2 · Review',
  },
  {
    name: 'head_at_the_user_names_the_sprint',
    actual: () => relayHead(AT_USER),
    expected: 'Frage aus Sprint „Release 0.81.0“',
  },
  {
    name: 'head_held_names_the_master',
    actual: () => relayHead(HELD),
    expected: 'Liegt bei Session #1 „Plane Endpunkte“ (Sprint „Release 0.81.0“)',
  },
  {
    name: 'notes_skip_hops_without_note',
    actual: () => relayNotes(AT_USER),
    expected: 'Notizen der Kette: „Betrifft den Umfang.“',
  },
  {
    name: 'no_notes_no_line',
    actual: () => relayNotes(HELD),
    expected: null,
  },
  {
    name: 'held_hint_only_while_a_master_holds_it',
    actual: () => [relayHeldHint(HELD) !== null, relayHeldHint(AT_USER)],
    expected: [true, null],
  },
];

let failed = 0;
for (const { name, actual, expected } of CASES) {
  const result: string = JSON.stringify(actual());
  if (result === JSON.stringify(expected)) {
    console.log(`PASS ${name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${name}: erwartet ${JSON.stringify(expected)}, bekommen ${result}`);
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(CASES.length)} Fällen gescheitert`);
}
