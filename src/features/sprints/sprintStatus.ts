// Regeln der Sprint-Oberfläche (ADR 084, Taiga 353): Zustand und Knöpfe eines Sprints, Verzug aus Zeitraum und
// heutigem Datum, Fortschritt „n von m“ und welche Vorhaben unter dem Sprint stehen (L-A). Reine Regeln, nur
// Typ-Importe (Selbsttest ohne Build). Die Oberfläche zeigt, was der Kern liefert; sie startet nichts nach Kalender.
import type { ImplementationView } from '../../lib/bindings/ImplementationView.ts';
import type { ProjectProgress } from '../../lib/bindings/ProjectProgress.ts';
import type { Sprint } from '../../lib/bindings/Sprint.ts';
import type { ProjectStation } from '../../lib/bindings/ProjectStation.ts';

/** Ein Sprint, der weder abgeschlossen noch abgebrochen ist. */
export function isSprintOpen(sprint: Pick<Sprint, 'finishedAt' | 'cancelledAt'>): boolean {
  return sprint.finishedAt === null && sprint.cancelledAt === null;
}

/** Ob die Zeilen unter einem Sprint in der Leiste stehen (Taiga 366): Ein offener Sprint zeigt sie immer, ein
 *  abgeschlossener oder abgebrochener steht eingeklappt, nur mit seiner Zeile. Der Chevron (`choice`, die Wahl
 *  des Nutzers; `undefined` ohne Wahl) klappt seinen Master auf, und die offene Session unter ihm hält ihn auf. */
export function isSprintExpanded(
  sprint: Pick<Sprint, 'finishedAt' | 'cancelledAt'>,
  choice: boolean | undefined,
  containsActive: boolean,
): boolean {
  return isSprintOpen(sprint) || (choice ?? containsActive);
}

export type SprintPhase = 'planning' | 'running' | 'paused' | 'finished' | 'cancelled';

/** Wo der Sprint steht: in Planung (nicht gestartet), läuft, pausiert, abgeschlossen oder abgebrochen. */
export function sprintPhase(
  sprint: Pick<Sprint, 'started' | 'paused' | 'finishedAt' | 'cancelledAt'>,
): SprintPhase {
  if (sprint.cancelledAt !== null) {
    return 'cancelled';
  }
  if (sprint.finishedAt !== null) {
    return 'finished';
  }
  if (!sprint.started) {
    return 'planning';
  }
  return sprint.paused ? 'paused' : 'running';
}

export const PHASE_LABEL: Record<SprintPhase, string> = {
  planning: 'in Planung',
  running: 'läuft',
  paused: 'pausiert',
  finished: 'abgeschlossen',
  cancelled: 'abgebrochen',
};

/** Die Knöpfe des Sprints: „▶ Sprint starten“ nur vor dem Start und solange die Umsetzung eine Station startet
 *  (`startShown`, `showsStartButton`), „Pausieren“ und „Fortsetzen“ nur beim gestarteten, „Abbrechen“ beim
 *  offenen Sprint. */
export interface SprintButtons {
  start: boolean;
  pause: boolean;
  resume: boolean;
  cancel: boolean;
}

export function sprintButtons(
  sprint: Pick<Sprint, 'started' | 'paused' | 'finishedAt' | 'cancelledAt'>,
  startShown: boolean,
): SprintButtons {
  const isOpen: boolean = isSprintOpen(sprint);
  return {
    start: isOpen && !sprint.started && startShown,
    pause: isOpen && sprint.started && !sprint.paused,
    resume: isOpen && sprint.started && sprint.paused,
    cancel: isOpen,
  };
}

export type Delay =
  | { kind: 'none' }
  /** Der Zeitraum beginnt in `days` Tagen. */
  | { kind: 'before'; days: number }
  /** Heute liegt im Zeitraum; `daysLeft` bis zum Ende, ohne Ende `null`. */
  | { kind: 'inRange'; daysLeft: number | null }
  /** Das Ende liegt `days` Tage zurück. */
  | { kind: 'overdue'; days: number };

const DAY_MS = 86_400_000;

