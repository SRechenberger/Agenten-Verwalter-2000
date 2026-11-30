// Selbsttest der Absenderzeile: `node src/features/chat/sessionMessageTexts.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Fehlschlag wirft.
import { senderLine } from './sessionMessageTexts.ts';

const names = { a: 'A', b: 'B' };
const sender = { number: 1, title: 'Master A' };

const CASES: { name: string; actual: () => string; expected: string }[] = [
  {
    name: 'sender_in_another_project_names_that_project',
    actual: () => senderLine({ ...sender, ownProjectId: 'b', senderProjectId: 'a', names }),
    expected: 'Von Session 1 „Master A“ · Vorhaben „A“',
  },
  {
    name: 'sender_in_the_same_project_has_no_addition',
    actual: () => senderLine({ ...sender, ownProjectId: 'a', senderProjectId: 'a', names }),
    expected: 'Von Session 1 „Master A“',
  },
  {
    name: 'unknown_sender_session_has_no_addition',
    actual: () => senderLine({ ...sender, ownProjectId: 'b', senderProjectId: undefined, names }),
    expected: 'Von Session 1 „Master A“',
  },
  {
    name: 'unknown_project_name_has_no_addition',
    actual: () => senderLine({ ...sender, ownProjectId: 'b', senderProjectId: 'c', names }),
    expected: 'Von Session 1 „Master A“',
  },
];

let failed = 0;
for (const { name, actual, expected } of CASES) {
  const got = actual();
  if (got === expected) console.log(`PASS ${name}`);
  else {
    failed += 1;
    console.log(`FAIL ${name}: ${got} != ${expected}`);
  }
}
if (failed > 0) throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
