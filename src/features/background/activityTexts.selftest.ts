// Selbsttest der Texte des Bereichs „Aktivität“: `node src/features/background/activityTexts.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import {
  activityLabel,
  cardClock,
  cardCommand,
  cardKindLabel,
  cardMeta,
  cardPurpose,
  cardResult,
  cardRun,
  cardTone,
  stepClock,
  tickerSteps,
} from './activityTexts.ts';
import type { ActivityCount } from '../../lib/bindings/ActivityCount.ts';
import type { BackgroundItem } from '../../lib/bindings/BackgroundItem.ts';
import type { RunStatus } from '../../lib/bindings/RunStatus.ts';
import type { SessionSummary } from '../../lib/bindings/SessionSummary.ts';

interface Case {
  name: string;
  actual: () => unknown;
  expected: unknown;
}

const START = 1_000_000;
const at = (seconds: number): number => START + seconds * 1000;

function item(fields: Partial<BackgroundItem>): BackgroundItem {
  return {
    id: 'i',
    toolUseId: 't',
    kind: 'command',
    state: 'running',
    title: 'cargo test --lib',
    startedAt: START,
    endedAt: null,
    exitCode: null,
    url: null,
    outputFile: null,
    subagentType: null,
    model: null,
    toolUses: 0,
    steps: [],
    result: null,
    ...fields,
  };
}

const AGENT = item({
  kind: 'subagent',
  title: 'Prüfe die Migrationen',
  subagentType: 'Explore',
  model: 'haiku',
  toolUses: 37,
  steps: [
    { tool: 'Read', target: 'a.rs' },
    { tool: '', target: '', text: 'Zwischentext' },
    { tool: 'Grep', target: 'b' },
    { tool: 'Bash', target: 'c' },
    { tool: 'Glob', target: 'd' },
  ],
});
const SCRIPT = item({ description: 'Rust-Tests ausführen', expectedMs: 83_000 });
const SERVER = item({ kind: 'process', url: 'http://localhost:1421' });

type SessionFields = Pick<
  SessionSummary,
  'status' | 'activity' | 'awaitedScript' | 'runningCommand'
>;
function session(fields: Partial<SessionFields>): SessionFields {
  return { status: 'running', awaitedScript: null, ...fields };
}
const count = (agents: number, scripts: number): ActivityCount => ({
  agents,
  scripts,
  since: START,
});
const command = (expectedMs: number | null): RunStatus => ({
  toolUseId: 't',
  description: null,
  command: 'cargo test',
  startedAt: START,
  expectedMs,
  progress: null,
  lastLine: null,
});

