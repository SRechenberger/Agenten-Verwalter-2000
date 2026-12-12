// Selbsttest der Zähler und der Größenanzeige: `node src/features/changes/changesScope.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Fehler bei einem Fehlschlag. Node streicht die Typen; die geprüften Dateien haben keine
// Laufzeit-Importe.
import { formatBytes, sizeFromKilobytes } from '../attachments/formatBytes.ts';
import { countChangedFiles } from './changesScope.ts';
import type { FileChange } from '../../lib/bindings/FileChange.ts';
import type { RepositoryChanges } from '../../lib/bindings/RepositoryChanges.ts';
import type { SessionChanges } from '../../lib/bindings/SessionChanges.ts';

let failed = 0;
function check(name: string, ok: boolean): void {
  if (!ok) {
    failed += 1;
  }
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}`);
}

const STAT = { added: 1, deleted: 0, kind: 'modified', binary: false };
function file(path: string, isChanged: boolean): FileChange {
  return { path, all: isChanged ? STAT : null } as unknown as FileChange;
}
function entry(group: string, files: FileChange[]): RepositoryChanges {
  return { group, files } as unknown as RepositoryChanges;
}
function changes(...repositories: RepositoryChanges[]): SessionChanges {
  return { repositories } as unknown as SessionChanges;
}

check(
  'ein Pfad in zwei Einträgen derselben Gruppe zählt einmal',
  countChangedFiles(changes(entry('g', [file('a.ts', true)]), entry('g', [file('a.ts', true)]))) ===
    1,
);
check(
  'zwei Gruppen zählen getrennt',
  countChangedFiles(
    changes(entry('g1', [file('a.ts', true)]), entry('g2', [file('a.ts', true)])),
  ) === 2,
);
check(
  'ohne Änderung ergibt sich 0',
  countChangedFiles(changes(entry('g', [file('a.ts', false)]))) === 0,
);

check('1023 Byte bleiben Byte', formatBytes(1023) === '1023 B');
check('1 048 550 Byte ergeben MB statt 1024 KB', formatBytes(1_048_550) === '1,0 MB');
check('1 048 576 Byte ergeben 1,0 MB', formatBytes(1_048_576) === '1,0 MB');
check(
  '1 048 550 Byte (eine Nachkommastelle) ergeben 1,0 MB',
  sizeFromKilobytes(1_048_550) === '1,0 MB',
);
check(
  '1 048 575 Byte (eine Nachkommastelle) ergeben 1,0 MB',
  sizeFromKilobytes(1_048_575) === '1,0 MB',
);
check(
  '1 048 576 Byte (eine Nachkommastelle) ergeben 1,0 MB',
  sizeFromKilobytes(1_048_576) === '1,0 MB',
);
check('1023 Byte als KB-Wert ergeben 1,0 KB', sizeFromKilobytes(1023) === '1,0 KB');
check('1 536 Byte ergeben 1,5 KB', sizeFromKilobytes(1536) === '1,5 KB');

if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
