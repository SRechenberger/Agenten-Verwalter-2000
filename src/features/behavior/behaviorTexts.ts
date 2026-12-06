// Beschriftungen und Auswahl der Verhaltensregeln (ADR 092). Importiert nur Typen: `pnpm selftest` fährt
// `behaviorTexts.selftest.ts` direkt mit Node.
import type { Behavior } from '@/lib/bindings/Behavior';
import type { BehaviorOverrides } from '@/lib/bindings/BehaviorOverrides';
import type { Language } from '@/lib/bindings/Language';
import type { Level } from '@/lib/bindings/Level';
import type { Style } from '@/lib/bindings/Style';

export type RuleKey = keyof Behavior;

export interface RuleOption {
  /** Wert als Text; ein Schalter hat `true` und `false`. */
  value: string;
  label: string;
}

export interface RuleDef {
  key: RuleKey;
  label: string;
  /** Beschreibung der Regel; steht hinter dem ⓘ der Einstellungen. */
  info: string;
  /** `true` bei den Schaltern; sie stehen in den Einstellungen als Schalter, sonst als Segment oder Auswahl. */
  isSwitch: boolean;
  options: readonly RuleOption[];
}

const SWITCH_OPTIONS: readonly RuleOption[] = [
  { value: 'true', label: 'an' },
  { value: 'false', label: 'aus' },
];

/** In der Reihenfolge, in der der Systemprompt die Sätze nennt. */
export const RULES: readonly RuleDef[] = [
  {
    key: 'style',
    label: 'Kommunikationsstil',
    info: 'Wie ausführlich Agenten antworten.',
    isSwitch: false,
    options: [
      { value: 'compact', label: 'kompakt' },
      { value: 'normal', label: 'normal' },
      { value: 'detailed', label: 'ausführlich' },
    ],
  },
  {
    key: 'vault',
    label: 'Session-Notiz oder Retro in den Vault',
    info: 'Am Ende schreibt eine Session ihre Notiz, der Master die Retro des Vorhabens.',
    isSwitch: true,
    options: SWITCH_OPTIONS,
  },
  {
    key: 'ticket',
    label: 'Ticket fortschreiben',
    info: 'Agenten halten Story und Tasks im Tracker aktuell.',
    isSwitch: true,
    options: SWITCH_OPTIONS,
  },
  {
    key: 'commit',
    label: 'Committen',
    info: 'Aus: git commit ist gesperrt.',
    isSwitch: true,
    options: SWITCH_OPTIONS,
  },
  {
    key: 'push',
    label: 'Pushen',
    info: 'Aus: git push ist gesperrt.',
    isSwitch: true,
    options: SWITCH_OPTIONS,
  },
  {
    key: 'language',
    label: 'Sprache der Antworten',
    info: 'Sprache der Antworten und Notizen.',
    isSwitch: false,
    options: [
      { value: 'de', label: 'Deutsch' },
      { value: 'en', label: 'Englisch' },
      { value: 'user', label: 'wie der Nutzer schreibt' },
    ],
  },
];

export const INHERIT_LABEL = 'erben';

const LEVEL_LABELS: Record<Level, string> = {
  global: 'global',
  project: 'Vorhaben',
  agentType: 'Typ',
  session: 'Session',
};

/** Herkunfts-Chip: die Ebene, von der der Wert einer Regel kommt. */
export function levelLabel(level: Level): string {
  return LEVEL_LABELS[level];
}

export function ruleOf(key: RuleKey): RuleDef {
  const rule: RuleDef | undefined = RULES.find((candidate: RuleDef) => candidate.key === key);
  if (rule === undefined) {
    throw new Error(`Regel ohne Eintrag: ${key}`);
  }
  return rule;
}

/** Der Wert einer Regel als Text; `''` für eine Regel ohne Wert (erbt). */
export function selectionOf(values: BehaviorOverrides, key: RuleKey): string {
  const value: boolean | string | undefined = values[key];
  return value === undefined ? '' : String(value);
}

/** Beschriftung eines Werts, etwa „an“ oder „ausführlich“. */
export function valueLabel(key: RuleKey, values: Behavior): string {
  const selection: string = selectionOf(values, key);
  return (
    ruleOf(key).options.find((option: RuleOption) => option.value === selection)?.label ?? selection
  );
}

function isStyle(text: string): text is Style {
  return text === 'compact' || text === 'normal' || text === 'detailed';
}

function isLanguage(text: string): text is Language {
  return text === 'de' || text === 'en' || text === 'user';
}

function without(overrides: BehaviorOverrides, key: RuleKey): BehaviorOverrides {
  const next: BehaviorOverrides = { ...overrides };
  switch (key) {
    case 'style':
      delete next.style;
      break;
    case 'vault':
      delete next.vault;
      break;
    case 'ticket':
      delete next.ticket;
      break;
    case 'commit':
      delete next.commit;
      break;
    case 'push':
      delete next.push;
      break;
    case 'language':
      delete next.language;
      break;
    default:
      return assertNever(key);
  }
  return next;
}

