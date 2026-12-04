// Selbsttest der Auswahl des Tonsignals (ADR 088): `node src/features/sounds/soundChoice.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag. Node streicht die Typen; die geprüften Dateien importieren Werte
// nur relativ.
import { tierOf } from '../dashboard/postfach.ts';
import {
  SOUND_LOCK_MS,
  defaultSound,
  pickSignal,
  resolveSound,
  soundOf,
  stampOf,
  type SoundTheme,
  type SoundSource,
} from './soundChoice.ts';
import type { BuiltinSound } from '../../lib/bindings/BuiltinSound.ts';
import type { DashboardTask } from '../../lib/bindings/DashboardTask.ts';
import type { DashboardTaskKind } from '../../lib/bindings/DashboardTaskKind.ts';
import type { SoundData } from '../../lib/bindings/SoundData.ts';
import type { SoundSettings } from '../../lib/bindings/SoundSettings.ts';

const KINDS: readonly DashboardTaskKind[] = [
  'question',
  'permission',
  'sessionTool',
  'blocked',
  'asks',
  'requests',
  'review',
  'answer',
  'planChange',
  'cancelRequest',
  'byYou',
  'returnsExhausted',
  'masterMissing',
  'error',
  'paused',
  'ready',
  'done',
];

function task(id: string, kind: DashboardTaskKind, since = 0): DashboardTask {
  return {
    id,
    kind,
    blocking: kind === 'question' || kind === 'permission' || kind === 'sessionTool',
    since,
    title: id,
    projectId: 'p1',
    projectName: 'Verwalter',
    groupName: null,
    sessionId: `s-${id}`,
    sessionNumber: 1,
    sessionTitle: null,
    implementationId: null,
    implementationName: null,
    stationId: null,
    stationLabel: null,
    requestId: null,
    entry: null,
    released: false,
    offer: null,
    link: null,
    reported: false,
    seenAt: null,
  };
}

const DEFAULT: SoundSettings = { enabled: true, volume: 70, kinds: {} };

function settings(patch: Partial<SoundSettings>): SoundSettings {
  return { ...DEFAULT, ...patch };
}

function builtin(id: BuiltinSound): SoundSource {
  return { kind: 'builtin', id };
}

/** Der Ton, der zu einem Stand klingt, als Text `Art:Ton:Lautstärke` oder `kein Ton`. */
function signal(
  previous: readonly DashboardTask[] | null,
  tasks: readonly DashboardTask[],
  options: {
    settings?: SoundSettings;
    now?: number;
    lastPlayedAt?: number | null;
    theme?: SoundTheme | null;
  } = {},
): string {
  const hit = pickSignal(
    previous === null ? null : stampOf(previous),
    tasks,
    options.settings ?? DEFAULT,
    options.now ?? 100_000,
    options.lastPlayedAt ?? null,
    options.theme ?? null,
  );
  if (hit === null) {
    return 'kein Ton';
  }
  const sound = hit.source.kind === 'builtin' ? hit.source.id : hit.source.file;
  return `${hit.kind}:${sound}:${String(hit.volume)}`;
}

function theme(tones: SoundData['tones']): SoundTheme {
  return { packId: 'pk1', data: { tones } };
}

const OLD = [task('a', 'asks', 10)];

