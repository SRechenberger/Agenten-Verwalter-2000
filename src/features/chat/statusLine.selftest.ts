// Selbsttest der Arbeitszeile: `node src/features/chat/statusLine.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import {
  countLabel,
  findActiveTodoLabel,
  nextSwitchAt,
  readToolActivity,
  runInputOf,
  runBody,
  runText,
  statusParts,
  thinkingSeconds,
  toolText,
  waitingCountLabel,
  wantedText,
} from './statusLine.ts';
import type { RunningTool } from './statusLine.ts';
import type { ChatEntry } from '../../lib/bindings/ChatEntry.ts';
import { runView } from '../runs/runTexts.ts';

interface Case {
  name: string;
  actual: () => unknown;
  expected: unknown;
}

const tool = (
  seq: number,
  name: string,
  target: string,
  state: 'running' | 'done',
  description?: string,
): ChatEntry => ({
  kind: 'tool',
  seq,
  toolUseId: `t${String(seq)}`,
  tool: name,
  target,
  state,
  at: null,
  ...(description === undefined ? {} : { description }),
});
const user = (seq: number): ChatEntry => ({
  kind: 'user',
  seq,
  text: 'x',
  sentAt: 0,
  attachments: [],
  skill: null,
  comments: [],
  origin: null,
  queued: false,
  discarded: false,
});
const todos = (seq: number, active: string | null): ChatEntry => ({
  kind: 'todos',
  seq,
  at: null,
  items: [
    { label: 'erledigt', state: 'done' },
    ...(active === null ? [] : [{ label: active, state: 'active' as const }]),
  ],
});

const run = (name: string, target: string, description: string | null = null): RunningTool => ({
  tool: name,
  target,
  description,
});

