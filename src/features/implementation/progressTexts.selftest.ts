// Selbsttest der Marke einer Plan-Änderung und der Fortschrittszeile (Nachprüfung des Sprints, B2, B5):
// `node src/features/implementation/progressTexts.selftest.ts` (`pnpm selftest`). Je Fall `PASS`/`FAIL`,
// Exit 1 bei einem Fehlschlag. Node streicht die Typen; die geprüfte Datei importiert nur Typen.
import { changeMarkerText, progressLine } from './progressTexts.ts';

const running = { stationsDone: 2, stationsTotal: 5, finishedAt: null, cancelledAt: null };

const cases: [string, boolean][] = [
  [
    'eine übernommene Änderung heißt „von dir übernommen“',
    changeMarkerText(3, false) === 'Plan geändert · aus #3 · von dir übernommen',
  ],
  [
    'ohne Angabe gilt „von dir übernommen“',
    changeMarkerText(3) === 'Plan geändert · aus #3 · von dir übernommen',
  ],
  [
    'eine Änderung im Sprint heißt „im Sprint sofort übernommen“',
    changeMarkerText(3, true) === 'Plan geändert · aus #3 · im Sprint sofort übernommen',
  ],
  [
    'ohne Session-Nummer entfällt „aus #“',
    changeMarkerText(0, true) === 'Plan geändert · im Sprint sofort übernommen',
  ],
  ['eine laufende Umsetzung ist nicht fertig', progressLine(running) === '2 von 5 fertig'],
  [
    'eine beendete Umsetzung ist fertig',
    progressLine({ ...running, finishedAt: 9 }) === '2 von 5 fertig · Umsetzung fertig',
  ],
  [
    'eine abgebrochene Umsetzung ist nicht fertig',
    progressLine({ ...running, finishedAt: 9, cancelledAt: 9 }) === '2 von 5 fertig',
  ],
];

let failed = 0;
for (const [name, ok] of cases) {
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}`);
  if (!ok) {
    failed += 1;
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(cases.length)} Fällen gescheitert`);
}
