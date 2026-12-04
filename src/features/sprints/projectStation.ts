// Die Sprint-Station „Vorhaben“ (ADR 084) in der Oberfläche: Erkennung, Zustand des Masters und die Zeile in der
// Zeitleiste. Reine Regeln, nur Typ-Importe (Selbsttest ohne Build). Die Oberfläche zeigt, was der Kern liefert.
import type { ProjectProgress } from '../../lib/bindings/ProjectProgress.ts';
import type { ProjectStation } from '../../lib/bindings/ProjectStation.ts';
import type { StationView } from '../../lib/bindings/StationView.ts';

/** Eine Sprint-Station: Sie legt beim Start ein Vorhaben an, statt eine Session zu starten. */
export function isProjectStation(station: Pick<StationView, 'kind'>): boolean {
  return station.kind === 'project';
}

/** Die Session, deren Modell und Denkaufwand die Karte zeigt: die der Station, bei einer Sprint-Station die des
 *  Kind-Masters (sie startet keine eigene Session). */
export function agentSessionId(
  station: Pick<StationView, 'sessionId'> & {
    project?: Pick<ProjectStation, 'childMasterSessionId'> | null;
  },
): string | null {
  return station.sessionId ?? station.project?.childMasterSessionId ?? null;
}

/** Der Chip „läuft/fertig …“ im Kopf gehört der gewöhnlichen Umsetzung; in der Sprint-Ansicht sagt der Text rechts
 *  den Zustand des Sprints. */
export function showsStatusChip(isSprintView: boolean): boolean {
  return !isSprintView;
}

/** Zustand der Master-Session des Vorhabens, wie ihn der Core als `SessionStatus` meldet, dazu `asking`: Der
 *  Master wartet auf eine Antwort, die beim Nutzer liegt; `null` ohne Master („–“) und eine fremde Kennung roh. */
export function masterStateText(state: string | null): string {
  switch (state) {
    case null:
      return '–';
    case 'new':
      return 'Master noch nicht gestartet';
    case 'starting':
      return 'Master startet';
    case 'running':
      return 'Master arbeitet';
    case 'waiting':
      return 'Master wartet';
    case 'asking':
      return 'Master fragt dich';
    case 'paused':
      return 'Master pausiert';
    case 'completed':
      return 'Master ruht';
    case 'cancelled':
      return 'Master beendet';
    case 'error':
      return 'Master im Fehler';
    default:
      return `Master ${state}`;
  }
}

/** Ein Master im Fehler fällt auf; alles andere ist neutral. */
export function isMasterAlarming(state: string | null): boolean {
  return state === 'error';
}

/** „n von m“ der angenommenen Stationen des Vorhabens; ohne Zahl „–“. */
export function progressOf(progress: ProjectProgress | null): string {
  return progress === null ? '–' : `${String(progress.done)} von ${String(progress.total)}`;
}

/** Die Zeile der Station in der Zeitleiste: „Endpunkte · 12 von 20 · Master arbeitet“; ein Vorhaben, das noch
 *  nicht angelegt ist, nennt nur seinen Namen. */
export function projectRowText(
  project: Pick<ProjectStation, 'name' | 'childProjectId' | 'progress' | 'masterState'>,
): string {
  if (project.childProjectId === null) {
    return project.name;
  }
  return [project.name, progressOf(project.progress), masterStateText(project.masterState)].join(
    ' · ',
  );
}

export const PRIORITY_LABEL: Record<ProjectStation['priority'], string> = {
  high: 'hoch',
  normal: 'normal',
  low: 'niedrig',
  paused: 'pausiert',
};
