// Selbsttest der Laufanzeige: `node src/features/runs/runTexts.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import {
  formatCommandDuration,
  formatMinutes,
  formatProgress,
  formatRest,
  runClockLabel,
  runView,
  RUN_VISIBLE_AFTER_MS,
  runVisible,
} from './runTexts.ts';
import type { RunInput, RunView } from './runTexts.ts';

interface Case {
  name: string;
  actual: () => unknown;
  expected: unknown;
}

const START = 1_000_000;
const at = (seconds: number): number => START + seconds * 1000;
const run = (expectedMs: number | null, progress: RunInput['progress']): RunInput => ({
  startedAt: START,
  expectedMs,
  progress,
  lastLine: null,
});

const cases: Case[] = [
  {
    name: 'measured_progress_gives_a_full_bar_and_a_rest_from_the_pace',
    actual: (): unknown => {
      const v: RunView = runView(run(null, { done: 10, total: 40, unit: 'count' }), at(60));
      return [v.kind, v.fraction, v.valueLabel, v.restLabel];
    },
    expected: ['measured', 0.25, '10/40', '~3:00'],
  },
  {
    name: 'an_estimate_gives_a_hatched_bar_that_never_reaches_the_end',
    actual: (): unknown => {
      const v: RunView = runView(run(100_000, null), at(99));
      return [v.kind, v.fraction, v.valueLabel, v.restLabel];
    },
    expected: ['estimated', 0.95, 'üblich ~1:40', '~0:05'],
  },
  {
    name: 'a_run_past_its_estimate_is_overdue_with_a_full_bar_and_no_rest',
    actual: (): unknown => {
      const v: RunView = runView(run(100_000, null), at(130));
      return [v.kind, v.fraction, v.valueLabel, v.restLabel];
    },
    expected: ['overdue', 1, '', null],
  },
  {
    name: 'without_estimate_and_progress_the_run_has_no_bar_and_no_percentage',
    actual: (): unknown => {
      const v: RunView = runView(run(null, null), at(30));
      return [v.kind, v.fraction, v.valueLabel, v.restLabel, v.elapsedSeconds];
    },
    expected: ['none', null, '', null, 30],
  },
  {
    name: 'progress_that_has_not_started_falls_back_to_the_estimate_and_a_done_one_is_measured',
    actual: () => [
      runView(run(null, { done: 0, total: 40, unit: 'count' }), at(10)).kind,
      runView(run(null, { done: 40, total: 40, unit: 'count' }), at(10)).kind,
    ],
    expected: ['none', 'measured'],
  },
  {
    name: 'a_percent_progress_reads_as_percent_and_a_count_as_done_of_total',
    actual: () => [
      formatProgress({ done: 45, total: 100, unit: 'percent' }),
      formatProgress({ done: 12, total: 40, unit: 'count' }),
    ],
    expected: ['45 %', '12/40'],
  },
  {
    name: 'the_rest_rounds_to_five_seconds_and_switches_to_minutes_from_ten_minutes',
    actual: () => [
      formatRest(1),
      formatRest(87),
      formatRest(599),
      formatRest(600),
      formatRest(1500),
    ],
    expected: ['~0:05', '~1:25', '~10:00', '~10 min', '~25 min'],
  },
  {
    name: 'minutes_are_m_ss_and_a_finished_command_under_ten_seconds_shows_tenths',
    actual: () => [
      formatMinutes(5),
      formatMinutes(125),
      formatCommandDuration(400),
      formatCommandDuration(65_000),
    ],
    expected: ['0:05', '2:05', '0,4 s', '1:05'],
  },
  {
    name: 'the_clock_label_is_empty_before_five_seconds_then_rest_progress_or_time',
    actual: () => [
      runClockLabel(runView(run(100_000, null), at(4))),
      runClockLabel(runView(run(100_000, null), at(10))),
      runClockLabel(runView(run(null, { done: 3, total: 9, unit: 'count' }), at(10))),
      runClockLabel(runView(run(null, null), at(75))),
    ],
    expected: ['', 'noch ~1:30', 'noch ~0:20', '1:15'],
  },
  {
    name: 'the_statusline_shows_a_run_only_from_two_seconds',
    actual: () => RUN_VISIBLE_AFTER_MS,
    expected: 2000,
  },
  {
    name: 'a_run_is_visible_from_exactly_two_seconds',
    actual: () => [runVisible(START, START + 1999), runVisible(START, START + 2000)],
    expected: [false, true],
  },
  {
    name: 'a_finished_count_is_measured_with_a_full_bar_and_no_rest_and_keeps_its_progress_text',
    actual: (): unknown => {
      const v: RunView = runView(run(null, { done: 10, total: 10, unit: 'count' }), at(60));
      return [v.kind, v.fraction, v.valueLabel, v.restLabel, runClockLabel(v)];
    },
    expected: ['measured', 1, '10/10', null, '10/10'],
  },
  {
    name: 'the_rest_runs_down_with_the_clock_between_two_reports_instead_of_jumping',
    actual: (): unknown => {
      // 1/4 um 10 s gemeldet: 10 s je Schritt, 30 s Rest zum Zeitpunkt der Meldung.
      const input: RunInput = {
        ...run(null, { done: 1, total: 4, unit: 'count' }),
        progressAt: at(10),
      };
      return [10, 15, 20, 39].map((seconds: number) => runView(input, at(seconds)).restLabel);
    },
    expected: ['~0:30', '~0:25', '~0:20', '~0:05'],
  },
  {
    name: 'a_new_report_sets_the_pace_again_from_its_own_moment',
    actual: (): unknown => {
      // 2/4 um 40 s gemeldet: 20 s je Schritt, 40 s Rest.
      const input: RunInput = {
        ...run(null, { done: 2, total: 4, unit: 'count' }),
        progressAt: at(40),
      };
      return runView(input, at(40)).restLabel;
    },
    expected: '~0:40',
  },
];

let failed = 0;
for (const testCase of cases) {
  const actual: string = JSON.stringify(testCase.actual());
  const expected: string = JSON.stringify(testCase.expected);
  if (actual === expected) {
    console.log(`PASS ${testCase.name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${testCase.name}: erwartet ${expected}, war ${actual}`);
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(cases.length)} Fällen gescheitert`);
}
