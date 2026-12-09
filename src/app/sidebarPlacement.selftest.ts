// Selbsttest der Platzierung in der Seitenleiste und der Beschriftungen des Masters:
// `node src/app/sidebarPlacement.selftest.ts` (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem
// Fehlschlag (ein Fehler am Ende). Node streicht die Typen; die geprüften Dateien importieren nur Typen.
import {
  BELOW_IMPLEMENTATION_STATES,
  isBelowImplementation,
  placeImplementations,
  shownSessions,
  type Hosted,
} from './sidebarPlacement.ts';
import {
  clockText,
  ICON,
  implementationIcon,
  isSettled,
  liveText,
  pauseChip,
  shownState,
  stationIcon,
  waitChip,
} from '../features/implementation/stationLive.ts';
import type { StationState } from '../lib/bindings/StationState.ts';
import type { StationView } from '../lib/bindings/StationView.ts';
import {
  masterMissingText,
  masterLeadsTitle,
  masterName,
  masterOf,
  returnsChip,
  returnsText,
  unfinishedLedBy,
} from '../features/implementation/masterTexts.ts';

function impl(id: string, master: string | null, isMissing: boolean = false): Hosted {
  return { id, masterSessionId: master, masterMissing: isMissing };
}

const MASTERS = new Set<string>(['m1', 'm2']);
const cases: { name: string; actual: string; expected: string }[] = [];

function check(name: string, actual: unknown, expected: unknown): void {
  cases.push({ name, actual: JSON.stringify(actual), expected: JSON.stringify(expected) });
}

function placed(implementations: Hosted[], masters: ReadonlySet<string> = MASTERS): unknown {
  const { under, inProject } = placeImplementations(implementations, masters);
  return {
    under: Object.fromEntries([...under].map(([key, list]) => [key, list.map((i) => i.id)])),
    inProject: inProject.map((i) => i.id),
  };
}

check('eine Umsetzung steht unter ihrem Master', placed([impl('a', 'm1')]), {
  under: { m1: ['a'] },
  inProject: [],
});
check(
  'zwei Umsetzungen eines Masters behalten die Reihenfolge, die eines anderen stehen unter ihm',
  placed([impl('a', 'm1'), impl('b', 'm2'), impl('c', 'm1')]),
  { under: { m1: ['a', 'c'], m2: ['b'] }, inProject: [] },
);
check('ohne Master bleibt die Umsetzung im Vorhaben', placed([impl('a', null)]), {
  under: {},
  inProject: ['a'],
});
check(
  'ein gelöschter Master (keine Session mehr) lässt sie im Vorhaben',
  placed([impl('a', 'gone')]),
  { under: {}, inProject: ['a'] },
);
check(
  'ein ausgefallener Master (masterMissing) lässt sie im Vorhaben, auch wenn seine Zeile da ist',
  placed([impl('a', 'm1', true), impl('b', 'm1')]),
  { under: { m1: ['b'] }, inProject: ['a'] },
);
check(
  'eine Station als Master steht nicht in der Menge: Umsetzung im Vorhaben',
  placed([impl('a', 'st')]),
  {
    under: {},
    inProject: ['a'],
  },
);

const sessions = ['s1', 's2', 's3', 's4', 's5', 'm1'].map((id) => ({ id }));
const base = {
  collapseFrom: 5,
  visibleCount: 3,
  showAll: false,
  pinnedIds: new Set<string>(),
  masterIds: new Set<string>(),
};
const ids = (list: { id: string }[]): string[] => list.map((s) => s.id);
check('ab fünf Sessions zeigt das Vorhaben die ersten drei', ids(shownSessions(sessions, base)), [
  's1',
  's2',
  's3',
]);
check(
  'ein weggeklappter Master bleibt sichtbar, damit seine Umsetzung nicht verschwindet',
  ids(shownSessions(sessions, { ...base, masterIds: new Set(['m1']) })),
  ['s1', 's2', 's3', 'm1'],
);
check(
  'angeheftete Sessions bleiben, „alle zeigen“ hebt das Kürzen auf',
  [
    ids(shownSessions(sessions, { ...base, pinnedIds: new Set(['s5']) })),
    ids(shownSessions(sessions, { ...base, showAll: true })).length,
  ],
  [['s1', 's2', 's3', 's5'], 6],
);
check(
  'vier Sessions werden nicht gekürzt',
  ids(shownSessions(sessions.slice(0, 4), base)).length,
  4,
);

