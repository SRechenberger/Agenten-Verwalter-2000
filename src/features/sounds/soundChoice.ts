// Welcher Ton zu einer neuen Dashboard-Karte klingt (ADR 088, Taiga 367): Standard je Art, Auswahl, Erkennen neuer
// Karten und Sperre. Reine Funktionen; Taiga 368 schiebt in `soundOf` (hinter `resolveSound`) das Klangthema
// ein. Importiert nur Typen: `pnpm selftest` fährt `soundChoice.selftest.ts` direkt mit Node.
import type { BuiltinSound } from '../../lib/bindings/BuiltinSound.ts';
import type { DashboardTask } from '../../lib/bindings/DashboardTask.ts';
import type { DashboardTaskKind } from '../../lib/bindings/DashboardTaskKind.ts';
import type { SoundSettings } from '../../lib/bindings/SoundSettings.ts';
import type { SoundSource } from '../../lib/bindings/SoundSource.ts';

export type { SoundSource };

/** Nach einem gespielten Ton klingen drei Sekunden lang kein weiterer, ein Ton in der Sperre fällt weg. */
export const SOUND_LOCK_MS = 3000;

/** Standard je Art (D3), nach den Stufen von `tierOf`: „Hält einen Agenten an“ Glocke, „Wartet auf dich“ Tropfen,
 *  „Fehler und Pausen“ Klopfen, alle an; `ready` Zirpen und `done` Gong, aus. */
const DEFAULTS: Record<DashboardTaskKind, { enabled: boolean; sound: BuiltinSound }> = {
  question: { enabled: true, sound: 'bell' },
  permission: { enabled: true, sound: 'bell' },
  sessionTool: { enabled: true, sound: 'bell' },
  blocked: { enabled: true, sound: 'drop' },
  asks: { enabled: true, sound: 'drop' },
  requests: { enabled: true, sound: 'drop' },
  review: { enabled: true, sound: 'drop' },
  answer: { enabled: true, sound: 'drop' },
  planChange: { enabled: true, sound: 'drop' },
  cancelRequest: { enabled: true, sound: 'drop' },
  byYou: { enabled: true, sound: 'drop' },
  returnsExhausted: { enabled: true, sound: 'drop' },
  masterMissing: { enabled: true, sound: 'drop' },
  error: { enabled: true, sound: 'knock' },
  paused: { enabled: true, sound: 'knock' },
  ready: { enabled: false, sound: 'chirp' },
  done: { enabled: false, sound: 'gong' },
};

export function defaultSound(kind: DashboardTaskKind): { enabled: boolean; sound: BuiltinSound } {
  return DEFAULTS[kind];
}

export interface SoundChoice {
  source: SoundSource;
  /** 0 bis 1. */
  volume: number;
}

/** Ton und Lautstärke einer Art, ohne zu fragen, ob sie klingen soll; das Probehören (D8) nimmt sie so. Der Ton: feste
 *  Wahl der Art, sonst [Taiga 368: Klangthema], sonst Standard der Art — der Durchfall steht nur hier. Die Lautstärke
 *  ist Gesamtlautstärke mal Lautstärke der Art [Taiga 368: mal Pegel des Tons]. */
export function soundOf(kind: DashboardTaskKind, settings: SoundSettings): SoundChoice {
  const entry = settings.kinds[kind];
  const id = entry?.sound ?? defaultSound(kind).sound;
  const volume = (settings.volume / 100) * ((entry?.volume ?? 100) / 100);
  return { source: { kind: 'builtin', id }, volume: Math.min(1, Math.max(0, volume)) };
}

/** `null` = stumm: Töne aus, Art aus oder wirksame Lautstärke 0. */
export function resolveSound(kind: DashboardTaskKind, settings: SoundSettings): SoundChoice | null {
  if (!settings.enabled || !(settings.kinds[kind]?.enabled ?? defaultSound(kind).enabled)) {
    return null;
  }
  const choice = soundOf(kind, settings);
  return choice.volume > 0 ? choice : null;
}

/** Kennung der Karte → `since`. */
export type CardStamp = ReadonlyMap<string, number>;

export function stampOf(tasks: readonly DashboardTask[]): CardStamp {
  return new Map(tasks.map((task: DashboardTask): [string, number] => [task.id, task.since]));
}

/** Der Ton zum neuen Stand der Karten oder `null`. `previous` ist der Stempel des Stands davor, `null` für den ersten
 *  Stand und für den ersten nach `remote://changed`: dann steht nur die Basis, ohne Ton. Neu ist eine Karte, deren
 *  Kennung fehlt oder deren `since` größer ist; es klingt die erste neue in der Reihenfolge von `tasks`, deren Art
 *  klingt (D6). `lastPlayedAt` ist der Zeitpunkt des letzten gespielten Tons. */
export function pickSignal(
  previous: CardStamp | null,
  tasks: readonly DashboardTask[],
  settings: SoundSettings,
  now: number,
  lastPlayedAt: number | null,
): (SoundChoice & { kind: DashboardTaskKind }) | null {
  if (previous === null || (lastPlayedAt !== null && now - lastPlayedAt < SOUND_LOCK_MS)) {
    return null;
  }
  for (const task of tasks) {
    const before = previous.get(task.id);
    if (before !== undefined && task.since <= before) {
      continue;
    }
    const choice = resolveSound(task.kind, settings);
    if (choice !== null) {
      return { kind: task.kind, ...choice };
    }
  }
  return null;
}