/** Ein Datum `YYYY-MM-DD` als Tag seit der Epoche (UTC, ohne Zeitzone und Sommerzeit); ungültig `null`. */
function dayNumber(date: string): number | null {
  const match: RegExpExecArray | null = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  if (match === null) {
    return null;
  }
  const time: number = Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  return Number.isNaN(time) ? null : Math.round(time / DAY_MS);
}

/** Heute als `YYYY-MM-DD` in der Ortszeit. */
export function todayOf(now: Date): string {
  const month: string = String(now.getMonth() + 1).padStart(2, '0');
  const day: string = String(now.getDate()).padStart(2, '0');
  return `${String(now.getFullYear())}-${month}-${day}`;
}

/** Verzug aus Zeitraum und heutigem Datum (E8, nur Anzeige): vor dem Beginn, im Zeitraum, überzogen; ohne
 *  Ende gibt es keinen Verzug, ohne Zeitraum nichts. Ein abgeschlossener oder abgebrochener Sprint hat keinen. */
export function delayOf(
  sprint: Pick<Sprint, 'startsOn' | 'endsOn' | 'finishedAt' | 'cancelledAt'>,
  today: string,
): Delay {
  const now: number | null = dayNumber(today);
  const start: number | null = sprint.startsOn === null ? null : dayNumber(sprint.startsOn);
  const end: number | null = sprint.endsOn === null ? null : dayNumber(sprint.endsOn);
  if (!isSprintOpen(sprint) || now === null || (start === null && end === null)) {
    return { kind: 'none' };
  }
  if (start !== null && now < start) {
    return { kind: 'before', days: start - now };
  }
  if (end !== null && now > end) {
    return { kind: 'overdue', days: now - end };
  }
  return { kind: 'inRange', daysLeft: end === null ? null : end - now };
}

function days(count: number, dative = false): string {
  if (count === 1) {
    return '1 Tag';
  }
  return `${String(count)} ${dative ? 'Tagen' : 'Tage'}`;
}

/** „1 Tag Verzug“, „beginnt in 3 Tagen“, „noch 5 Tage“; leer ohne Angabe. */
export function delayText(delay: Delay): string {
  switch (delay.kind) {
    case 'overdue':
      return `${days(delay.days)} Verzug`;
    case 'before':
      return delay.days === 1 ? 'beginnt morgen' : `beginnt in ${days(delay.days, true)}`;
    case 'inRange':
      if (delay.daysLeft === null) {
        return '';
      }
      return delay.daysLeft === 0 ? 'endet heute' : `noch ${days(delay.daysLeft)}`;
    case 'none':
      return '';
  }
}

/** `YYYY-MM-DD` als `TT.MM.`; mit `withYear` als `TT.MM.JJJJ`. Ungültiges bleibt, wie es ist. */
function germanDate(date: string, withYear: boolean): string {
  const match: RegExpExecArray | null = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  if (match === null) {
    return date;
  }
  return `${match[3] ?? ''}.${match[2] ?? ''}.${withYear ? (match[1] ?? '') : ''}`;
}

/** Der Zeitraum in der Leiste: „30.11.–07.12.“, „ab 30.11.“, „bis 07.12.“; leer ohne Angabe. */
export function periodText(sprint: Pick<Sprint, 'startsOn' | 'endsOn'>): string {
  const { startsOn, endsOn } = sprint;
  if (startsOn !== null && endsOn !== null) {
    return `${germanDate(startsOn, false)}–${germanDate(endsOn, false)}`;
  }
  if (startsOn !== null) {
    return `ab ${germanDate(startsOn, false)}`;
  }
  return endsOn === null ? '' : `bis ${germanDate(endsOn, false)}`;
}

/** Der Zeitraum im Kopf der Ansicht, mit Jahr: „30.11.2026 – 07.12.2026“. */
export function periodFullText(sprint: Pick<Sprint, 'startsOn' | 'endsOn'>): string {
  const { startsOn, endsOn } = sprint;
  if (startsOn !== null && endsOn !== null) {
    return `${germanDate(startsOn, true)} – ${germanDate(endsOn, true)}`;
  }
  if (startsOn !== null) {
    return `ab ${germanDate(startsOn, true)}`;
  }
  return endsOn === null ? '' : `bis ${germanDate(endsOn, true)}`;
}

