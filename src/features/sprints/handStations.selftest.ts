// Selbsttest der Handstationen (Taiga 436): `node src/features/sprints/handStations.selftest.ts` (`pnpm selftest`).
import { RELEASED_TITLE, releaseRelayLine } from '../implementation/masterTexts.ts';
import { DEFAULT_HAND_STATIONS, handStationsText } from './sprintTexts.ts';

let failed = 0;
function check(name: string, actual: unknown, expected: unknown): void {
  const ok: boolean = JSON.stringify(actual) === JSON.stringify(expected);
  failed += ok ? 0 : 1;
  console.log(
    `${ok ? 'PASS' : 'FAIL'} ${name}${ok ? '' : `: ${JSON.stringify(actual)} ≠ ${JSON.stringify(expected)}`}`,
  );
}

check('die Auswahl steht auf „an den Nutzer weitergeben“', DEFAULT_HAND_STATIONS, 'forward');
check(
  'forward heißt „an den Nutzer weitergeben“',
  handStationsText('forward'),
  'an den Nutzer weitergeben',
);
check(
  'confirm heißt „automatisch bestätigen“',
  handStationsText('confirm'),
  'automatisch bestätigen',
);
check(
  'beim Sprint-Master liegt die Freigabe dort',
  releaseRelayLine({ holder: 'sprintMaster' }),
  'liegt beim Sprint-Master',
);
check(
  'Einstellung des Sprints',
  releaseRelayLine({ holder: 'user', forwardedBy: 'setting' }),
  'an dich weitergegeben: Einstellung des Sprints',
);
check(
  'vom Sprint-Master mit Notiz',
  releaseRelayLine({ holder: 'user', forwardedBy: 'sprintMaster', note: 'Test in der App' }),
  'an dich weitergegeben vom Sprint-Master: Test in der App',
);
check(
  'vom Sprint-Master ohne Notiz',
  releaseRelayLine({ holder: 'user', forwardedBy: 'sprintMaster' }),
  'an dich weitergegeben vom Sprint-Master',
);
check(
  'Sprint-Master nicht erreichbar',
  releaseRelayLine({ holder: 'user', forwardedBy: 'unreachable' }),
  'Sprint-Master nicht erreichbar, an dich weitergegeben',
);
check(
  'der Tooltip der Freigabe-Marke passt auch zur Befehls-Karte: „Erledigt“ oder ▶, kein „durch dich“',
  [
    RELEASED_TITLE.includes('„Erledigt“'),
    RELEASED_TITLE.includes('▶'),
    RELEASED_TITLE.includes('durch dich'),
  ],
  [true, true, false],
);

if (failed > 0) {
  process.exitCode = 1;
}