check(
  'unter der Umsetzung stehen nur Stationen, die den Benutzer brauchen',
  BELOW_IMPLEMENTATION_STATES,
  ['asking', 'waitsForYou', 'error'],
);

type Facts = Pick<StationView, 'state' | 'live' | 'pause'>;
function station(state: StationState, live: StationState | null, quota?: number | null): Facts {
  return {
    state,
    live,
    pause: quota === undefined ? null : { reason: 'quota', resetsAt: quota },
  };
}
const otherPause: Facts['pause'] = { reason: 'other', resetsAt: null };

check(
  'eine fertige oder gemeldete Station steht unter der Umsetzung, wenn ihre Session fragt, wartet oder scheitert',
  [
    isBelowImplementation(station('done', 'asking')),
    isBelowImplementation(station('done', 'error')),
    isBelowImplementation(station('reported', 'waitsForYou')),
    isBelowImplementation(station('done', null)),
    isBelowImplementation(station('done', 'running')),
    isBelowImplementation(station('reported', 'waitsForQuota')),
    isBelowImplementation(station('running', null)),
    isBelowImplementation(station('asking', null)),
  ],
  [true, true, true, false, false, false, false, true],
);
check(
  'Text einer fertigen Station: läuft wieder, fragt dich, pausiert, Fehler',
  [
    liveText(station('done', 'running')),
    liveText(station('done', 'starting')),
    liveText(station('done', 'waitsForScript')),
    liveText(station('done', 'asking')),
    liveText(station('done', 'waitsForYou')),
    liveText(station('done', 'waitsForQuota')),
    liveText(station('done', 'error')),
    liveText(station('done', null)),
  ],
  [
    'fertig · läuft wieder',
    'fertig · läuft wieder',
    'fertig · läuft wieder',
    'fertig · fragt dich',
    'fertig · pausiert',
    'fertig · setzt automatisch fort',
    'fertig · Fehler',
    null,
  ],
);
check(
  'Text einer gemeldeten Station: pausiert und Fehler; sonst bleibt „gemeldet“',
  [
    liveText(station('reported', 'waitsForYou')),
    liveText(station('reported', 'error')),
    liveText(station('reported', 'running')),
    liveText(station('reported', null)),
  ],
  ['gemeldet · pausiert', 'gemeldet · Fehler', null, null],
);
check(
  'eine gemeldete Station mit scharfem Zeitgeber setzt automatisch fort, ohne Zeitgeber ist sie pausiert',
  [
    liveText(station('reported', 'waitsForQuota')),
    liveText(station('reported', 'waitsForYou')),
    liveText(station('waitsForQuota', null)),
  ],
  ['gemeldet · setzt automatisch fort', 'gemeldet · pausiert', null],
);
check(
  'eine pausierte Station, die auf dich wartet, sagt es und nennt „wartet auf dich“',
  [
    liveText({ ...station('waitsForYou', null), pause: otherPause }),
    liveText(station('waitsForYou', null)),
  ],
  ['pausiert · wartet auf dich', null],
);
check(
  'Symbol: fertig mit Session behält den Haken in ihrer Farbe, gemeldet zeigt das Symbol der Session',
  [
    shownState(station('done', 'running')),
    shownState(station('done', null)),
    shownState(station('reported', 'error')),
    shownState(station('running', null)),
  ],
  [
    { state: 'running', isChecked: true },
    { state: 'done', isChecked: false },
    { state: 'error', isChecked: false },
    { state: 'running', isChecked: false },
  ],
);
check(
  'Symbol der Station: fertig mit Session = Haken in ihrer Farbe, pausiert = Pausenzeichen, sonst das Symbol des Zustands',
  [
    stationIcon(station('done', 'error')),
    stationIcon(station('done', null)),
    stationIcon({ ...station('waitsForYou', null), pause: otherPause }),
    stationIcon(station('waitsForYou', null)),
    stationIcon(station('reported', 'running')),
  ],
  [
    { status: 'completed', tint: 'error' },
    { status: 'completed' },
    { status: 'paused' },
    { status: 'waiting' },
    { status: 'running' },
  ],
);
check(
  'Eckiges Symbol der Umsetzung: fertig mit Dringlichkeit = Haken in deren Farbe, sonst das Symbol der Dringlichkeit',
  [
    implementationIcon({ finishedAt: 5, urgency: 'error' }),
    implementationIcon({ finishedAt: 5, urgency: 'done' }),
    implementationIcon({ finishedAt: null, urgency: 'error' }),
  ],
  [{ status: 'completed', tint: 'error' }, { status: 'completed' }, { status: 'error' }],
);
check(
  'verworfen: Symbol neutral wie eine Pause (kein Haken, kein Fehler), Text und Zustand bleiben „verworfen“',
  [
    ICON.discarded,
    stationIcon(station('discarded', null)),
    liveText(station('discarded', null)),
    shownState(station('discarded', null)),
    isSettled('discarded'),
    isSettled('error'),
  ],
  ['paused', { status: 'paused' }, null, { state: 'discarded', isChecked: false }, true, false],
);
check(
  'eine Umsetzung mit verworfener und laufender Station zeigt „läuft“ und kein Fehlersymbol (Leiste und Kopf)',
  [
    implementationIcon({ finishedAt: null, urgency: 'running' }),
    implementationIcon({ finishedAt: 5, urgency: 'done' }),
    implementationIcon({ finishedAt: 5, urgency: 'discarded' }),
  ],
  [{ status: 'running' }, { status: 'completed' }, { status: 'completed', tint: 'paused' }],
);
check(
  'eine verworfene Station steht nicht unter der Umsetzung (der Kern zeigt sie ohne `live`)',
  [
    isBelowImplementation(station('discarded', null)),
    isBelowImplementation(station('error', null)),
    BELOW_IMPLEMENTATION_STATES.includes('discarded'),
  ],
  [false, true, false],
);
check(
  'Grund einer Pause: Kontingent mit Uhrzeit, ohne Zeit nur Kontingent, sonst kein Chip',
  [
    pauseChip(station('done', null, 1_700_000_000_000)),
    pauseChip(station('done', null, null)),
    pauseChip({ pause: otherPause }),
    pauseChip({ pause: null }),
  ],
  [`Kontingent bis ${clockText(1_700_000_000_000)}`, 'Kontingent', null, null],
);

