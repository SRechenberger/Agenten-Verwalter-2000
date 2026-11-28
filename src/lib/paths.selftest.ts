// Selbsttest von `joinPath`: `node src/lib/paths.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Fehlschlag wirft.
import { joinPath } from './paths.ts';

const CASES: { name: string; actual: () => unknown; expected: unknown }[] = [
  {
    name: 'windows_drive_folder_joins_with_backslash',
    actual: () => joinPath('C:\\Users\\a\\pad', 'sub/datei.txt'),
    expected: 'C:\\Users\\a\\pad\\sub\\datei.txt',
  },
  {
    name: 'unc_folder_joins_with_backslash',
    actual: () => joinPath('\\\\host\\share\\pad', 'datei.txt'),
    expected: '\\\\host\\share\\pad\\datei.txt',
  },
  {
    name: 'unix_folder_joins_with_slash',
    actual: () => joinPath('/home/a/pad', 'datei.txt'),
    expected: '/home/a/pad/datei.txt',
  },
  {
    name: 'relative_path_with_subfolder_keeps_slash_in_unix_folder',
    actual: () => joinPath('/home/a/pad', 'sub/tief/datei.txt'),
    expected: '/home/a/pad/sub/tief/datei.txt',
  },
];

let failed = 0;
for (const testCase of CASES) {
  const actual: string = JSON.stringify(testCase.actual());
  const expected: string = JSON.stringify(testCase.expected);
  if (actual === expected) {
    console.log(`PASS ${testCase.name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${testCase.name}: ${actual} != ${expected}`);
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
