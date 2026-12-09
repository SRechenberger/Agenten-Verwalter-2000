// Nur Typimporte und relative Pfade: `stationState.selftest.ts` lädt die Datei unter Node (kein Alias `@/`).
import { isStartFailure, START_FAILED_LABEL } from './commandStation.ts';
import type { DisplayStatus } from '@/features/sessions/sessionStatus';
import { ICON, liveText, shownState } from './stationLive.ts';
import type { StationState } from '@/lib/bindings/StationState';
import type { StationView } from '@/lib/bindings/StationView';

const LABEL: Record<StationState, string> = {
  pending: 'wartet',
  ready: 'bereit',
  countdown: 'startet gleich',
  starting: 'startet',
  running: 'läuft',
  waitsForScript: 'wartet auf Skript',
  waitsForQuota: 'setzt automatisch fort',
  asking: 'fragt dich',
  waitsForYou: 'wartet auf dich',
  reported: 'gemeldet',
  done: 'fertig',
  error: 'Fehler',
  discarded: 'verworfen',
};

/** Farbfamilie eines Zustands für Punkt, Linie und Kartenrand. */
export type StationTone = 'done' | 'run' | 'reported' | 'wait' | 'error' | 'todo' | 'discarded';

const TONE: Record<StationState, StationTone> = {
  pending: 'todo',
  ready: 'todo',
  countdown: 'todo',
  starting: 'run',
  running: 'run',
  waitsForScript: 'run',
  // Neutral mit ↻ (ADR 064): Bernstein bleibt „wartet auf dich“.
  waitsForQuota: 'todo',
  asking: 'wait',
  waitsForYou: 'wait',
  // Eigene Farbe, in der Dringlichkeit wie „läuft“: Der Master entscheidet, nicht du (ADR 070).
  reported: 'reported',
  done: 'done',
  error: 'error',
  discarded: 'discarded',
};

/** Rang für die Fokus-Automatik; kleiner = dringender (wie `urgency` im Core). */
const URGENCY_RANK: Record<StationState, number> = {
  asking: 0,
  waitsForYou: 1,
  error: 2,
  countdown: 3,
  running: 4,
  starting: 4,
  waitsForScript: 4,
  waitsForQuota: 4,
  reported: 4,
  ready: 5,
  pending: 6,
  done: 7,
  discarded: 8,
};

export function stateTone(state: StationState): StationTone {
  return TONE[state];
}

/** Ton einer Station: Ein Startfehler färbt sie wie einen Fehler, obwohl ihr Zustand „bereit“ bleibt (ADR 060); eine
 *  verworfene bleibt neutral, auch mit Fehlergrund. */
export function stationTone(station: StationView): StationTone {
  return showsFailure(station) ? 'error' : TONE[shownState(station).state];
}

/** Zeigt die Station einen Startfehler? „Verworfen“ geht vor `startError`: Der Fehlergrund bleibt, färbt aber nie. */
export function showsFailure(station: StationView): boolean {
  return station.startError !== null && station.state !== 'discarded';
}

const GLYPH: Partial<Record<StationState, string>> = {
  asking: '?',
  waitsForYou: '?',
  waitsForQuota: '↻',
  reported: '↑',
  error: '!',
  discarded: '–',
};

/** Zeichen im Punkt: ein Startfehler zeigt „!“, sonst das des Zustands; keines beim Haken der fertigen Station. */
export function stationGlyph(station: StationView): string | null {
  if (showsFailure(station)) {
    return GLYPH.error ?? null;
  }
  const { state, isChecked } = shownState(station);
  return isChecked ? null : (GLYPH[state] ?? null);
}

/** Punkt einer Station: Farbe und ob der Haken der fertigen Station bleibt, solange ihre Session läuft. */
export function stationDot(station: StationView): { tone: StationTone; isChecked: boolean } {
  const { state, isChecked } = shownState(station);
  return { tone: showsFailure(station) ? 'error' : TONE[state], isChecked };
}

/** Name des Zustands für Screenreader; ein Startfehler geht vor „bereit“. */
export function stationLabel(station: StationView): string {
  return !isStartFailure(station)
    ? (liveText(station) ?? LABEL[station.state])
    : START_FAILED_LABEL;
}

/** Rang einer Station für die Fokus-Automatik: der dringendere von `state` und `live`. */
export function stationUrgencyRank(station: StationView): number {
  return Math.min(
    URGENCY_RANK[station.state],
    station.live === null ? Infinity : URGENCY_RANK[station.live],
  );
}

export function stateLabel(state: StationState): string {
  return LABEL[state];
}

export function stateIcon(state: StationState): DisplayStatus {
  return ICON[state];
}
