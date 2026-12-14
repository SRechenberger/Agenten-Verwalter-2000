// Beschriftungen und Infotexte der Sprint-Oberfläche (ADR 084, Taiga 353). Reine Texte und Eingaberegeln, keine
// Importe (Selbsttest ohne Build); Typen werden von Node gestrichen.
import type { HandStations } from '../../lib/bindings/HandStations.ts';

export const SPRINTS_HEADING = 'Sprints';
export const NEW_SPRINT_LABEL = 'Neuer Sprint';
export const NEW_SPRINT_TITLE =
  'Legt einen Sprint an: ein Planer-Master liest den Auftrag und legt die Sprint-Stationen an, je eine für ein Vorhaben';

export const START_SPRINT_LABEL = '▶ Sprint starten';
export const START_SPRINT_TITLE =
  'Startet die Sprint-Stationen, die bereit sind: Jede legt ihr Vorhaben samt Master an, höchstens „Parallel max.“ gleichzeitig. Der Master wartet wie jede Session auf einen Platz der globalen Grenze.';
export const PAUSE_SPRINT_LABEL = '⏸ Sprint pausieren';
/** Der Name für Screenreader: ohne das Symbol, das ihn sonst vorlesen würde. */
export const PAUSE_SPRINT_ARIA_LABEL = 'Sprint pausieren';
export const PAUSE_SPRINT_TITLE =
  'Hält den Sprint an: keine neue Sprint-Station startet, und seine Vorhaben gelten als pausiert. Ihre eigene Priorität bleibt.';
export const RESUME_SPRINT_LABEL = 'Fortsetzen';
export const RESUME_SPRINT_TITLE =
  'Setzt den Sprint fort: Seine Vorhaben laufen wieder, und was fällig ist, startet.';
export const CANCEL_SPRINT_TITLE =
  'Beendet den Sprint: Es startet keine neue Sprint-Station mehr. Laufende Vorhaben laufen weiter und stehen danach in der allgemeinen Liste.';
export const DELAY_TITLE =
  'Verzug aus Zeitraum und heutigem Datum. Nur eine Anzeige: Der Verwalter startet und stoppt nichts nach Kalender.';
export const PROGRESS_TITLE = 'Angenommene von allen Sprint-Stationen';
export const GOAL_LABEL = 'Ziel';

export const PERIOD_NOTE =
  'Der Zeitraum ist nur eine Anzeige: Der Verwalter zeigt den Verzug, startet aber nichts nach Kalender.';
export const PARALLEL_NOTE =
  'Parallel max.: so viele Vorhaben des Sprints laufen gleichzeitig. Leer = unbegrenzt; die Grenze der Agenten gilt weiter.';

/** Handstationen (Taiga 436): was mit einer vom Master freigegebenen Station „durch dich“ oder Befehls-Station geschieht. */
export const HAND_STATIONS_LABEL = 'Handstationen';
export const DEFAULT_HAND_STATIONS: HandStations = 'forward';
export const HAND_STATIONS_OPTIONS: readonly { value: HandStations; label: string }[] = [
  { value: 'forward', label: 'an den Nutzer weitergeben' },
  { value: 'confirm', label: 'automatisch bestätigen' },
];
export const HAND_STATIONS_NOTE =
  'Handstationen: Bei „automatisch bestätigen“ bestätigt der Sprint-Master freigegebene Handstationen, auch Push und Merge, und gibt weiter, was eine Handlung des Nutzers verlangt.';

export function handStationsText(handStations: HandStations): string {
  return (
    HAND_STATIONS_OPTIONS.find((option) => option.value === handStations)?.label ?? handStations
  );
}

export const START_NOTE =
  'Der Planer liest den Auftrag und legt die Sprint-Stationen mit implementation_create an. Gestartet wird erst mit „▶ Sprint starten“.';

export const MASTER_LABEL = 'Sprint-Master';
export const MASTER_JUMP_TITLE = 'Öffnet die Master-Session des Vorhabens';
export const PROJECT_JUMP_TITLE = 'Öffnet die Übersicht des Vorhabens';

export function cancelSprintQuestion(title: string): string {
  return `Sprint „${title}“ abbrechen? Es startet keine neue Sprint-Station mehr, laufende Vorhaben laufen weiter und stehen danach in der allgemeinen Liste.`;
}

/** „Parallel max.“ aus dem Feld: leer = unbegrenzt (`null`), sonst eine ganze Zahl ab 1; alles andere ist ungültig. */
export function parallelFromText(text: string): { value: number | null; invalid: boolean } {
  const trimmed: string = text.trim();
  if (trimmed === '') {
    return { value: null, invalid: false };
  }
  if (!/^\d{1,4}$/.test(trimmed) || Number(trimmed) < 1) {
    return { value: null, invalid: true };
  }
  return { value: Number(trimmed), invalid: false };
}

export function parallelText(parallelMax: number | null): string {
  return parallelMax === null ? 'unbegrenzt' : String(parallelMax);
}
