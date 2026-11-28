// Selbsttest von Zählung, Kopftext und Zeile des Vorhabens (Taiga 326, 336): `node src/app/sidebarRow.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag. Die geprüfte Datei hat keine Importe.
import {
  countRunningImplementations,
  headerImplementationsText,
  projectRowText,
  sessionsMetaText,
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
  ['Skript bleibt trotz Umsetzung', headerImplementationsText('script', 2), null],
  [
    'keine Session, keine Umsetzung: keine Zeile',
    projectRowText(sessionsMetaText(0, null), 0),
    null,
  ],
  [
    'keine sichtbare Session: nur die Umsetzungen',
    projectRowText(sessionsMetaText(0, null), 2),
    '2 Umsetzungen laufen',
  ],
  [
    'eine Session: Zahl vor dem Text',
    projectRowText(sessionsMetaText(1, 'läuft'), 0),
    '1 Session · läuft',
  ],
  [
    'eine erledigte Session ohne Text: nur die Zahl',
    projectRowText(sessionsMetaText(1, null), 0),
    '1 Session',
  ],
  [
    'mehrere Sessions mit Zahl im Text: nicht doppelt',
    projectRowText(sessionsMetaText(4, '4 Sessions · #4 läuft'), 2),
    '4 Sessions · #4 läuft · 2 Umsetzungen laufen',
  ],
  [
    'mehrere erledigte Sessions: Zahl allein',
    projectRowText(sessionsMetaText(3, null), 0),
    '3 Sessions',
  ],
  [
    'eine Session mit Umsetzung',
    projectRowText(sessionsMetaText(1, 'wartet auf deine Antwort'), 1),
    '1 Session · wartet auf deine Antwort · 1 Umsetzung läuft',
  ],
  [
    'Gast: Zahl aus der Meta-Zeile steht nicht doppelt',
    projectRowText(`Laptop · ${String(sessionsMetaText(4, '#4 läuft'))}`, 2),
    'Laptop · 4 Sessions · #4 läuft · 2 Umsetzungen laufen',
  ],
  [
    'Gast, eine Session',
    projectRowText(`Laptop · ${String(sessionsMetaText(1, 'läuft'))}`, 0),
    'Laptop · 1 Session · läuft',
  ],
  [
    'Gast nicht erreichbar: Text bleibt, Umsetzung angehängt',
    projectRowText('Laptop nicht erreichbar', 1),
    'Laptop nicht erreichbar · 1 Umsetzung läuft',
  ],
  ['Gast, nicht gehalten: Text bleibt', projectRowText('Frei · Laptop', 0), 'Frei · Laptop'],
  [
    'Host, geteiltes Vorhaben: Text der Fernsteuerung ohne Zahl',
    projectRowText('Gesteuert von Laptop', 0),
    'Gesteuert von Laptop',
  ],
  [
    'Host, freigegeben: Text bleibt',
    projectRowText('Für Gäste freigegeben', 0),
    'Für Gäste freigegeben',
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