const cases: Case[] = [
  {
    name: 'a_running_agent_has_the_running_stripe_and_a_script_and_a_server_the_script_stripe',
    actual: () => [cardTone(AGENT), cardTone(SCRIPT), cardTone(SERVER)],
    expected: ['agent', 'script', 'script'],
  },
  {
    name: 'a_finished_card_takes_the_stripe_of_its_state',
    actual: (): unknown =>
      (['completed', 'failed', 'stopped', 'interrupted'] as const).map((state) =>
        cardTone(item({ state })),
      ),
    expected: ['completed', 'error', 'paused', 'paused'],
  },
  {
    name: 'a_process_with_an_address_is_a_server_and_without_one_a_script',
    actual: () => [cardKindLabel(AGENT), cardKindLabel(SCRIPT), cardKindLabel(SERVER)],
    expected: ['Agent', 'Skript', 'Server'],
  },
  {
    name: 'the_purpose_is_the_description_and_the_command_stays_small_below_it',
    actual: () => [cardPurpose(SCRIPT), cardCommand(SCRIPT)],
    expected: ['Rust-Tests ausführen', 'cargo test --lib'],
  },
  {
    name: 'without_a_description_the_command_is_the_purpose_and_is_not_repeated',
    actual: () => [cardPurpose(item({})), cardCommand(item({}))],
    expected: ['cargo test --lib', null],
  },
  {
    name: 'the_model_shows_as_its_family_and_an_unknown_id_stays_as_it_is',
    actual: () => [
      cardMeta(item({ kind: 'subagent', subagentType: 'Explore', model: 'claude-haiku-4-5' })),
      cardMeta(item({ kind: 'subagent', subagentType: 'Explore', model: 'gpt-5' })),
    ],
    expected: ['Explore · haiku', 'Explore · gpt-5'],
  },
  {
    name: 'the_ticker_shows_the_last_three_tool_steps_and_skips_text_steps',
    actual: () => tickerSteps(AGENT).map((step) => step.tool),
    expected: ['Grep', 'Bash', 'Glob'],
  },
  {
    name: 'a_running_script_with_an_estimate_shows_the_clock_and_the_rest',
    actual: () => cardClock(SCRIPT, at(48)),
    expected: '0:48 · noch ~0:35',
  },
  {
    name: 'a_running_script_without_an_estimate_shows_only_the_clock_and_no_meter',
    actual: () => [cardClock(item({}), at(12)), cardRun(item({}), at(12))],
    expected: ['0:12', null],
  },
  {
    name: 'a_running_server_has_no_meter_even_with_an_estimate',
    actual: () => cardRun(item({ ...SERVER, expectedMs: 60_000 }), at(10)),
    expected: null,
  },
  {
    name: 'a_failed_script_shows_its_exit_code_and_duration',
    actual: () => cardClock(item({ state: 'failed', exitCode: 1, endedAt: at(62) }), at(100)),
    expected: 'Exit 1 · 1:02',
  },
  {
    name: 'a_finished_agent_shows_duration_and_calls',
    actual: () => cardClock({ ...AGENT, state: 'completed', endedAt: at(252) }, at(300)),
    expected: 'fertig · 4:12 · 37 Aufrufe',
  },
  {
    name: 'only_a_finished_agent_has_a_result_line',
    actual: () => [
      cardResult({ ...AGENT, state: 'completed', result: 'ok' }),
      cardResult({ ...AGENT, result: 'zwischen' }),
      cardResult(item({ state: 'completed', result: 'x' })),
    ],
    expected: ['ok', null, null],
  },
  {
    name: 'the_side_bar_counts_agents_and_scripts_with_the_clock_of_the_oldest',
    actual: () => [
      activityLabel(session({ activity: count(1, 0) }), at(42)),
      activityLabel(session({ activity: count(2, 2) }), at(134)),
      activityLabel(session({ activity: count(0, 3) }), at(5)),
    ],
    expected: ['1 Agent · 0:42', '2 Agenten · 2 Skripte · 2:14', '3 Skripte · 0:05'],
  },
  {
    name: 'one_script_with_an_estimate_shows_the_rest_from_5_seconds_on',
    actual: (): unknown => {
      const one = session({ activity: count(0, 1), runningCommand: command(83_000) });
      return [activityLabel(one, at(4)), activityLabel(one, at(48))];
    },
    expected: ['1 Skript · 0:04', '1 Skript · noch ~0:35'],
  },
  {
    name: 'one_script_without_an_estimate_shows_the_clock',
    actual: () =>
      activityLabel(session({ activity: count(0, 1), runningCommand: command(null) }), at(48)),
    expected: '1 Skript · 0:48',
  },
  {
    name: 'an_awaited_script_gives_its_estimate_after_the_answer_was_given',
    actual: () =>
      activityLabel(
        session({
          status: 'completed',
          activity: count(0, 1),
          awaitedScript: { title: 'x', startedAt: START, count: 1, expectedMs: 83_000 },
        }),
        at(48),
      ),
    expected: '1 Skript · noch ~0:35',
  },
  {
    name: 'an_agent_next_to_the_script_keeps_the_clock_instead_of_the_rest',
    actual: () =>
      activityLabel(session({ activity: count(1, 1), runningCommand: command(83_000) }), at(48)),
    expected: '1 Agent · 1 Skript · 0:48',
  },
  {
    name: 'a_question_an_error_and_a_pause_keep_precedence_over_the_count',
    actual: () =>
      (['waiting', 'error', 'paused'] as const).map((status) =>
        activityLabel(session({ status, activity: count(1, 0) }), at(10)),
      ),
    expected: [null, null, null],
  },
  {
    name: 'nothing_running_leaves_the_text_as_it_was',
    actual: () => activityLabel(session({}), at(10)),
    expected: null,
  },
  {
    name: 'a_step_shows_the_time_since_the_start_and_an_old_step_without_time_shows_none',
    actual: () => [
      stepClock({ tool: 'Read', target: 'a', at: at(75) }, START),
      stepClock({ tool: 'Read', target: 'a', at: at(3) }, START),
      stepClock({ tool: 'Read', target: 'a' }, START),
    ],
    expected: ['1:15', '0:03', null],
  },
];

let failed = 0;
for (const { name, actual, expected } of cases) {
  const result: unknown = actual();
  if (JSON.stringify(result) === JSON.stringify(expected)) {
    console.log(`PASS ${name}`);
  } else {
    failed += 1;
    console.log(
      `FAIL ${name}: erwartet ${JSON.stringify(expected)}, bekommen ${JSON.stringify(result)}`,
    );
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(cases.length)} Fällen gescheitert`);
}
