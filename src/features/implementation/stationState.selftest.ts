// Selbsttest von Ton, Text und Dringlichkeit einer verworfenen Station (Taiga 426):
// `node src/features/implementation/stationState.selftest.ts` (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1
// bei einem Fehlschlag. Node streicht die Typen; die geprüften Dateien importieren nur Typen und relative Pfade.
import { isStartFailure } from './commandStation.ts';
import { isSettled } from './stationLive.ts';
import {
  stateIcon,
  showsFailure,
  stateLabel,
  stationDot,
  stationGlyph,
  stationLabel,
  stationTone,
  stationUrgencyRank,
} from './stationState.ts';
import type { StationState } from '../../lib/bindings/StationState.ts';
import type { StationView } from '../../lib/bindings/StationView.ts';

type Facts = Pick<StationView, 'kind' | 'state' | 'live' | 'pause' | 'startError'>;
function station(state: StationState, startError: string | null = null): StationView {
  const facts: Facts = { kind: 'command', state, live: null, pause: null, startError };
  return facts as StationView;
}

const failed = 'Schritt 2: Exit 1';
const cases: [string, unknown, unknown][] = [
  [
    'verworfen und fertig sind abgeschlossen, alles andere ist offen',
    (['done', 'discarded', 'error', 'reported', 'running', 'pending'] as StationState[]).map(
      isSettled,
    ),
    [true, true, false, false, false, false],
  ],
  [
    'eine verworfene Station mit Fehlergrund bleibt neutral: Ton, Punkt, Text „verworfen“, kein Fehler',
    [
      stationTone(station('discarded', failed)),
      stationDot(station('discarded', failed)),
      stationLabel(station('discarded', failed)),
      isStartFailure(station('discarded', failed)),
    ],
    ['discarded', { tone: 'discarded', isChecked: false }, 'verworfen', false],
  ],
  [
    'verworfen geht vor dem Fehlergrund: kein Fehler, Zeichen „–“; im Zustand Fehler „!“ (Gegenprobe)',
    [
      showsFailure(station('discarded', 'Schritt 4: Exit 1')),
      stationGlyph(station('discarded', 'Schritt 4: Exit 1')),
      showsFailure(station('error', 'Schritt 4: Exit 1')),
      stationGlyph(station('error', 'Schritt 4: Exit 1')),
    ],
    [false, '–', true, '!'],
  ],
  [
    'eine Station im Fehler bleibt rot (Gegenprobe)',
    [stationTone(station('error', failed)), stationLabel(station('error', failed))],
    ['error', 'Fehler'],
  ],
  [
    'Dringlichkeit: verworfen ist die geringste, unter fertig',
    [
      stationUrgencyRank(station('discarded')) > stationUrgencyRank(station('done')),
      stationUrgencyRank(station('done')) > stationUrgencyRank(station('pending')),
      stationUrgencyRank(station('error')) < stationUrgencyRank(station('discarded')),
    ],
    [true, true, true],
  ],
  [
    'Name und Symbol des Zustands „verworfen“: neutral wie eine Pause',
    [stateLabel('discarded'), stateIcon('discarded')],
    ['verworfen', 'paused'],
  ],
];

let failures = 0;
for (const [name, actual, expected] of cases) {
  const isPass: boolean = JSON.stringify(actual) === JSON.stringify(expected);
  failures += isPass ? 0 : 1;
  console.log(
    `${isPass ? 'PASS' : 'FAIL'} ${name}${isPass ? '' : `\n  erwartet ${JSON.stringify(expected)}\n  war      ${JSON.stringify(actual)}`}`,
  );
}
if (failures > 0) {
  throw new Error(`${String(failures)} von ${String(cases.length)} Fällen gescheitert`);
}