const AT = 1_700_000_000_000;
type ChipFacts = Pick<StationView, 'state' | 'live' | 'pause' | 'restarting' | 'queuePosition'>;
function chipOf(
  facts: Facts,
  heldUntil: string | null = null,
  extra: Partial<ChipFacts> = {},
): unknown {
  return waitChip({ ...facts, restarting: false, queuePosition: null, ...extra }, heldUntil);
}
check(
  'Chip bei scharfem Zeitgeber: neutral „ab …“, auch hinter „gemeldet“ und „fertig“, nie bernsteinfarben',
  [
    chipOf(station('waitsForQuota', null, AT)),
    chipOf(station('reported', 'waitsForQuota', AT)),
    chipOf(station('done', 'waitsForQuota', AT)),
    chipOf(station('waitsForQuota', null, null)),
  ],
  [
    { text: `ab ${clockText(AT)}`, isWarn: false },
    { text: `ab ${clockText(AT)}`, isWarn: false },
    { text: `ab ${clockText(AT)}`, isWarn: false },
    null,
  ],
);
check(
  'Chip ohne Zeitgeber: bernsteinfarben „Kontingent bis …“, auch hinter „gemeldet“ und „fertig“',
  [
    chipOf(station('waitsForYou', null, AT)),
    chipOf(station('reported', 'waitsForYou', AT)),
    chipOf(station('done', 'waitsForYou', AT)),
    chipOf(station('waitsForYou', null, null)),
    chipOf(station('waitsForYou', null)),
    chipOf({ ...station('waitsForYou', null), pause: otherPause }),
  ],
  [
    { text: `Kontingent bis ${clockText(AT)}`, isWarn: true },
    { text: `Kontingent bis ${clockText(AT)}`, isWarn: true },
    { text: `Kontingent bis ${clockText(AT)}`, isWarn: true },
    { text: 'Kontingent', isWarn: true },
    null,
    null,
  ],
);
check(
  'Chip vom Halt: „ab …“ für eine bereite Station in der Warteschlange und einen Neustart, sonst keiner',
  [
    chipOf(station('ready', null), new Date(AT).toISOString(), { queuePosition: 1 }),
    chipOf(station('error', null), new Date(AT).toISOString(), { restarting: true }),
    chipOf(station('ready', null), new Date(AT).toISOString()),
    chipOf(station('error', null), new Date(AT).toISOString()),
    chipOf(station('ready', null), null, { queuePosition: 1 }),
  ],
  [
    { text: `ab ${clockText(AT)}`, isWarn: false },
    { text: `ab ${clockText(AT)}`, isWarn: false },
    null,
    null,
    null,
  ],
);

