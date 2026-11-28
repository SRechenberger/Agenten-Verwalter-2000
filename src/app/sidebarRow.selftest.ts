// Selbsttest von Zählung, Kopftext und Zeile des Vorhabens (Taiga 326, 336): `node src/app/sidebarRow.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag. Die geprüfte Datei hat keine Importe.
import {
  countRunningImplementations,
  headerImplementationsText,
  projectRowText,
} from './sidebarMarks.ts';

const open = { finishedAt: null, cancelledAt: null };
const implementations = [
  { projectId: 'a', ...open },
  { projectId: 'a', ...open },
  { projectId: 'a', finishedAt: 5, cancelledAt: null },
  { projectId: 'a', finishedAt: null, cancelledAt: 6 },
  { projectId: 'b', ...open },
];

const cases: [string, string | null | number, string | null | number][] = [
  [
    'nur unfertige Umsetzungen des Vorhabens zählen',
    countRunningImplementations('a', implementations),
    2,
  ],
  ['ohne Umsetzung des Vorhabens: null', countRunningImplementations('c', implementations), 0],
  [
    'alle Sessions erledigt, zwei Umsetzungen: Kopf nennt sie',
    headerImplementationsText('completed', 2),
    '2 Umsetzungen laufen',
  ],
  [
    'alle abgebrochen, eine Umsetzung: Kopf nennt sie',
    headerImplementationsText('cancelled', 1),
    '1 Umsetzung läuft',
  ],
  [
    'ohne Session, eine Umsetzung: Kopf nennt sie',
    headerImplementationsText(null, 1),
    '1 Umsetzung läuft',
  ],
  ['ohne Session und ohne Umsetzung: wie bisher', headerImplementationsText(null, 0), null],
  ['erledigt ohne Umsetzung: wie bisher', headerImplementationsText('completed', 0), null],
  ['Rückfrage bleibt trotz Umsetzung', headerImplementationsText('waiting', 2), null],
  ['Fehler bleibt trotz Umsetzung', headerImplementationsText('error', 2), null],
  ['läuft bleibt trotz Umsetzung', headerImplementationsText('running', 2), null],
  ['Wiedereinstieg bleibt trotz Umsetzung', headerImplementationsText('handoff', 2), null],
  ['keine Session, keine Umsetzung: keine Zeile', projectRowText(0, null, 0), null],
  [
    'keine sichtbare Session: nur die Umsetzungen',
    projectRowText(0, null, 2),
    '2 Umsetzungen laufen',
  ],
  ['eine Session: Zahl vor dem Text', projectRowText(1, 'läuft', 0), '1 Session · läuft'],
  ['eine erledigte Session ohne Text: nur die Zahl', projectRowText(1, null, 0), '1 Session'],
  [
    'mehrere Sessions mit Zahl im Text: nicht doppelt',
    projectRowText(4, '4 Sessions · #4 läuft', 2),
    '4 Sessions · #4 läuft · 2 Umsetzungen laufen',
  ],
  ['mehrere erledigte Sessions: Zahl allein', projectRowText(3, null, 0), '3 Sessions'],
  [
    'eine Session mit Umsetzung',
    projectRowText(1, 'wartet auf deine Antwort', 1),
    '1 Session · wartet auf deine Antwort · 1 Umsetzung läuft',
  ],
  [
    'Fernsteuerung behält ihren Text',
    projectRowText(2, 'Gesteuert von Laptop', 0),
    '2 Sessions · Gesteuert von Laptop',
  ],
];

let failed = 0;
for (const [name, actual, expected] of cases) {
  const ok: boolean = actual === expected;
  failed += ok ? 0 : 1;
  console.log(
    `${ok ? 'PASS' : 'FAIL'} ${name}${ok ? '' : `: ${String(actual)} ≠ ${String(expected)}`}`,
  );
}
if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
