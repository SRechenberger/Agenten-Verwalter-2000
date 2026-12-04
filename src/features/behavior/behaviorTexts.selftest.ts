// Selbsttest der Beschriftungen und der Auswahl der Verhaltensregeln: `node src/features/behavior/behaviorTexts.selftest.ts`
// (`pnpm selftest`). Je Fall `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag.
import {
  RULES,
  chipText,
  guideSummary,
  hintSummary,
  inheritText,
  isEmptyOverrides,
  levelLabel,
  locksChanged,
  projectValue,
  rememberBefore,
  ruleChanges,
  selectionOf,
  sessionLine,
  valueLabel,
  withGlobalSelection,
  withSelection,
} from './behaviorTexts.ts';

const GLOBAL = {
  style: 'normal',
  vault: true,
  ticket: true,
  commit: true,
  push: true,
  language: 'de',
} as const;

const cases: { name: string; actual: () => unknown; expected: unknown }[] = [
  {
    name: 'rules_follow_the_order_of_the_system_prompt',
    actual: () => RULES.map((rule) => rule.key),
    expected: ['style', 'vault', 'ticket', 'commit', 'push', 'language'],
  },
  {
    name: 'value_label_of_a_switch_is_an',
    actual: () => valueLabel('push', GLOBAL),
    expected: 'an',
  },
  {
    name: 'value_label_of_a_switch_is_aus',
    actual: () => valueLabel('push', { ...GLOBAL, push: false }),
    expected: 'aus',
  },
  {
    name: 'value_label_of_the_style_is_german',
    actual: () => valueLabel('style', { ...GLOBAL, style: 'detailed' }),
    expected: 'ausführlich',
  },
  {
    name: 'value_label_of_the_language_user',
    actual: () => valueLabel('language', { ...GLOBAL, language: 'user' }),
    expected: 'wie der Nutzer schreibt',
  },
  {
    name: 'level_labels_are_the_origin_chips',
    actual: () => (['global', 'project', 'agentType', 'session'] as const).map(levelLabel),
    expected: ['global', 'Vorhaben', 'Typ', 'Session'],
  },
  {
    name: 'selection_of_a_missing_field_is_inherit',
    actual: () => selectionOf({}, 'push'),
    expected: '',
  },
  {
    name: 'selection_of_false_is_the_text_false',
    actual: () => selectionOf({ push: false }, 'push'),
    expected: 'false',
  },
  {
    name: 'selection_sets_a_field',
    actual: () => withSelection({}, 'commit', 'false'),
    expected: { commit: false },
  },
  {
    name: 'selection_inherit_removes_the_field_and_keeps_the_others',
    actual: () => withSelection({ commit: false, style: 'compact' }, 'commit', ''),
    expected: { style: 'compact' },
  },
  {
    name: 'selection_sets_the_style',
    actual: () => withSelection({ push: true }, 'style', 'compact'),
    expected: { push: true, style: 'compact' },
  },
  {
    name: 'selection_with_an_unknown_text_changes_nothing',
    actual: () => withSelection({ push: true }, 'style', 'laut'),
    expected: { push: true },
  },
  {
    name: 'selection_with_an_unknown_switch_text_changes_nothing',
    actual: () => withSelection({ push: true }, 'push', 'vielleicht'),
    expected: { push: true },
  },
  {
    name: 'global_selection_keeps_all_other_rules',
    actual: () => withGlobalSelection(GLOBAL, 'push', 'false'),
    expected: { ...GLOBAL, push: false },
  },
  { name: 'empty_overrides_are_empty', actual: () => isEmptyOverrides({}), expected: true },
  {
    name: 'overrides_with_false_are_not_empty',
    actual: () => isEmptyOverrides({ vault: false }),
    expected: false,
  },
  {
    name: 'inherit_text_names_the_inherited_value',
    actual: () => inheritText('style', GLOBAL),
    expected: 'Erbt: normal (global, Vorhaben kann abweichen)',
  },
  {
    name: 'chip_text_shows_style_and_push',
    actual: () => chipText({ ...GLOBAL, style: 'compact', push: false }),
    expected: 'Verhalten: kompakt · Push aus',
  },
  {
    name: 'guide_summary_counts_topics_and_addenda',
    actual: () => guideSummary('0.83.0', 4, 1),
    expected: 'Mitgeliefert mit Version 0.83.0 · Kern und 4 Themen · 1 Ergänzung(en) von dir',
  },
  {
    name: 'guide_summary_with_one_topic_is_singular',
    actual: () => guideSummary('0.83.0', 1, 0),
    expected: 'Mitgeliefert mit Version 0.83.0 · Kern und 1 Thema · 0 Ergänzung(en) von dir',
  },
  {
    name: 'hint_summary_drops_the_header_line',
    actual: () => hintSummary('⚙ Hinweis des Verwalters: Ab jetzt gilt für diese Session:\nA.\nB.'),
    expected: 'A. B.',
  },
  {
    name: 'rule_changes_names_one_changed_rule_with_its_new_value',
    actual: () => ruleChanges(GLOBAL, { ...GLOBAL, style: 'compact' }),
    expected: 'Kommunikationsstil → kompakt',
  },
  {
    name: 'rule_changes_lists_two_changes_in_rule_order',
    actual: () => ruleChanges(GLOBAL, { ...GLOBAL, language: 'en', style: 'detailed' }),
    expected: 'Kommunikationsstil → ausführlich, Sprache der Antworten → Englisch',
  },
  {
    name: 'locks_changed_when_push_changes',
    actual: () => locksChanged(GLOBAL, { ...GLOBAL, push: !GLOBAL.push }),
    expected: true,
  },
  {
    name: 'locks_unchanged_when_only_the_style_changes',
    actual: () => locksChanged(GLOBAL, { ...GLOBAL, style: 'compact' }),
    expected: false,
  },
  {
    name: 'session_line_of_a_station_names_station_type_and_project',
    actual: () => sessionLine('anleitung-1', 'developer', '0.83.0'),
    expected: 'Station anleitung-1 · Typ developer · Vorhaben 0.83.0',
  },
  {
    name: 'session_line_of_a_plain_session_drops_station_and_type',
    actual: () => sessionLine('Master', undefined, '0.83.0'),
    expected: 'Vorhaben 0.83.0',
  },
  {
    name: 'project_value_without_override_is_global',
    actual: () => projectValue('push', GLOBAL, {}),
    expected: { selection: 'true', level: 'global' },
  },
  {
    name: 'project_value_with_false_override_wins_over_global',
    actual: () => projectValue('push', GLOBAL, { push: false }),
    expected: { selection: 'false', level: 'project' },
  },
  {
    name: 'remember_before_keeps_the_state_before_the_first_change',
    actual: () => rememberBefore(rememberBefore(undefined, {}), { style: 'compact' }),
    expected: {},
  },
  {
    name: 'remember_before_takes_the_current_state_when_nothing_is_remembered',
    actual: () => rememberBefore(undefined, { push: false }),
    expected: { push: false },
  },
  {
    name: 'remember_before_without_session_level_is_empty',
    actual: () => rememberBefore(undefined, undefined),
    expected: {},
  },
];

let failed = 0;
for (const { name, actual, expected } of cases) {
  const got: string = JSON.stringify(actual());
  const want: string = JSON.stringify(expected);
  if (got === want) {
    console.log(`PASS ${name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${name}: erwartet ${want}, bekommen ${got}`);
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(cases.length)} Fällen gescheitert`);
}