const cases: Case[] = [
  {
    name: 'read_names_the_file',
    actual: () => toolText(run('Read', 'a.ts')),
    expected: 'Liest a.ts …',
  },
  {
    name: 'grep_and_glob_search',
    actual: () => [toolText(run('Grep', 'foo')), toolText(run('Glob', '*.ts'))],
    expected: ['Durchsucht foo …', 'Durchsucht *.ts …'],
  },
  {
    name: 'edit_write_notebook_edit',
    actual: () => ['Edit', 'Write', 'NotebookEdit'].map((n) => toolText(run(n, 'f'))),
    expected: ['Bearbeitet f …', 'Bearbeitet f …', 'Bearbeitet f …'],
  },
  {
    name: 'bash_without_description_runs_the_command',
    actual: () => toolText(run('Bash', 'ls -la')),
    expected: 'Führt ls -la aus …',
  },
  {
    name: 'bash_with_description_names_the_purpose',
    actual: () => toolText(run('Bash', 'ls -la', 'Listet die Dateien')),
    expected: 'Listet die Dateien …',
  },
  {
    name: 'powershell_with_description_names_the_purpose',
    actual: () => toolText(run('PowerShell', 'dir', 'Listet')),
    expected: 'Listet …',
  },
  {
    name: 'web_tools_search_the_web',
    actual: () => [toolText(run('WebSearch', 'rust')), toolText(run('WebFetch', 'x.de'))],
    expected: ['Sucht im Web nach rust …', 'Sucht im Web nach x.de …'],
  },
  {
    name: 'agent_and_task_are_subagents',
    actual: () => [toolText(run('Agent', 'a')), toolText(run('Task', 'b'))],
    expected: ['Unteragent: a …', 'Unteragent: b …'],
  },
  {
    name: 'unknown_tool_works_with_it',
    actual: () => toolText(run('Foo', 'bar')),
    expected: 'Arbeitet mit bar …',
  },
  {
    name: 'empty_target_falls_back_to_the_tool_name',
    actual: () => [toolText(run('Read', '')), toolText(run('Foo', ''))],
    expected: ['Liest Read …', 'Arbeitet mit Foo …'],
  },

  { name: 'one_call_is_singular', actual: () => countLabel(1, null), expected: '· 1 Aufruf' },
  { name: 'several_calls_are_plural', actual: () => countLabel(3, null), expected: '· 3 Aufrufe' },
  { name: 'no_calls_show_no_count', actual: () => countLabel(0, null), expected: null },
  {
    name: 'thinking_shows_seconds_instead_of_calls',
    actual: () => countLabel(5, 12),
    expected: '· 12 s',
  },
  {
    name: 'thinking_seconds_count_whole_seconds',
    actual: () => [thinkingSeconds(1000, 3999), thinkingSeconds(5000, 1000)],
    expected: [2, 0],
  },

  {
    name: 'calls_count_since_the_last_user_message',
    actual: () =>
      readToolActivity([
        tool(1, 'Read', 'a', 'done'),
        user(2),
        tool(3, 'Read', 'b', 'done'),
        tool(4, 'Grep', 'c', 'done'),
      ]).calls,
    expected: 2,
  },
  {
    name: 'newest_running_tool_wins',
    actual: () =>
      readToolActivity([tool(1, 'Read', 'a', 'running'), tool(2, 'Grep', 'b', 'running')]).running
        ?.tool,
    expected: 'Grep',
  },
  {
    name: 'a_finished_tool_is_not_running',
    actual: () => readToolActivity([tool(1, 'Read', 'a', 'done')]).running,
    expected: null,
  },
  {
    name: 'a_running_tool_before_the_user_message_is_ignored',
    actual: () => readToolActivity([tool(1, 'Read', 'a', 'running'), user(2)]).running,
    expected: null,
  },
  {
    name: 'description_travels_with_the_running_tool',
    actual: () =>
      readToolActivity([tool(1, 'Bash', 'ls', 'running', 'Listet')]).running?.description,
    expected: 'Listet',
  },

  {
    name: 'a_running_tool_beats_thinking',
    actual: () => wantedText(run('Read', 'a'), 5),
    expected: 'Liest a …',
  },
  {
    name: 'thinking_without_tool_shows_thinking',
    actual: () => wantedText(null, 5),
    expected: 'Denkt nach …',
  },
  {
    name: 'nothing_to_show_without_tool_and_thinking',
    actual: () => wantedText(null, null),
    expected: null,
  },

  {
    name: 'todo_comes_first_and_the_tool_behind_it',
    actual: () => statusParts('Tests schreiben', 'Liest a …', 'X arbeitet …'),
    expected: { main: 'Tests schreiben', detail: 'Liest a …' },
  },
  {
    name: 'tool_alone_without_todo',
    actual: () => statusParts(null, 'Liest a …', 'X arbeitet …'),
    expected: { main: 'Liest a …', detail: null },
  },
  {
    name: 'fallback_without_tool_data',
    actual: () => statusParts(null, null, 'X arbeitet …'),
    expected: { main: 'X arbeitet …', detail: null },
  },
  {
    name: 'todo_alone_without_tool_data',
    actual: () => statusParts('Tests schreiben', null, 'X arbeitet …'),
    expected: { main: 'Tests schreiben', detail: null },
  },
  {
    name: 'active_todo_of_the_newest_list',
    actual: () => findActiveTodoLabel([todos(1, 'alt'), todos(2, 'neu')]),
    expected: 'neu',
  },
  {
    name: 'no_active_todo_means_none',
    actual: () => findActiveTodoLabel([todos(1, null)]),
    expected: null,
  },

  {
    name: 'first_text_comes_one_second_after_work_start',
    actual: () => nextSwitchAt(10_000, null),
    expected: 11_000,
  },
  {
    name: 'next_text_comes_four_seconds_after_the_last_change',
    actual: () => nextSwitchAt(10_000, 11_000),
    expected: 15_000,
  },
  {
    name: 'a_change_long_ago_does_not_delay',
    actual: () => nextSwitchAt(10_000, 2_000),
    expected: 11_000,
  },
  {
    name: 'fast_calls_switch_at_most_every_four_seconds',
    actual: (): unknown => {
      const changes: number[] = [];
      let last: number | null = null;
      for (let t = 10_000; t < 30_000; t += 250) {
        if (t >= nextSwitchAt(10_000, last)) {
          changes.push(t);
          last = t;
        }
      }
      return changes;
    },
    expected: [11_000, 15_000, 19_000, 23_000, 27_000],
  },

  {
    name: 'command_description_beats_the_command',
    actual: () => runText('Baut', 'cargo build'),
    expected: 'Baut …',
  },
  {
    name: 'command_without_description_shows_the_command',
    actual: () => [runText(null, 'cargo build'), runText(undefined, 'ls'), runText('', 'ls')],
    expected: ['cargo build …', 'ls …', 'ls …'],
  },
  {
    name: 'run_body_with_description_shows_the_description',
    actual: () => runBody('Baut', 'Führt cargo build aus …', 'cargo build'),
    expected: 'Baut …',
  },
  {
    name: 'run_body_without_description_keeps_the_paced_tool_text',
    actual: () => [
      runBody(null, 'Führt ls aus …', 'ls'),
      runBody(undefined, 'Führt ls aus …', 'ls'),
      runBody('', 'Führt ls aus …', 'ls'),
    ],
    expected: ['Führt ls aus …', 'Führt ls aus …', 'Führt ls aus …'],
  },
  {
    name: 'run_body_without_description_and_tool_text_shows_the_command',
    actual: () => runBody(null, null, 'ls'),
    expected: 'ls …',
  },
  {
    name: 'command_with_estimate_has_rest_and_meter',
    actual: (): unknown => {
      const v = runView(
        runInputOf({
          toolUseId: 't',
          description: null,
          command: 'c',
          startedAt: 0,
          expectedMs: 100_000,
          progress: null,
          lastLine: 'Zeile',
        }),
        40_000,
      );
      return [v.kind, v.restLabel, v.fraction, v.lastLine];
    },
    expected: ['estimated', '~1:00', 0.4, 'Zeile'],
  },
  {
    name: 'command_without_estimate_runs_a_clock_without_percent',
    actual: (): unknown => {
      const v = runView(
        runInputOf({
          toolUseId: 't',
          description: null,
          command: 'c',
          startedAt: 0,
          expectedMs: null,
          progress: null,
          lastLine: null,
        }),
        7_000,
      );
      return [v.kind, v.fraction, v.elapsedSeconds, v.restLabel];
    },
    expected: ['none', null, 7, null],
  },
  {
    name: 'awaited_script_takes_the_same_inputs',
    actual: () => runInputOf({ title: 't', startedAt: 5, count: 1 }),
    expected: { startedAt: 5, expectedMs: null, progress: null, lastLine: null },
  },
  {
    name: 'the_wait_line_names_the_number_of_scripts_only_above_one',
    actual: () => [waitingCountLabel(1), waitingCountLabel(2), waitingCountLabel(5)],
    expected: [null, '· 2 Skripte', '· 5 Skripte'],
  },
  {
    name: 'the_moment_of_the_last_progress_change_reaches_the_run_input_only_when_known',
    actual: () => [
      runInputOf({ title: 't', startedAt: 5, count: 1, progressAt: 9 }),
      'progressAt' in runInputOf({ title: 't', startedAt: 5, count: 1 }),
    ],
    expected: [
      { startedAt: 5, expectedMs: null, progress: null, lastLine: null, progressAt: 9 },
      false,
    ],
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
    console.log(`FAIL ${testCase.name}: erwartet ${expected}, bekommen ${actual}`);
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(cases.length)} Fällen gescheitert`);
}
