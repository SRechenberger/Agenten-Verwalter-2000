// Selbsttest der Reichweite von „Dateien“: `node src/features/files/filesReach.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag. Node streicht die Typen; die geprüfte Datei hat keine
// Laufzeit-Importe.
import { defaultChoice, effectiveChoice, reachOptions, resolveReach } from './filesReach.ts';
import type { ReachContext, ReachOption } from './filesReach.ts';

const SESSIONS = [
  { id: 's2', number: 2, name: 'Architekt' },
  { id: 's8', number: 8, name: 'Phase 7' },
  { id: 's9', number: 9, name: 'Phase 8' },
];
const IMPLEMENTATIONS = [
  { id: 'u1', name: '0.66 · Skins', anchorId: 's8' },
  { id: 'u2', name: '0.67 · Nachzug', anchorId: null },
];

function context(
  place: ReachContext['place'],
  baseId: string,
  implementationId: string | null,
): ReachContext {
  return { place, baseId, implementationId, sessions: SESSIONS, implementations: IMPLEMENTATIONS };
}

const inSession: ReachContext = context('session', 's9', null);
const inOverview: ReachContext = context('overview', 's9', null);
const inImplementation: ReachContext = context('implementation', 's8', 'u1');
const withoutImplementation: ReachContext = { ...inOverview, implementations: [] };

function labels(options: ReachOption[]): string {
  return options.map((option: ReachOption) => option.label).join(' | ');
}

function standardOf(options: ReachOption[]): string {
  return options
    .filter((option: ReachOption) => option.isDefault)
    .map((option: ReachOption) => option.label)
    .join();
}

const text = (value: unknown): string => JSON.stringify(value);

const cases: [string, string, string][] = [
  [
    'Ort Session: Standard ist diese Session',
    text(defaultChoice(inSession)),
    text({ kind: 'session', id: 's9' }),
  ],
  [
    'Ort Übersicht: Standard ist das ganze Vorhaben',
    text(defaultChoice(inOverview)),
    text({ kind: 'project' }),
  ],
  [
    'Ort Umsetzung: Standard ist diese Umsetzung',
    text(defaultChoice(inImplementation)),
    text({ kind: 'implementation', id: 'u1' }),
  ],
  [
    'Ort Session: Einträge Vorhaben, Umsetzung mit Anker, Sessions jüngste zuerst, die eigene heißt „Diese Session“',
    labels(reachOptions(inSession)),
    'Ganzes Vorhaben | Umsetzung · 0.66 · Skins | Diese Session · #9 | #8 Phase 7 | #2 Architekt',
  ],
  [
    'Ort Session: nur die eigene Session ist Standard',
    standardOf(reachOptions(inSession)),
    'Diese Session · #9',
  ],
  [
    'Ort Übersicht: eine Session heißt „#n Name“',
    labels(reachOptions(inOverview)).split(' | ')[2] ?? '',
    '#9 Phase 8',
  ],
  [
    'Ort Übersicht: nur das ganze Vorhaben ist Standard',
    standardOf(reachOptions(inOverview)),
    'Ganzes Vorhaben',
  ],
  [
    'Ort Umsetzung: nur diese Umsetzung ist Standard',
    standardOf(reachOptions(inImplementation)),
    'Umsetzung · 0.66 · Skins',
  ],
  [
    'Vorhaben ohne Umsetzung: kein Eintrag „Umsetzung“',
    labels(reachOptions(withoutImplementation)),
    'Ganzes Vorhaben | #9 Phase 8 | #8 Phase 7 | #2 Architekt',
  ],
  [
    'mehrere Umsetzungen: nur die mit Anker stehen im Wähler',
    reachOptions(inOverview)
      .filter((option: ReachOption) => option.group === 'Umsetzungen')
      .length.toString(),
    '1',
  ],
  [
    'Auflösung Ganzes Vorhaben: Reichweite project über die Basis-Session',
    text(resolveReach({ kind: 'project' }, inOverview)),
    text({ reach: 'project', anchorId: 's9' }),
  ],
  [
    'Auflösung Umsetzung: Reichweite implementation über ihren Anker',
    text(resolveReach({ kind: 'implementation', id: 'u1' }, inSession)),
    text({ reach: 'implementation', anchorId: 's8' }),
  ],
  [
    'Auflösung Session: Reichweite session über genau diese Session',
    text(resolveReach({ kind: 'session', id: 's2' }, inOverview)),
    text({ reach: 'session', anchorId: 's2' }),
  ],
  [
    'gewählte Umsetzung ohne Anker fällt auf den Standard des Ortes zurück',
    text(effectiveChoice({ kind: 'implementation', id: 'u2' }, inOverview)),
    text({ kind: 'project' }),
  ],
  [
    'gewählte Session, die es nicht mehr gibt, fällt auf den Standard zurück',
    text(effectiveChoice({ kind: 'session', id: 'gone' }, inSession)),
    text({ kind: 'session', id: 's9' }),
  ],
  [
    'eine noch vorhandene Wahl bleibt',
    text(effectiveChoice({ kind: 'session', id: 's2' }, inOverview)),
    text({ kind: 'session', id: 's2' }),
  ],
  [
    'ohne Wahl gilt der Standard',
    text(effectiveChoice(null, inImplementation)),
    text({ kind: 'implementation', id: 'u1' }),
  ],
];

let failed = 0;
for (const [name, actual, expected] of cases) {
  const ok: boolean = actual === expected;
  failed += ok ? 0 : 1;
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${ok ? '' : `: ${actual} ≠ ${expected}`}`);
}
if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
