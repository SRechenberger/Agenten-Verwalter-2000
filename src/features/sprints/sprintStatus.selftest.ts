// Selbsttest der Sprint-Oberfläche (ADR 084, Taiga 353): `node src/features/sprints/sprintStatus.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag. Node streicht die Typen; die geprüfte
// Datei importiert nur Typen.
import {
  delayOf,
  delayText,
  periodFullText,
  periodText,
  progressLong,
  progressShort,
  isSprintExpanded,
  projectsUnderSprints,
  sprintButtons,
  sprintPhase,
  sprintProgress,
  sprintScopes,
  projectsOfSprint,
  todayOf,
  underSprintIds,
  type SprintPlan,
} from './sprintStatus.ts';
import {
  bulkCounts,
  canResume,
  folderCount,
  folderName,
  sprintFolder,
  visibleTasks,
} from '../dashboard/postfach.ts';
import { parallelFromText, parallelText } from './sprintTexts.ts';
import { isMasterAlarming, masterStateText, projectRowText, progressOf } from './projectStation.ts';
import type { DashboardTask } from '@/lib/bindings/DashboardTask';
import type { Sprint } from '@/lib/bindings/Sprint';

function sprint(extra: Partial<Sprint> = {}): Sprint {
  return {
    id: 'sp1',
    title: 'Release 0.81.0',
    goal: 'Endpunkte und Sprint',
    startsOn: '2026-11-30',
    endsOn: '2026-12-07',
    parallelMax: 3,
    handStations: 'forward',
    paused: false,
    started: true,
    workspace: '/w',
    masterSessionId: 'm1',
    implementationId: 'i1',
    createdAt: '2026-11-30T00:00:00Z',
    finishedAt: null,
    cancelledAt: null,
    ...extra,
  };
}

function station(childProjectId: string | null): SprintPlan['phases'][number]['stations'][number] {
  return { project: childProjectId === null ? null : { childProjectId } };
}

function implementation(
  sprintId: string | null,
  children: (string | null)[],
  done = 0,
): SprintPlan & { stationsDone: number; stationsTotal: number } {
  return {
    sprintId,
    stationsDone: done,
    stationsTotal: children.length,
    phases: [{ stations: children.map(station) }],
  };
}

function card(id: string, projectId: string): DashboardTask {
  return {
    id,
    kind: 'asks',
    blocking: false,
    since: 0,
    title: id,
    projectId,
    projectName: projectId,
    groupName: null,
    sessionId: `s-${id}`,
    sessionNumber: 1,
    sessionTitle: null,
    implementationId: null,
    implementationName: null,
    stationId: null,
    stationLabel: null,
    requestId: null,
    entry: null,
    released: false,
    offer: null,
    link: null,
    reported: false,
    seenAt: null,
  };
}

const waitingTask: DashboardTask = { ...card('x', 'sp1'), kind: 'paused', sessionId: 'sx' };
const freeTask: DashboardTask = { ...card('y', 'sp1'), kind: 'paused', sessionId: 'sy' };
const paused: DashboardTask[] = [waitingTask, freeTask];
const waitsFor = (sessionId: string): boolean => sessionId === 'sx';

const scopes = sprintScopes([sprint()], [implementation('sp1', ['p1', 'p2'])]);
const cards: DashboardTask[] = [
  card('a', 'sp1'),
  card('b', 'p1'),
  card('c', 'p2'),
  card('d', 'p9'),
];

