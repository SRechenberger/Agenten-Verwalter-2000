// Selbsttest der Anzeige eines Ordners für Artefakte: `node src/features/settings/folderName.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import { folderLabel } from './folderName.ts';

let failed = 0;
function check(name: string, folder: string, name_: string, path: string | null): void {
  const got = folderLabel(folder);
  const isOk: boolean = got.name === name_ && got.path === path;
  if (!isOk) {
    failed += 1;
  }
  console.log(`${isOk ? 'PASS' : 'FAIL'} ${name}${isOk ? '' : ` — ${JSON.stringify(got)}`}`);
}

check('die_unix_wurzel_steht_nur_einmal', '/', '/', null);
check('ein_laufwerk_mit_backslash_steht_nur_einmal', 'C:\\', 'C:\\', null);
check('ein_laufwerk_mit_schraegstrich_steht_nur_einmal', 'C:/', 'C:/', null);
check('ein_unix_ordner_zeigt_name_und_pfad', '/home/x', 'x', '/home/x');
check('ein_schluss_schraegstrich_aendert_den_namen_nicht', '/home/x/', 'x', '/home/x/');
check('ein_windows_ordner_zeigt_name_und_pfad', 'C:\\Users\\x', 'x', 'C:\\Users\\x');
check(
  'ein_unc_pfad_zeigt_den_letzten_bestandteil',
  '\\\\server\\share\\x',
  'x',
  '\\\\server\\share\\x',
);

if (failed > 0) {
  throw new Error(`${String(failed)} Fälle gescheitert`);
}
