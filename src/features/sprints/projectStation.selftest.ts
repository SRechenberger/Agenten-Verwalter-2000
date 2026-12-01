// Selbsttest der Sprint-Station (Fix-Runde 3): `node src/features/sprints/projectStation.selftest.ts` (`pnpm selftest`).
import { agentSessionId, showsStatusChip } from './projectStation.ts';

let failed = 0;
function check(name: string, actual: unknown, expected: unknown): void {
  const ok: boolean = JSON.stringify(actual) === JSON.stringify(expected);
  failed += ok ? 0 : 1;
  console.log(
    `${ok ? 'PASS' : 'FAIL'} ${name}${ok ? '' : `: ${JSON.stringify(actual)} ≠ ${JSON.stringify(expected)}`}`,
  );
}

check('eine gewöhnliche Station nennt ihre Session', agentSessionId({ sessionId: 's1' }), 's1');
check(
  'eine Station ohne Session nennt keine',
  agentSessionId({ sessionId: null, project: null }),
  null,
);
check(
  'eine Sprint-Station nennt die Session des Kind-Masters',
  agentSessionId({ sessionId: null, project: { childMasterSessionId: 'm1' } }),
  'm1',
);
check(
  'eine Sprint-Station ohne Kind-Master nennt keine Session',
  agentSessionId({ sessionId: null, project: { childMasterSessionId: null } }),
  null,
);
check('die Sprint-Ansicht zeigt keinen Chip der Umsetzung', showsStatusChip(true), false);
check('die gewöhnliche Umsetzung zeigt ihren Chip', showsStatusChip(false), true);
if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
