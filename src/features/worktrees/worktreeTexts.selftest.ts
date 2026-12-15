// Selbsttest der Texte der Worktrees: `node src/features/worktrees/worktreeTexts.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import {
  deletedText,
  gbText,
  isStockLocked,
  isStockPreselected,
  lossText,
  needsBasePick,
  selectedBytes,
  shortFolder,
  sizeText,
  stateMarks,
  stateSentence,
  stationWorktreeText,
  stockDeleteLabel,
  stockFailedPaths,
  stockNote,
  stockStatusLine,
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
    name: 'stock_clean_and_merged_is_preselected_and_free',
    actual: (): boolean[] => {
      const state = { ...clean, merged: true, pushed: true };
      return [isStockPreselected(state), isStockLocked(state)];
    },
    expected: [true, false],
  },
  {
    name: 'stock_clean_but_not_merged_is_free_and_not_preselected',
    actual: () => [isStockPreselected(clean), isStockLocked(clean)],
    expected: [false, false],
  },
  {
    name: 'stock_with_unsaved_files_is_locked_and_never_preselected',
    actual: (): boolean[] => {
      const state = { ...clean, dirtyFiles: 2, merged: true };
      return [isStockPreselected(state), isStockLocked(state)];
    },
    expected: [false, true],
  },
  {
    name: 'stock_without_a_folder_is_not_preselected',
    actual: () => isStockPreselected({ ...clean, missing: true, merged: true }),
    expected: false,
  },
  {
    name: 'stock_note_names_the_state_and_the_hint_for_unsaved_files',
    actual: () => [
      stockNote({ ...clean, merged: true }),
      stockNote(clean),
      stockNote({ ...clean, dirtyFiles: 1 }),
      stockNote({ ...clean, dirtyFiles: 2 }),
    ],
    expected: [
      'sauber und gemergt',
      'sauber, nicht gemergt',
      '1 ungesicherte Datei: erst sichern, Git entfernt ihn sonst nicht',
      '2 ungesicherte Dateien: erst sichern, Git entfernt ihn sonst nicht',
    ],
  },
  {
    name: 'stock_status_line_names_fetch_and_pruned_entries',
    actual: () => [stockStatusLine(2, 0, 2), stockStatusLine(1, 0, 1), stockStatusLine(1, 0, 0)],
    expected: [
      'Eben abgerufen: origin je Repository · 2 Einträge ohne Ordner bereinigt (git worktree prune)',
      'Eben abgerufen: origin je Repository · 1 Eintrag ohne Ordner bereinigt (git worktree prune)',
      'Eben abgerufen: origin je Repository · kein Eintrag ohne Ordner',
    ],
  },
  {
    name: 'stock_status_line_says_the_state_is_from_the_last_fetch_when_it_fails',
    actual: () => stockStatusLine(1, 1, 0),
    expected:
      'Abruf von origin gescheitert (1 von 2 Repositories): Stand vom letzten Abruf · kein Eintrag ohne Ordner',
  },
  {
    name: 'stock_delete_label_counts_and_sums',
    actual: () => stockDeleteLabel(2, 2_200_000_000),
    expected: 'Löschen (2 · 2,2 GB)',
  },
  {
    name: 'stock_failed_ids_become_paths',
    actual: () => stockFailedPaths(['unmanaged:/a/b-wt-x', 'worktree:4']),
    expected: ['/a/b-wt-x', 'worktree:4'],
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
