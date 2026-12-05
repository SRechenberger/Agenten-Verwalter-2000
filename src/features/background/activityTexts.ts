// Reine Texte des Bereichs „Aktivität“: Karten, Seitenleiste und Kopfzeile. Selbsttest: `activityTexts.selftest.ts`.
// Läuft in Node ohne Bundler, darum relative Laufzeit-Importe mit Endung und `@/` nur für Typen.
import { formatMinutes, runView } from '../runs/runTexts.ts';
import type { RunInput, RunView } from '../runs/runTexts.ts';
import type { BackgroundItem } from '@/lib/bindings/BackgroundItem';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { SubagentStep } from '@/lib/bindings/SubagentStep';

const MS_PER_SECOND = 1000;
const TICKER_STEPS = 3;
/** Ab dieser Laufzeit nennen Seitenleiste und Kopfzeile bei genau einem Skript die Restdauer. */
const REST_FROM_MS = 5000;

/** `m:ss` wie im Entwurf, auch unter einer Minute (`0:48`). */
function clockOf(milliseconds: number): string {
  return formatMinutes(Math.floor(Math.max(0, milliseconds) / MS_PER_SECOND));
}

export type CardKind = 'agent' | 'script' | 'server';
/** Farbe des Statusstreifens: laufender Agent `agent`, laufendes Skript und Server `script`, sonst der Zustand. */
export type CardTone = 'agent' | 'script' | 'completed' | 'error' | 'paused';

const KIND_LABEL: Record<CardKind, string> = { agent: 'Agent', script: 'Skript', server: 'Server' };

export function cardKind(item: BackgroundItem): CardKind {
  if (item.kind === 'subagent') {
    return 'agent';
  }
  return item.url === null ? 'script' : 'server';
}

export function cardKindLabel(item: BackgroundItem): string {
  return KIND_LABEL[cardKind(item)];
}

export function cardTone(item: BackgroundItem): CardTone {
  switch (item.state) {
    case 'running':
      return cardKind(item) === 'agent' ? 'agent' : 'script';
    case 'completed':
      return 'completed';
    case 'failed':
      return 'error';
    case 'stopped':
    case 'interrupted':
      return 'paused';
  }
}

/** Aufgabe bzw. Zweck; ohne Beschreibung der Befehl selbst. */
export function cardPurpose(item: BackgroundItem): string {
  return item.description ?? item.title;
}

/** Der Befehl klein unter dem Zweck; `null`, wenn der Zweck schon der Befehl ist oder der Eintrag ein Agent ist. */
export function cardCommand(item: BackgroundItem): string | null {
  return item.kind === 'subagent' || item.description === undefined ? null : item.title;
}

/** `claude-haiku-4-5` → `haiku`; jede andere Modell-ID bleibt, wie sie ist. */
export function modelShortName(model: string): string {
  return /^claude-([a-z]+)-/.exec(model)?.[1] ?? model;
}

/** `<Typ> · <Modell>` des Agenten (Modell als Kurzname); leer bei Skripten und Servern. */
export function cardMeta(item: BackgroundItem): string {
  return item.kind === 'subagent'
    ? `${item.subagentType ?? 'Agent'} · ${item.model === null ? 'unbekannt' : modelShortName(item.model)}`
    : '';
}

export function runInputOf(item: BackgroundItem): RunInput {
  return {
    startedAt: item.startedAt,
    expectedMs: item.expectedMs ?? null,
    progress: item.progress ?? null,
    lastLine: item.lastLine ?? null,
    ...(item.progressAt === undefined ? {} : { progressAt: item.progressAt }),
  };
}

/** Der Balken eines laufenden Skripts; `null` bei Agenten, Servern, Fertigen und ohne Schätzung und Fortschritt. */
export function cardRun(item: BackgroundItem, now: number): RunView | null {
  if (item.state !== 'running' || cardKind(item) !== 'script') {
    return null;
  }
  const view: RunView = runView(runInputOf(item), now);
  return view.kind === 'none' ? null : view;
}

const STATE_WORD: Record<BackgroundItem['state'], string> = {
  running: 'läuft',
  completed: 'fertig',
  failed: 'fehlgeschlagen',
  stopped: 'angehalten',
  interrupted: 'unterbrochen',
};

/** Rechts oben auf der Karte. Läuft: Uhr, mit Schätzung dazu die Restdauer. Agent zu Ende: `fertig · 4:12 · 37 Aufrufe`.
 *  Fehlgeschlagenes Skript: `Exit 1 · 1:02`. Sonst `fertig · 0:09`. */