const CASES: { name: string; actual: () => unknown; expected: unknown }[] = [
  {
    name: 'the_first_state_plays_no_sound',
    actual: () => signal(null, [task('a', 'question')]),
    expected: 'kein Ton',
  },
  {
    name: 'a_new_card_id_plays_the_sound_of_its_kind_at_the_total_volume',
    actual: () => signal(OLD, [...OLD, task('b', 'question')]),
    expected: 'question:bell:0.7',
  },
  {
    name: 'a_later_since_of_the_same_id_plays_a_sound',
    actual: () => signal(OLD, [task('a', 'asks', 11)]),
    expected: 'asks:drop:0.7',
  },
  {
    name: 'the_same_since_plays_no_sound',
    actual: () => signal(OLD, [task('a', 'asks', 10)]),
    expected: 'kein Ton',
  },
  {
    name: 'an_earlier_since_plays_no_sound',
    actual: () => signal(OLD, [task('a', 'asks', 9)]),
    expected: 'kein Ton',
  },
  {
    name: 'two_new_cards_play_the_first_in_the_order_of_the_core',
    actual: () => signal(OLD, [task('e', 'error'), task('q', 'question')]),
    expected: 'error:knock:0.7',
  },
  {
    name: 'a_switched_off_kind_passes_the_sound_to_the_next_audible_new_card',
    actual: () =>
      signal(OLD, [task('e', 'error'), task('q', 'question')], {
        settings: settings({ kinds: { error: { enabled: false, sound: null, volume: null } } }),
      }),
    expected: 'question:bell:0.7',
  },
  {
    name: 'a_new_card_of_a_kind_that_is_off_by_default_plays_nothing',
    actual: () => signal(OLD, [task('d', 'done'), task('r', 'ready')]),
    expected: 'kein Ton',
  },
  {
    name: 'a_kind_switched_on_against_its_default_plays',
    actual: () =>
      signal(OLD, [task('d', 'done')], {
        settings: settings({ kinds: { done: { enabled: true, sound: null, volume: null } } }),
      }),
    expected: 'done:gong:0.7',
  },
  {
    name: 'sounds_off_plays_nothing',
    actual: () => signal(OLD, [task('q', 'question')], { settings: settings({ enabled: false }) }),
    expected: 'kein Ton',
  },
  {
    name: 'a_kind_off_plays_nothing',
    actual: () =>
      signal(OLD, [task('q', 'question')], {
        settings: settings({ kinds: { question: { enabled: false, sound: null, volume: null } } }),
      }),
    expected: 'kein Ton',
  },
  {
    name: 'total_volume_0_plays_nothing',
    actual: () => signal(OLD, [task('q', 'question')], { settings: settings({ volume: 0 }) }),
    expected: 'kein Ton',
  },
  {
    name: 'volume_of_the_kind_0_plays_nothing',
    actual: () =>
      signal(OLD, [task('q', 'question')], {
        settings: settings({ kinds: { question: { enabled: null, sound: null, volume: 0 } } }),
      }),
    expected: 'kein Ton',
  },
  {
    name: 'the_volume_is_the_product_of_total_and_kind',
    // 0,5 × 0,4 ist in Gleitkomma nicht genau 0,2.
    actual: (): boolean => {
      const choice = resolveSound(
        'question',
        settings({ volume: 50, kinds: { question: { enabled: null, sound: null, volume: 40 } } }),
      );
      return choice !== null && Math.abs(choice.volume - 0.2) < 1e-9;
    },
    expected: true,
  },
  {
    name: 'a_fixed_choice_of_the_kind_beats_the_default_sound',
    actual: () =>
      resolveSound(
        'question',
        settings({ kinds: { question: { enabled: null, sound: 'gong', volume: null } } }),
      )?.source,
    expected: builtin('gong'),
  },
  {
    name: 'a_fixed_choice_beats_the_sound_theme_and_plays_at_level_100',
    actual: () =>
      soundOf(
        'question',
        settings({ kinds: { question: { enabled: null, sound: 'gong', volume: null } } }),
        theme({ question: { file: 'question.ogg', level: 50 } }),
      ),
    expected: { source: builtin('gong'), volume: 0.7 },
  },
  {
    name: 'a_file_of_the_sound_theme_plays_as_pack_source_with_the_default_of_the_kind_as_fallback',
    actual: () =>
      soundOf('question', settings({}), theme({ question: { file: 'question.ogg', level: 100 } }))
        .source,
    expected: { kind: 'pack', packId: 'pk1', file: 'question.ogg', fallback: 'bell' },
  },
  {
    name: 'a_builtin_tone_of_the_sound_theme_beats_the_default_sound',
    actual: () =>
      soundOf('question', settings({}), theme({ question: { builtin: 'chirp', level: 100 } }))
        .source,
    expected: builtin('chirp'),
  },
  {
    name: 'a_tone_with_only_a_level_plays_the_default_sound_at_that_level',
    actual: () => soundOf('asks', settings({ volume: 100 }), theme({ asks: { level: 40 } })),
    expected: { source: builtin('drop'), volume: 0.4 },
  },
  {
    name: 'a_kind_without_entry_in_the_sound_theme_plays_the_default_at_level_100',
    actual: () => soundOf('asks', settings({ volume: 100 }), theme({})),
    expected: { source: builtin('drop'), volume: 1 },
  },
  {
    name: 'the_volume_is_the_product_of_total_kind_and_level',
    actual: (): boolean => {
      const choice = soundOf(
        'question',
        settings({ volume: 50, kinds: { question: { enabled: null, sound: null, volume: 40 } } }),
        theme({ question: { level: 50 } }),
      );
      return Math.abs(choice.volume - 0.1) < 1e-9;
    },
    expected: true,
  },
  {
    name: 'level_0_plays_nothing',
    actual: () => resolveSound('question', settings({}), theme({ question: { level: 0 } })),
    expected: null,
  },
  {
    name: 'no_sound_theme_plays_the_default_like_before',
    actual: () => soundOf('question', settings({}), null),
    expected: soundOf('question', settings({})),
  },
  {
    name: 'a_new_card_with_a_sound_theme_plays_a_pack_source',
    actual: () =>
      signal(OLD, [...OLD, task('b', 'question')], {
        theme: theme({ question: { file: 'question.ogg', level: 100 } }),
      }),
    expected: 'question:question.ogg:0.7',
  },
  {
    name: 'the_lock_drops_a_sound_after_2999_ms',
    actual: () =>
      signal(OLD, [task('q', 'question')], { now: 1000 + SOUND_LOCK_MS - 1, lastPlayedAt: 1000 }),
    expected: 'kein Ton',
  },
  {
    name: 'the_lock_ends_after_3000_ms',
    actual: () =>
      signal(OLD, [task('q', 'question')], { now: 1000 + SOUND_LOCK_MS, lastPlayedAt: 1000 }),
    expected: 'question:bell:0.7',
  },
  {
    name: 'default_sound_of_all_17_kinds_follows_the_tier_of_the_postfach',
    actual: () =>
      KINDS.map((kind: DashboardTaskKind): string => {
        const { enabled, sound } = defaultSound(kind);
        const tier = tierOf({ ...task('x', kind), blocking: false });
        return `${kind}:${String(tier)}:${sound}:${String(enabled)}`;
      }).join(' '),
    expected: [
      'question:0:bell:true',
      'permission:0:bell:true',
      'sessionTool:0:bell:true',
      'blocked:1:drop:true',
      'asks:1:drop:true',
      'requests:1:drop:true',
      'review:1:drop:true',
      'answer:1:drop:true',
      'planChange:1:drop:true',
      'cancelRequest:1:drop:true',
      'byYou:1:drop:true',
      'returnsExhausted:1:drop:true',
      'masterMissing:1:drop:true',
      'error:2:knock:true',
      'paused:2:knock:true',
      'ready:3:chirp:false',
      'done:4:gong:false',
    ].join(' '),
  },
];

let failed = 0;
for (const { name, actual, expected } of CASES) {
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
  throw new Error(`${String(failed)} von ${String(CASES.length)} Fällen gescheitert`);
}
