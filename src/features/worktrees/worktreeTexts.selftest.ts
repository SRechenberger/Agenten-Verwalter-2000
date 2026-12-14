// Selbsttest der Texte der Worktrees: `node src/features/worktrees/worktreeTexts.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import {
  deletedText,
  gbText,
  lossText,
  needsBasePick,
  selectedBytes,
  shortFolder,
  sizeText,
  stateMarks,
  stateSentence,
  stationWorktreeText,
} from './worktreeTexts.ts';

const clean = { missing: false, dirtyFiles: 0, unpushedCommits: 0, pushed: false, merged: false };

const cases: { name: string; actual: () => unknown; expected: unknown }[] = [
  {
    name: 'worktree_size_has_one_decimal',
    actual: () => gbText(12_340_000_000),
    expected: '12,3 GB',
  },
  { name: 'worktree_size_zero', actual: () => gbText(0), expected: '0,0 GB' },
  { name: 'worktree_unmeasured_size_is_a_dash', actual: () => sizeText(undefined), expected: '—' },
  {
    name: 'worktree_in_the_repository_keeps_the_repository_before_it',
    actual: () => shortFolder('/home/x/Repo/.worktrees/feat-a'),
    expected: 'Repo/.worktrees/feat-a',
  },
  {
    name: 'worktree_in_the_repository_keeps_a_subfolder_behind_it',
    actual: () => shortFolder('C:\\work\\Repo\\.worktrees\\feat-a\\src-tauri\\target'),
    expected: 'Repo/.worktrees/feat-a/src-tauri/target',
  },
  {
    name: 'worktree_folder_is_shortened_at_wt',
    actual: () => shortFolder('/home/x/Repo-wt-feat-a'),
    expected: '…-wt-feat-a',
  },
  {
    name: 'worktree_subfolder_stays_behind_the_shortened_folder',
    actual: () => shortFolder('/home/x/Repo-wt-feat-a/src-tauri/target'),
    expected: '…-wt-feat-a/src-tauri/target',
  },
  {
    name: 'worktree_folder_without_wt_stays',
    actual: () => shortFolder('C:\\Users\\x\\Ordner\\'),
    expected: 'Ordner',
  },
  {
    name: 'worktree_clean_unpushed_has_one_mark',
    actual: () => stateSentence(clean),
    expected: 'sauber',
  },
  {
    name: 'worktree_dirty_and_unpushed_marks',
    actual: () => stateSentence({ ...clean, dirtyFiles: 2, unpushedCommits: 1 }),
    expected: '2 Dateien geändert · 1 Commit nicht gepusht',
  },
  {
    name: 'worktree_one_dirty_file_is_singular',
    actual: () => stateSentence({ ...clean, dirtyFiles: 1 }),
    expected: '1 Datei geändert',
  },
  {
    name: 'worktree_two_dirty_files_are_plural',
    actual: () => stateSentence({ ...clean, dirtyFiles: 2 }),
    expected: '2 Dateien geändert',
  },
  {
    name: 'worktree_unpushed_commits_plural',
    actual: () => stateSentence({ ...clean, unpushedCommits: 3 }),
    expected: '3 Commits nicht gepusht',
  },
  {
    name: 'worktree_merged_beats_pushed',
    actual: () => stateSentence({ ...clean, pushed: true, merged: true }),
    expected: 'sauber · gemergt',
  },
  {
    name: 'worktree_pushed_mark_needs_no_unpushed_commits',
    actual: () => stateMarks({ ...clean, pushed: true, unpushedCommits: 1 }).map((m) => m.text),
    expected: ['1 Commit nicht gepusht'],
  },
  {
    name: 'worktree_missing_folder_stands_alone',
    actual: () => stateSentence({ ...clean, missing: true, dirtyFiles: 4 }),
    expected: 'fehlt',
  },
  {
    name: 'worktree_cleanup_sum_counts_selected_only',
    actual: () =>
      gbText(
        selectedBytes(
          [
            { id: 'a', sizeBytes: 9_800_000_000 },
            { id: 'b', sizeBytes: 12_900_000_000 },
            { id: 'c' },
          ],
          new Set(['a', 'c']),
        ),
      ),
    expected: '9,8 GB',
  },
  {
    name: 'worktree_cleanup_sum_of_nothing_is_zero',
    actual: () => selectedBytes([{ id: 'a', sizeBytes: 5 }], new Set()),
    expected: 0,
  },
  {
    name: 'worktree_deleted_merged_branch_text',
    actual: () => deletedText('fix/x', true, 9_800_000_000),
    expected: 'Gelöscht · 9,8 GB frei · Branch fix/x gelöscht (gemergt)',
  },
  {
    name: 'worktree_deleted_pushed_branch_stays',
    actual: () => deletedText('fix/x', false, undefined),
    expected: 'Gelöscht · Branch fix/x bleibt (nur gepusht)',
  },
  {
    name: 'worktree_loss_text_names_files_and_commits',
    actual: () => lossText(2, 1),
    expected: '2 nicht committete Dateien und 1 nicht gepushten Commit',
  },
  {
    name: 'worktree_loss_text_one_file',
    actual: () => lossText(1, 0),
    expected: '1 nicht committete Datei',
  },
  {
    name: 'worktree_loss_text_commits_plural',
    actual: () => lossText(0, 3),
    expected: '3 nicht gepushte Commits',
  },
  {
    name: 'worktree_station_line_writes_by_default',
    actual: () => stationWorktreeText('/home/x/Repo-wt-feat-a', undefined),
    expected: 'Worktree: …-wt-feat-a · schreibt',
  },
  {
    name: 'worktree_station_line_reads_when_planned_read',
    actual: () => stationWorktreeText('/home/x/Repo-wt-feat-a', 'read'),
    expected: 'Worktree: …-wt-feat-a · liest',
  },
  {
    name: 'base_must_be_picked_without_default_when_bases_exist',
    actual: () => needsBasePick(undefined, ['origin/dev']),
    expected: true,
  },
  {
    name: 'base_needs_no_pick_with_default_or_without_bases',
    actual: () => [needsBasePick('origin/dev', ['origin/dev']), needsBasePick(undefined, [])],
    expected: [false, false],
  },
];

let failed = 0;
for (const { name, actual, expected } of cases) {
  const result: string = JSON.stringify(actual());
  if (result === JSON.stringify(expected)) {
    console.log(`PASS ${name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${name}: erwartet ${JSON.stringify(expected)}, bekommen ${result}`);
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(cases.length)} Fällen gescheitert`);
}