/** Setzt eine Regel aus der Auswahl; `''` (erben) entfernt das Feld. Ein unbekannter Text ändert nichts. */
export function withSelection(
  overrides: BehaviorOverrides,
  key: RuleKey,
  selection: string,
): BehaviorOverrides {
  const next: BehaviorOverrides = without(overrides, key);
  if (selection === '') {
    return next;
  }
  switch (key) {
    case 'style':
      return isStyle(selection) ? { ...next, style: selection } : overrides;
    case 'language':
      return isLanguage(selection) ? { ...next, language: selection } : overrides;
    case 'vault':
    case 'ticket':
    case 'commit':
    case 'push': {
      if (selection !== 'true' && selection !== 'false') {
        return overrides;
      }
      const flag: boolean = selection === 'true';
      return { ...next, [key]: flag };
    }
    default:
      return assertNever(key);
  }
}

/** Die globalen Regeln mit einer geänderten; bei einem unbekannten Text bleiben sie, wie sie sind. */
export function withGlobalSelection(values: Behavior, key: RuleKey, selection: string): Behavior {
  return { ...values, ...withSelection({}, key, selection) };
}

export function isEmptyOverrides(overrides: BehaviorOverrides): boolean {
  return RULES.every((rule: RuleDef) => overrides[rule.key] === undefined);
}

/** Zeile unter einer Regel, die erbt: was sie erbt. */
export function inheritText(key: RuleKey, inherited: Behavior): string {
  return `Erbt: ${valueLabel(key, inherited)} (global, Vorhaben kann abweichen)`;
}

/** Text des Chips im Kopf der Session. */
export function chipText(values: Behavior): string {
  return `Verhalten: ${valueLabel('style', values)} · Push ${values.push ? 'an' : 'aus'}`;
}

/** Zeile „Anleitung“ in den Einstellungen. */
export function guideSummary(version: string, topicCount: number, addendumCount: number): string {
  return `Mitgeliefert mit Version ${version} · Kern und ${String(topicCount)} ${
    topicCount === 1 ? 'Thema' : 'Themen'
  } · ${String(addendumCount)} Ergänzung(en) von dir`;
}

function assertNever(value: never): never {
  throw new Error(`Regel ohne Zweig: ${String(value)}`);
}

/** Die Sätze eines Hinweises ohne dessen Kopfzeile, in einer Zeile: Inhalt der Hinweisleiste. */
export function hintSummary(pendingHint: string): string {
  return pendingHint.split('\n').slice(1).join(' ');
}

/** „Regel → Wert“ je Regel, die sich seit dem Stand des Agenten geändert hat, in der Reihenfolge von `RULES`. */
export function ruleChanges(known: Behavior, now: Behavior): string {
  return RULES.filter(
    (rule: RuleDef) => selectionOf(known, rule.key) !== selectionOf(now, rule.key),
  )
    .map((rule: RuleDef) => `${rule.label} → ${valueLabel(rule.key, now)}`)
    .join(', ');
}

/** Hat sich Committen oder Pushen geändert? Dann startet der Agent neu, statt einen Hinweis zu bekommen. */
export function locksChanged(known: Behavior, now: Behavior): boolean {
  return known.commit !== now.commit || known.push !== now.push;
}

/** Zeile unter der Überschrift des Popovers; Teile ohne Wert entfallen. */
export function sessionLine(
  stationName: string | undefined,
  agentType: string | undefined,
  projectName: string,
): string {
  const parts: string[] = [];
  if (agentType !== undefined) {
    parts.push(`Station ${stationName ?? ''}`.trim(), `Typ ${agentType}`);
  }
  if (projectName !== '') {
    parts.push(`Vorhaben ${projectName}`);
  }
  return parts.join(' · ');
}

/** Die Regeln des Vorhabens: sein Wert, sonst der globale, samt der Ebene, von der er kommt. */
export function projectValue(
  key: RuleKey,
  global: Behavior,
  project: BehaviorOverrides,
): { selection: string; level: Level } {
  const own: string = selectionOf(project, key);
  return own === ''
    ? { selection: selectionOf(global, key), level: 'global' }
    : { selection: own, level: 'project' };
}

/** Der Stand der Ebene Session, auf den „Rückgängig“ zurückgeht: der erste, den die Hinweisleiste noch nicht trägt.
 *  Spätere Änderungen lassen ihn stehen; ohne Ebene Session ist er leer. */
export function rememberBefore(
  remembered: BehaviorOverrides | undefined,
  current: BehaviorOverrides | undefined,
): BehaviorOverrides {
  return remembered ?? current ?? {};
}
