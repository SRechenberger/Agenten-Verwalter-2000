// Selbsttest der Auflösung eines Dateilinks: `node src/features/files/resolveLink.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Fehler bei einem Fehlschlag. Node streicht die Typen; die geprüfte Datei hat keine
// Laufzeit-Importe.
import { resolvePendingLink } from './resolveLink.ts';
import type { LinkGroup } from './resolveLink.ts';

const GROUP: LinkGroup = { entries: [{ key: 'e1' }], files: [], byPath: new Map(), anchorKey: '' };
const NAMED: LinkGroup = {
  entries: [{ key: 'e2' }],
  files: [{ path: 'src/a.ts' }],
  byPath: new Map(),
  anchorKey: '',
};

let failed = 0;
function check(name: string, ok: boolean): void {
  if (!ok) {
    failed += 1;
  }
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}`);
}

const view = { kind: 'view', key: 'e1', path: 'x.ts', line: null } as const;
const missingView = { kind: 'view', key: 'e9', path: 'x.ts', line: 3 } as const;

check(
  'Schlüssel in der gezeigten Reichweite: öffnen',
  resolvePendingLink(view, [GROUP], new Map(), false).kind === 'open',
);
check(
  'Schlüssel nicht in der Reichweite, Reichweite nicht das Vorhaben: umschalten',
  resolvePendingLink(missingView, [GROUP], new Map(), false).kind === 'widen',
);
check(
  'Schlüssel nicht in der Reichweite, Reichweite ist das Vorhaben: fehlt',
  resolvePendingLink(missingView, [GROUP], new Map(), true).kind === 'missing',
);
check(
  'Name nicht in der Reichweite, Reichweite nicht das Vorhaben: umschalten',
  resolvePendingLink({ kind: 'name', name: 'zzz.ts' }, [NAMED], new Map(), false).kind === 'widen',
);
check(
  'Name nicht im Vorhaben: fehlt',
  resolvePendingLink({ kind: 'name', name: 'zzz.ts' }, [NAMED], new Map(), true).kind === 'missing',
);
check(
  'Name in der Reichweite einmal: öffnen',
  resolvePendingLink({ kind: 'name', name: 'a.ts' }, [NAMED], new Map(), false).kind === 'open',
);

if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
