import type { AwaitedScript } from '@/lib/bindings/AwaitedScript';
import type { ChatEntry } from '@/lib/bindings/ChatEntry';
import type { RunStatus } from '@/lib/bindings/RunStatus';
import type { TodoItem } from '@/lib/bindings/TodoItem';
import type { RunInput } from '@/features/runs/runTexts';

/** So lange nach Beginn der Arbeit steht noch der neutrale Text. */
export const FIRST_AFTER_MS = 1000;
/** So lange bleibt ein Text mindestens stehen, bevor der nächste kommt. */
export const MIN_STAND_MS = 4000;

const SECOND_MS = 1000;
const THINK_TEXT = 'Denkt nach …';
const SHELL_TOOLS: ReadonlySet<string> = new Set<string>(['Bash', 'PowerShell']);

/** Wort und Satzbau je Werkzeug; `{ziel}` füllt `toolText`. Unbekannte Werkzeuge: „Arbeitet mit {ziel} …“. */
const TOOL_PHRASES: Readonly<Record<string, string>> = {
  Read: 'Liest {ziel} …',
  Grep: 'Durchsucht {ziel} …',
  Glob: 'Durchsucht {ziel} …',
  Edit: 'Bearbeitet {ziel} …',
  Write: 'Bearbeitet {ziel} …',
  NotebookEdit: 'Bearbeitet {ziel} …',
  Bash: 'Führt {ziel} aus …',
  PowerShell: 'Führt {ziel} aus …',
  WebSearch: 'Sucht im Web nach {ziel} …',
  WebFetch: 'Sucht im Web nach {ziel} …',
  Agent: 'Unteragent: {ziel} …',
  Task: 'Unteragent: {ziel} …',
};
const OTHER_PHRASE = 'Arbeitet mit {ziel} …';

/** Ein laufender Aufruf, wie die Zeile ihn braucht. */
export interface RunningTool {
  tool: string;
  target: string;
  description: string | null;
}

export interface ToolActivity {
  /** Der jüngste laufende Aufruf; endet eine Runde, meldet der Endpunkt alle ihre Werkzeuge zugleich als laufend. */
  running: RunningTool | null;
  /** Aufrufe seit der letzten Nachricht des Nutzers. */
  calls: number;
}

/** Der Text zu einem Aufruf: Befehle nennen ihre Beschreibung, sonst das Ziel; ohne Ziel der Name des Werkzeugs. */
export function toolText(running: RunningTool): string {
  if (SHELL_TOOLS.has(running.tool) && running.description !== null && running.description !== '') {
    return `${running.description} …`;
  }
  const phrase: string = TOOL_PHRASES[running.tool] ?? OTHER_PHRASE;
  return phrase.replace('{ziel}', running.target === '' ? running.tool : running.target);
}

export function readToolActivity(entries: readonly ChatEntry[]): ToolActivity {
  let running: RunningTool | null = null;
  let calls = 0;
  for (let index = entries.length - 1; index >= 0; index -= 1) {
    const entry: ChatEntry | undefined = entries[index];
    if (entry?.kind === 'user') {
      break;
    }
    if (entry?.kind !== 'tool') {
      continue;
    }
    calls += 1;
    if (running === null && entry.state === 'running') {
      running = { tool: entry.tool, target: entry.target, description: entry.description ?? null };
    }
  }
  return { running, calls };
}

/** Die Zahl hinter dem Text: beim Denken die Sekunden, sonst die Aufrufe. */
export function countLabel(calls: number, thinkingSeconds: number | null): string | null {
  if (thinkingSeconds !== null) {
    return `· ${String(thinkingSeconds)} s`;
  }
  if (calls === 0) {
    return null;
  }
  return calls === 1 ? '· 1 Aufruf' : `· ${String(calls)} Aufrufe`;
}

/** Hinter der Wartezeile: bei mehr als einem laufenden Skript `· 2 Skripte`, sonst `null`. */
export function waitingCountLabel(count: number): string | null {
  return count > 1 ? `· ${String(count)} Skripte` : null;
}

/** Was gezeigt werden soll: der Text des Werkzeugs, sonst „Denkt nach …“, sonst nichts. */
export function wantedText(
  running: RunningTool | null,
  thinkingSince: number | null,
): string | null {
  if (running !== null) {
    return toolText(running);
  }
  return thinkingSince === null ? null : THINK_TEXT;
}

export function isThinkingText(text: string | null): boolean {
  return text === THINK_TEXT;
}

export function thinkingSeconds(thinkingSince: number, now: number): number {
  return Math.max(0, Math.floor((now - thinkingSince) / SECOND_MS));
}

/** Frühester Zeitpunkt (ms), zu dem ein neuer Text erscheinen darf: 1 s nach Arbeitsbeginn, dann 4 s nach dem letzten Wechsel. */
export function nextSwitchAt(workStart: number, lastChange: number | null): number {
  return Math.max(workStart + FIRST_AFTER_MS, lastChange === null ? 0 : lastChange + MIN_STAND_MS);
}

/** Der Text des aktiven Todos; `null` ohne Todo-Liste oder ohne aktiven Punkt. */
export function findActiveTodoLabel(entries: readonly ChatEntry[]): string | null {
  for (let index = entries.length - 1; index >= 0; index -= 1) {
    const entry: ChatEntry | undefined = entries[index];
    if (entry?.kind === 'todos') {
      return entry.items.find((item: TodoItem) => item.state === 'active')?.label ?? null;
    }
  }
  return null;
}

export interface StatusParts {
  /** Hell: das Todo, sonst der Text des Werkzeugs, sonst der Rückfall. */
  main: string;
  /** Gedämpft hinter dem Todo: der Text des Werkzeugs; `null` ohne beides. */
  detail: string | null;
}

/** Todo vorn, das Werkzeug (oder der laufende Befehl) dahinter; ohne Todo das Werkzeug allein, ohne beides der Rückfall. */
export function statusParts(
  todo: string | null,
  body: string | null,
  fallback: string,
): StatusParts {
  if (todo !== null) {
    return { main: todo, detail: body };
  }
  return { main: body ?? fallback, detail: null };
}

/** Der Text zu einem laufenden Befehl: Beschreibung, sonst der Befehl. */
export function runText(description: string | null | undefined, command: string): string {
  return `${description === null || description === undefined || description === '' ? command : description} …`;
}

/** Der Text der Lauf-Zeile: Beschreibung, sonst der getaktete Werkzeugtext, sonst der Befehl. */
export function runBody(
  description: string | null | undefined,
  statusText: string | null,
  command: string,
): string {
  const hasDescription: boolean =
    description !== null && description !== undefined && description !== '';
  return !hasDescription && statusText !== null ? statusText : runText(description, command);
}

export function runInputOf(status: RunStatus | AwaitedScript): RunInput {
  return {
    startedAt: status.startedAt,
    expectedMs: status.expectedMs ?? null,
    progress: status.progress ?? null,
    lastLine: status.lastLine ?? null,
    ...(status.progressAt === undefined ? {} : { progressAt: status.progressAt }),
  };
}