/** Was die Platzierung von einer Umsetzung wissen muss: ihren Sprint und das Vorhaben je Sprint-Station. */
export interface SprintPlan {
  sprintId: string | null;
  phases: readonly {
    stations: readonly { project: Pick<ProjectStation, 'childProjectId'> | null }[];
  }[];
}

/** Die Stationen aller Phasen der Umsetzung, in Plan-Reihenfolge. */
function stationsOf(
  implementation: Pick<SprintPlan, 'phases'>,
): SprintPlan['phases'][number]['stations'][number][] {
  return implementation.phases.flatMap((phase) => [...phase.stations]);
}

/** Fortschritt des Sprints: angenommene von allen Sprint-Stationen; ohne Umsetzung `null`. */
export function sprintProgress(
  implementation: Pick<ImplementationView, 'stationsDone' | 'stationsTotal'> | null,
): ProjectProgress | null {
  return implementation === null
    ? null
    : { done: implementation.stationsDone, total: implementation.stationsTotal };
}

/** „2/5“ in der Leiste; leer ohne Stationen. */
export function progressShort(progress: ProjectProgress | null): string {
  return progress === null || progress.total === 0
    ? ''
    : `${String(progress.done)}/${String(progress.total)}`;
}

/** „2 von 5 angenommen“ im Kopf der Ansicht. */
export function progressLong(progress: ProjectProgress | null): string {
  return progress === null || progress.total === 0
    ? 'keine Sprint-Stationen'
    : `${String(progress.done)} von ${String(progress.total)} angenommen`;
}

/** Wohin die Vorhaben der offenen Sprints gehören (L-A): Sprint-ID → die Vorhaben, die seine Sprint-Stationen
 *  angelegt haben, in der Reihenfolge des Plans. Ein abgeschlossener oder abgebrochener Sprint fehlt: Seine
 *  Vorhaben stehen wieder in der allgemeinen Liste. */
export function projectsUnderSprints(
  sprints: readonly Pick<Sprint, 'id' | 'finishedAt' | 'cancelledAt'>[],
  implementations: readonly SprintPlan[],
): Map<string, string[]> {
  const result = new Map<string, string[]>();
  for (const sprint of sprints) {
    if (!isSprintOpen(sprint)) {
      continue;
    }
    const ids: string[] = [];
    for (const implementation of implementations) {
      if (implementation.sprintId !== sprint.id) {
        continue;
      }
      for (const station of stationsOf(implementation)) {
        const childId: string | null | undefined = station.project?.childProjectId;
        if (childId !== null && childId !== undefined && !ids.includes(childId)) {
          ids.push(childId);
        }
      }
    }
    result.set(sprint.id, ids);
  }
  return result;
}

/** Die Vorhaben unter einem Sprint; bei einem geschlossenen Sprint keine, seine Zeile bleibt trotzdem. */
export function projectsOfSprint(
  placement: ReadonlyMap<string, readonly string[]>,
  sprintId: string,
): readonly string[] {
  return placement.get(sprintId) ?? [];
}

/** Alle Vorhaben, die unter einem Sprint stehen. */
export function underSprintIds(placement: ReadonlyMap<string, readonly string[]>): Set<string> {
  return new Set<string>([...placement.values()].flat());
}

/** Ein Postfach-Ordner je Sprint (Entwurf 6): was zu ihm gehört, sind die Karten des Sprint-Masters (sie tragen
 *  die ID des Sprints als `projectId`) und aller Vorhaben seiner Sprint-Stationen, auch eines abgeschlossenen. */
export function sprintScopes(
  sprints: readonly Pick<Sprint, 'id'>[],
  implementations: readonly SprintPlan[],
): Map<string, ReadonlySet<string>> {
  const result = new Map<string, ReadonlySet<string>>();
  for (const sprint of sprints) {
    const ids = new Set<string>([sprint.id]);
    for (const implementation of implementations) {
      if (implementation.sprintId === sprint.id) {
        for (const station of stationsOf(implementation)) {
          const childId: string | null | undefined = station.project?.childProjectId;
          if (childId !== null && childId !== undefined) {
            ids.add(childId);
          }
        }
      }
    }
    result.set(sprint.id, ids);
  }
  return result;
}