const cases: [string, unknown, unknown][] = [
  // Verzug aus Zeitraum und heutigem Datum
  [
    'Verzug: vor dem Beginn zählt die Tage bis zum Start',
    delayOf(sprint(), '2026-11-28'),
    { kind: 'before', days: 2 },
  ],
  [
    'Verzug: am Starttag ist der Sprint im Zeitraum',
    delayOf(sprint(), '2026-11-30'),
    { kind: 'inRange', daysLeft: 7 },
  ],
  [
    'Verzug: am Endtag bleibt er im Zeitraum, 0 Tage übrig',
    delayOf(sprint(), '2026-12-07'),
    { kind: 'inRange', daysLeft: 0 },
  ],
  [
    'Verzug: einen Tag nach dem Ende ist er überzogen',
    delayOf(sprint(), '2026-12-08'),
    { kind: 'overdue', days: 1 },
  ],
  [
    'Verzug: über den Monatswechsel gezählt',
    delayOf(sprint({ endsOn: '2026-11-30' }), '2026-12-02'),
    { kind: 'overdue', days: 2 },
  ],
  [
    'Verzug: ohne Ende nie überzogen',
    delayOf(sprint({ endsOn: null }), '2027-03-01'),
    { kind: 'inRange', daysLeft: null },
  ],
  [
    'Verzug: ohne Zeitraum keiner',
    delayOf(sprint({ startsOn: null, endsOn: null }), '2026-12-08'),
    { kind: 'none' },
  ],
  [
    'Verzug: abgebrochener Sprint hat keinen',
    delayOf(sprint({ cancelledAt: 'x' }), '2026-12-08'),
    { kind: 'none' },
  ],
  [
    'Verzug: abgeschlossener Sprint hat keinen',
    delayOf(sprint({ finishedAt: 'x' }), '2026-12-08'),
    { kind: 'none' },
  ],
  [
    'Verzug: ungültiges Datum gibt keinen',
    delayOf(sprint({ endsOn: 'bald' }), '2026-12-08'),
    { kind: 'inRange', daysLeft: null },
  ],
  ['Text: 1 Tag Verzug', delayText({ kind: 'overdue', days: 1 }), '1 Tag Verzug'],
  ['Text: 3 Tage Verzug', delayText({ kind: 'overdue', days: 3 }), '3 Tage Verzug'],
  ['Text: beginnt morgen', delayText({ kind: 'before', days: 1 }), 'beginnt morgen'],
  ['Text: beginnt in 2 Tagen', delayText({ kind: 'before', days: 2 }), 'beginnt in 2 Tagen'],
  ['Text: noch 5 Tage', delayText({ kind: 'inRange', daysLeft: 5 }), 'noch 5 Tage'],
  ['Text: endet heute', delayText({ kind: 'inRange', daysLeft: 0 }), 'endet heute'],
  ['Text: ohne Ende nichts', delayText({ kind: 'inRange', daysLeft: null }), ''],
  ['Text: ohne Zeitraum nichts', delayText({ kind: 'none' }), ''],
  ['heute: Ortszeit als YYYY-MM-DD', todayOf(new Date(2026, 0, 5, 23, 59)), '2026-01-05'],
  ['Zeitraum: kurz', periodText(sprint()), '30.11.–07.12.'],
  ['Zeitraum: nur Start', periodText(sprint({ endsOn: null })), 'ab 30.11.'],
  ['Zeitraum: nur Ende', periodText(sprint({ startsOn: null })), 'bis 07.12.'],
  ['Zeitraum: ohne Angabe leer', periodText(sprint({ startsOn: null, endsOn: null })), ''],
  ['Zeitraum: lang mit Jahr', periodFullText(sprint()), '30.11.2026 – 07.12.2026'],
  // Fortschritt „n von m“
  [
    'Fortschritt: angenommene von allen Sprint-Stationen',
    sprintProgress(implementation('sp1', ['a', 'b', 'c', 'd', 'e'], 2)),
    { done: 2, total: 5 },
  ],
  ['Fortschritt: ohne Umsetzung keiner', sprintProgress(null), null],
  ['Fortschritt: kurz in der Leiste „2/5“', progressShort({ done: 2, total: 5 }), '2/5'],
  ['Fortschritt: ohne Stationen leer in der Leiste', progressShort({ done: 0, total: 0 }), ''],
  [
    'Fortschritt: lang im Kopf „2 von 5 angenommen“',
    progressLong({ done: 2, total: 5 }),
    '2 von 5 angenommen',
  ],
  ['Fortschritt: Karte der Station „7 von 16“', progressOf({ done: 7, total: 16 }), '7 von 16'],
  ['Fortschritt: Karte ohne Vorhaben-Station „–“', progressOf(null), '–'],
  // Zustände und Knöpfe
  ['Zustand: nicht gestartet ist in Planung', sprintPhase(sprint({ started: false })), 'planning'],
  ['Zustand: gestartet läuft', sprintPhase(sprint()), 'running'],
  ['Zustand: pausiert', sprintPhase(sprint({ paused: true })), 'paused'],
  [
    'Zustand: abgebrochen geht vor abgeschlossen',
    sprintPhase(sprint({ cancelledAt: 'x', finishedAt: 'y' })),
    'cancelled',
  ],
  [
    'Knöpfe: ▶ steht nur vor dem Start',
    sprintButtons(sprint({ started: false }), true),
    { start: true, pause: false, resume: false, cancel: true },
  ],
  [
    'Knöpfe: ▶ fehlt, wenn die Umsetzung keine Station startet',
    sprintButtons(sprint({ started: false }), false),
    { start: false, pause: false, resume: false, cancel: true },
  ],
  [
    'Knöpfe: nach dem Start Pausieren statt ▶',
    sprintButtons(sprint(), true),
    { start: false, pause: true, resume: false, cancel: true },
  ],
  [
    'Knöpfe: pausiert zeigt Fortsetzen',
    sprintButtons(sprint({ paused: true }), true),
    { start: false, pause: false, resume: true, cancel: true },
  ],
  [
    'Knöpfe: abgebrochener Sprint hat keinen',
    sprintButtons(sprint({ cancelledAt: 'x' }), true),
    { start: false, pause: false, resume: false, cancel: false },
  ],
  [
    'Knöpfe: abgeschlossener Sprint hat keinen',
    sprintButtons(sprint({ finishedAt: 'x' }), true),
    { start: false, pause: false, resume: false, cancel: false },
  ],
  // „Fortsetzen“ bei einer Session, deren Nachricht auf einen Platz wartet
  [
    'Fortsetzen: eine pausierte Session ohne wartende Nachricht darf fortsetzen',
    canResume(freeTask, waitsFor),
    true,
  ],
  [
    'Fortsetzen: wartet ihre Nachricht auf einen Platz, gibt es kein Fortsetzen',
    canResume(waitingTask, waitsFor),
    false,
  ],
  [
    'Fortsetzen: ohne Wissen über die Warteschlange bleibt es wie bisher',
    canResume(waitingTask),
    true,
  ],
  [
    'Fortsetzen: die Sammelaktion zählt die wartende Session nicht mit',
    bulkCounts(paused, waitsFor).resume,
    1,
  ],
  // Eingaben und Karte der Sprint-Station
  ['Parallel max.: leer heißt unbegrenzt', parallelFromText('  '), { value: null, invalid: false }],
  ['Parallel max.: eine ganze Zahl ab 1', parallelFromText(' 3 '), { value: 3, invalid: false }],
  ['Parallel max.: 0 ist ungültig', parallelFromText('0'), { value: null, invalid: true }],
  [
    'Parallel max.: Text und Bruch sind ungültig',
    [parallelFromText('drei').invalid, parallelFromText('2,5').invalid],
    [true, true],
  ],
  ['Parallel max.: Anzeige „unbegrenzt“ ohne Zahl', parallelText(null), 'unbegrenzt'],
  ['Master: arbeitet', masterStateText('running'), 'Master arbeitet'],
  ['Master: ruht nach dem Abschluss', masterStateText('completed'), 'Master ruht'],
  ['Master: ohne Session „–“', masterStateText(null), '–'],
  [
    'Master: im Fehler fällt auf, sonst nicht',
    [isMasterAlarming('error'), isMasterAlarming('running')],
    [true, false],
  ],
  ['Karte: „n von m“ des Vorhabens', progressOf({ done: 12, total: 20 }), '12 von 20'],
  [
    'Zeile: Vorhaben, Fortschritt und Master',
    projectRowText({
      name: 'Endpunkte',
      childProjectId: 'p1',
      progress: { done: 12, total: 20 },
      masterState: 'running',
    }),
    'Endpunkte · 12 von 20 · Master arbeitet',
  ],
  [
    'Zeile: vor dem Start nur der Name des Vorhabens',
    projectRowText({ name: 'Endpunkte', childProjectId: null, progress: null, masterState: null }),
    'Endpunkte',
  ],
  // Platzierung L-A
  [
    'Platzierung L-A: Vorhaben des offenen Sprints stehen unter ihm, in Plan-Reihenfolge',
    [...projectsUnderSprints([sprint()], [implementation('sp1', ['p2', null, 'p1'])])],
    [['sp1', ['p2', 'p1']]],
  ],
  [
    'Platzierung L-A: nach dem Abschluss rücken die Vorhaben in die allgemeine Liste',
    [...projectsUnderSprints([sprint({ finishedAt: 'x' })], [implementation('sp1', ['p1'])])],
    [],
  ],
  [
    'Platzierung L-A: nach dem Abbruch rücken die Vorhaben in die allgemeine Liste',
    [...projectsUnderSprints([sprint({ cancelledAt: 'x' })], [implementation('sp1', ['p1'])])],
    [],
  ],
  [
    'Platzierung L-A: nach dem Abbruch bleibt die Zeile des Sprints, ohne Vorhaben darunter',
    [
      ...projectsOfSprint(
        projectsUnderSprints([sprint({ cancelledAt: 'x' })], [implementation('sp1', ['p1'])]),
        'sp1',
      ),
    ],
    [],
  ],
  [
    'Platzierung L-A: eine Station ohne Vorhaben und die Umsetzung eines anderen Sprints zählen nicht',
    [
      ...projectsUnderSprints(
        [sprint()],
        [implementation('sp1', [null]), implementation('sp2', ['p9'])],
      ),
    ],
    [['sp1', []]],
  ],
  [
    'Platzierung L-A: dasselbe Vorhaben steht nur einmal',
    [...underSprintIds(projectsUnderSprints([sprint()], [implementation('sp1', ['p1', 'p1'])]))],
    ['p1'],
  ],
  // Ordner im Postfach mit Zahlen
  [
    'Postfach: der Ordner zählt Sprint-Master und die Karten seiner Vorhaben, nicht fremde',
    folderCount(cards, sprintFolder('sp1'), scopes),
    3,
  ],
  [
    'Postfach: die Liste des Ordners nennt dieselben Karten',
    visibleTasks(cards, sprintFolder('sp1'), '', scopes).map((c: DashboardTask) => c.id),
    ['a', 'b', 'c'],
  ],
  [
    'Postfach: der Ordner des Sprints zählt auch die Karten seines Ablaufs (bereit zum Start, durch dich)',
    folderCount(
      [...cards, { ...card('f', 'sp1'), kind: 'ready', implementationId: 'i1', stationId: 'st1' }],
      sprintFolder('sp1'),
      scopes,
    ),
    4,
  ],
  [
    'Postfach: ohne Wissen über den Sprint ist der Ordner leer',
    folderCount(cards, sprintFolder('sp1')),
    0,
  ],
  [
    'Postfach: der Ordner heißt wie der Sprint',
    folderName(sprintFolder('sp1'), [], [], [sprint()]),
    'Release 0.81.0',
  ],
  [
    'Postfach: ein unbekannter Sprint hat keinen Namen',
    folderName(sprintFolder('sp7'), [], [], [sprint()]),
    null,
  ],
  // Ordner im Postfach
  [
    'Postfach: der Ordner des Sprints umfasst Sprint-Master und seine Vorhaben, auch nach dem Abschluss',
    [
      ...(sprintScopes([sprint({ finishedAt: 'x' })], [implementation('sp1', ['p1', 'p2'])]).get(
        'sp1',
      ) ?? []),
    ],
    ['sp1', 'p1', 'p2'],
  ],
  ['Leiste: ein laufender Sprint steht offen', isSprintExpanded(sprint(), undefined, false), true],
  [
    'Leiste: ein pausierter und ein geplanter Sprint stehen offen',
    [
      isSprintExpanded(sprint({ paused: true }), undefined, false),
      isSprintExpanded(sprint({ started: false }), undefined, false),
    ],
    [true, true],
  ],
  [
    'Leiste: ein abgeschlossener Sprint steht eingeklappt',
    isSprintExpanded(sprint({ finishedAt: 'x' }), undefined, false),
    false,
  ],
  [
    'Leiste: ein abgebrochener Sprint steht eingeklappt',
    isSprintExpanded(sprint({ cancelledAt: 'x' }), undefined, false),
    false,
  ],
  [
    'Leiste: der Chevron klappt den Master eines abgeschlossenen Sprints auf und wieder zu',
    [
      isSprintExpanded(sprint({ finishedAt: 'x' }), true, false),
      isSprintExpanded(sprint({ finishedAt: 'x' }), false, true),
    ],
    [true, false],
  ],
  [
    'Leiste: die offene Session unter einem abgeschlossenen Sprint hält ihn ohne Wahl aufgeklappt',
    isSprintExpanded(sprint({ cancelledAt: 'x' }), undefined, true),
    true,
  ],
  [
    'Leiste: ein offener Sprint lässt sich nicht einklappen',
    isSprintExpanded(sprint(), false, false),
    true,
  ],
  [
    'Zeile des Masters: „asking“ heißt „Master fragt dich“',
    masterStateText('asking'),
    'Master fragt dich',
  ],
];

let failed = 0;
for (const [name, actual, expected] of cases) {
  const ok: boolean = JSON.stringify(actual) === JSON.stringify(expected);
  failed += ok ? 0 : 1;
  console.log(
    `${ok ? 'PASS' : 'FAIL'} ${name}${ok ? '' : `: ${JSON.stringify(actual)} ≠ ${JSON.stringify(expected)}`}`,
  );
}
if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
