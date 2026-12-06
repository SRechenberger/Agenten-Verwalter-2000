// Selbsttest der Texte des Knopfes „Ordner“: `node src/features/files/folderTexts.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag. Node streicht die Typen; die geprüfte Datei hat nur
// Typ-Importe.
import {
  folderCountText,
  folderOriginText,
  folderReachNote,
  isFolderRemovable,
  shortFolderPath,
} from './folderTexts.ts';
import type { FolderOrigin } from '../../lib/bindings/FolderOrigin.ts';

const ORIGINS: readonly FolderOrigin[] = [
  'user',
  'tool',
  'plan',
  'stationWorktree',
  'projectWorktree',
];

const cases: [string, string, string][] = [
  [
    'ohne Ordner bleibt der Hinweis der Session',
    folderReachNote(0),
    'Nur, was diese Session geändert hat.',
  ],
  [
    'ein Ordner steht in der Einzahl',
    folderReachNote(1),
    'Was diese Session geändert hat, dazu alles in ihrem Ordner.',
  ],
  [
    'drei Ordner nennen die Zahl',
    folderReachNote(3),
    'Was diese Session geändert hat, dazu alles in ihren 3 Ordnern.',
  ],
  ['bei 0 trägt der Knopf keine Zahl', folderCountText(0), ''],
  ['bei 1 trägt der Knopf die 1', folderCountText(1), '1'],
  ['bei 3 trägt der Knopf die 3', folderCountText(3), '3'],
  ['Herkunft user', folderOriginText('user'), 'du'],
  ['Herkunft tool', folderOriginText('tool'), 'Agent'],
  ['Herkunft plan', folderOriginText('plan'), 'Plan'],
  ['Herkunft stationWorktree', folderOriginText('stationWorktree'), 'Worktree der Station'],
  ['Herkunft projectWorktree', folderOriginText('projectWorktree'), 'Worktree des Vorhabens'],
  [
    'entfernbar sind user, tool und plan, keine Worktrees',
    ORIGINS.map((origin: FolderOrigin) => (isFolderRemovable(origin) ? 'ja' : 'nein')).join(','),
    'ja,ja,ja,nein,nein',
  ],
  ['kurzer Pfad bleibt ganz', shortFolderPath('/home/u/App/docs'), '/home/u/App/docs'],
  [
    'langer Pfad verliert den Anfang und behält das Ende',
    shortFolderPath('/home/u/.verwalter/workspaces/272b/App-wt-feat-ordner/src'),
    '…/workspaces/272b/App-wt-feat-ordner/src',
  ],
  [
    'zwei Ordner unter demselben Anfang bleiben unterscheidbar',
    [
      shortFolderPath('/home/u/.verwalter/workspaces/272b0235/scratch/repos/App/docs'),
      shortFolderPath('/home/u/.verwalter/workspaces/272b0235/scratch/repos/App-wt-feat-a'),
    ].join(' | '),
    '…kspaces/272b0235/scratch/repos/App/docs | …es/272b0235/scratch/repos/App-wt-feat-a',
  ],
  [
    'Worktrees mit gleichem Namensanfang bleiben unterscheidbar',
    [
      shortFolderPath('/home/srechenberger/Coding/Agenten-Verwalter-2000-wt-feat-ordner/src'),
      shortFolderPath('/home/srechenberger/Coding/Agenten-Verwalter-2000-wt-feat-ordner-ui/src'),
    ].join(' | '),
    '…enten-Verwalter-2000-wt-feat-ordner/src | …en-Verwalter-2000-wt-feat-ordner-ui/src',
  ],
  [
    'Windows-Pfad behält seine Trenner',
    shortFolderPath('C:\\Users\\someone\\Repos\\Agenten-Verwalter-2000-wt-feat-ordner\\src'),
    '…enten-Verwalter-2000-wt-feat-ordner\\src',
  ],
  [
    'ein einzelner Name über der Grenze verliert seinen Anfang',
    shortFolderPath('/' + 'x'.repeat(50) + 'ende', 20),
    '…xxxxxxxxxxxxxxxende',
  ],
  [
    'ein Emoji am Schnitt bleibt ganz oder fällt ganz weg',
    [
      shortFolderPath('/a/📁' + 'y'.repeat(8), 10),
      shortFolderPath('/a/📁' + 'y'.repeat(9), 10),
    ].join(' | '),
    '…📁yyyyyyyy | …yyyyyyyyy',
  ],
];

let failed = 0;
for (const [name, actual, expected] of cases) {
  const ok: boolean = actual === expected;
  failed += ok ? 0 : 1;
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${ok ? '' : `: ${actual} ≠ ${expected}`}`);
}
if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