check(
  'Rückgaben „n von 3“, darüber hinaus (Benutzer ohne Grenze) nur n',
  [returnsText(1), returnsText(3), returnsText(4)],
  ['1 von 3', '3 von 3', '4'],
);
check(
  'Marke in der Zeitleiste',
  [returnsChip(2), returnsChip(5)],
  ['zurückgegeben 2/3', 'zurückgegeben 5'],
);
check('Name des Masters', masterName(1, 'Architekt'), '#1 Architekt');
check(
  'Master der Umsetzung: Name oder null, wenn es die Session nicht gibt',
  [
    masterOf({ masterSessionId: 'm1' }, [{ id: 'm1', number: 4, name: 'Recherche' }]),
    masterOf({ masterSessionId: 'x' }, [{ id: 'm1', number: 4, name: 'Recherche' }]),
    masterOf({ masterSessionId: null }, []),
  ],
  ['#4 Recherche', null, null],
);
const LEADING = [
  { id: 'a', masterSessionId: 'm1', finishedAt: null },
  { id: 'b', masterSessionId: 'm2', finishedAt: null },
  { id: 'c', masterSessionId: 'm3', finishedAt: 5 },
];
check(
  'Eine Session, die schon eine unfertige Umsetzung führt, ist im Picker gesperrt, auch nach dem Ende frei',
  [
    unfinishedLedBy(LEADING, 'm2', 'a')?.id,
    unfinishedLedBy(LEADING, 'm1', 'a')?.id,
    unfinishedLedBy(LEADING, 'm3', 'a')?.id,
    masterLeadsTitle('Release'),
  ],
  ['b', undefined, undefined, 'führt schon „Release“'],
);
check(
  'Warnung nennt den Master, wenn es ihn gibt',
  [
    masterMissingText('#1 Architekt').includes('#1 Architekt'),
    masterMissingText(null).includes('fehlt'),
  ],
  [true, true],
);

let failed = 0;
for (const { name, actual, expected } of cases) {
  const isPass: boolean = actual === expected;
  failed += isPass ? 0 : 1;
  console.log(
    `${isPass ? 'PASS' : 'FAIL'} ${name}${isPass ? '' : `\n  erwartet ${expected}\n  war      ${actual}`}`,
  );
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(cases.length)} Fällen gescheitert`);
}