export function cardClock(item: BackgroundItem, now: number): string {
  if (item.state === 'running') {
    const clock: string = clockOf(now - item.startedAt);
    const view: RunView | null = cardRun(item, now);
    return view === null || view.restLabel === null ? clock : `${clock} · noch ${view.restLabel}`;
  }
  const duration: string = clockOf((item.endedAt ?? now) - item.startedAt);
  if (item.kind === 'subagent') {
    return `${STATE_WORD[item.state]} · ${duration} · ${String(item.toolUses)} Aufrufe`;
  }
  if (item.state === 'failed' && item.exitCode !== null) {
    return `Exit ${String(item.exitCode)} · ${duration}`;
  }
  return `${STATE_WORD[item.state]} · ${duration}`;
}

/** Die letzten drei Werkzeugschritte eines Agenten (Zwischentexte zählen nicht). */
export function tickerSteps(item: BackgroundItem): SubagentStep[] {
  return item.steps.filter((step: SubagentStep) => step.text === undefined).slice(-TICKER_STEPS);
}

/** `m:ss` seit dem Start des Agenten vor einem Schritt der aufgeklappten Karte; `null` bei einem älteren Schritt ohne Zeit. */
export function stepClock(step: SubagentStep, startedAt: number): string | null {
  return step.at === undefined ? null : clockOf(step.at - startedAt);
}

/** Höchstens zwei Zeilen Ergebnis auf der zugeklappten Karte eines fertigen Agenten (die Kürzung macht CSS). */
export function cardResult(item: BackgroundItem): string | null {
  return item.kind === 'subagent' && item.state !== 'running' ? item.result : null;
}

type ActivityFields = Pick<
  SessionSummary,
  'status' | 'activity' | 'awaitedScript' | 'runningCommand'
>;

/** Vorrang haben Rückfrage und Freigabe (`waiting`), Fehler und Pause samt Kontingent: dort bleibt ihr Text. */
function isOverridden(session: ActivityFields): boolean {
  return session.status === 'waiting' || session.status === 'error' || session.status === 'paused';
}

function plural(count: number, one: string, many: string): string {
  return count === 1 ? `1 ${one}` : `${String(count)} ${many}`;
}

/** Das eine Skript, dessen Schätzung die Seitenleiste nennen darf: `awaitedScript` (Antwort abgegeben) oder der
 *  ältere laufende Vordergrund-Befehl. */
function soleRun(session: ActivityFields): RunInput | null {
  const awaited = session.awaitedScript;
  if (awaited !== null && awaited.count === 1) {
    return {
      startedAt: awaited.startedAt,
      expectedMs: awaited.expectedMs ?? null,
      progress: awaited.progress ?? null,
      lastLine: awaited.lastLine ?? null,
      ...(awaited.progressAt === undefined ? {} : { progressAt: awaited.progressAt }),
    };
  }
  const command = session.runningCommand;
  if (awaited === null && command !== undefined) {
    return {
      startedAt: command.startedAt,
      expectedMs: command.expectedMs,
      progress: command.progress,
      lastLine: command.lastLine,
      ...(command.progressAt === undefined ? {} : { progressAt: command.progressAt }),
    };
  }
  return null;
}

/** Seitenleiste und Kopfzeile: `2 Agenten · 2 Skripte · 2:14`, die Uhr zählt ab dem ältesten gezählten Eintrag.
 *  Genau ein Skript, kein Agent und eine Schätzung: ab 5 s `1 Skript · noch ~0:35`. `null`, wenn nichts läuft oder
 *  ein Text mit Vorrang gilt. */
export function activityLabel(session: ActivityFields, now: number): string | null {
  const count = session.activity;
  if (count === undefined || isOverridden(session)) {
    return null;
  }
  const parts: string[] = [];
  if (count.agents > 0) {
    parts.push(plural(count.agents, 'Agent', 'Agenten'));
  }
  if (count.scripts > 0) {
    parts.push(plural(count.scripts, 'Skript', 'Skripte'));
  }
  const run: RunInput | null = count.agents === 0 && count.scripts === 1 ? soleRun(session) : null;
  if (run !== null && now - run.startedAt >= REST_FROM_MS) {
    const view: RunView = runView(run, now);
    if (view.restLabel !== null) {
      parts.push(`noch ${view.restLabel}`);
      return parts.join(' · ');
    }
  }
  parts.push(clockOf(now - count.since));
  return parts.join(' · ');
}
