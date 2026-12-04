// Selbsttest des Nachladens offener ignorierter Ordner: `node src/features/files/unloadedIgnored.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Fehler bei einem Fehlschlag.
import { unloadedIgnoredFolders } from './unloadedIgnored.ts';

let failed = 0;
function check(name: string, ok: boolean): void {
  if (!ok) {
    failed += 1;
  }
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}`);
}

const open = { kind: 'ignored', entryKey: '1', path: 'build', dir: true, open: true };
const closed = { ...open, open: false };

check(
  'offener ignorierter Ordner ohne Kinder wird geladen',
  JSON.stringify(unloadedIgnoredFolders([open], new Set())) === '[["1","build"]]',
);
check(
  'geschlossener ignorierter Ordner lädt nichts',
  unloadedIgnoredFolders([closed], new Set()).length === 0,
);
check(
  'bekannter Schlüssel (auch Fehler oder Laden) lädt nicht noch einmal',
  unloadedIgnoredFolders([open], new Set(['1|build'])).length === 0,
);
check(
  'ignorierte Datei und andere Zeilenarten laden nichts',
  unloadedIgnoredFolders(
    [
      { ...open, dir: false },
      { kind: 'dir', open: true },
    ],
    new Set(),
  ).length === 0,
);

if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
