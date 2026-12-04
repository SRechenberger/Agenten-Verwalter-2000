import { activityLabel } from '../background/activityTexts.ts';
import {
  displayStatus,
  HANDOFF_LABEL,
  metaLine,
  scriptLabel,
  type DisplayStatus,
} from '../sessions/sessionStatus.ts';
import { homeIdOf } from '../../lib/sessionHome.ts';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';

/** Vom Dringendsten zum Unwichtigsten — die dringendste Session bestimmt das Symbol des Vorhabens. */
export const URGENCY: readonly DisplayStatus[] = [
  'waiting',
  'error',
  'running',
  'starting',
  'script',
  'paused',
  'handoff',
  'new',
  'completed',
  'cancelled',
];

const SHORT_STATUS: Record<DisplayStatus, string> = {
  handoff: HANDOFF_LABEL,
  starting: 'startet',
  running: 'läuft',
  waiting: 'wartet auf dich',
  script: 'wartet auf Skript',
  paused: 'pausiert',
  new: 'neu',
  error: 'Fehler',
  completed: 'abgeschlossen',
  cancelled: 'abgebrochen',
};

/** Sessions eines Vorhabens, aufsteigend nach Nummer; mit der ID eines Sprints die des Sprints (ADR 084,
 *  `homeIdOf`). */
export function sessionsOf(homeId: string, sessions: readonly SessionSummary[]): SessionSummary[] {
  return sessions
    .filter((session: SessionSummary) => homeIdOf(session) === homeId)
    .sort((first: SessionSummary, second: SessionSummary) => first.number - second.number);
}

/** Sessions mit eigener Zeile: Stationen einer Umsetzung erscheinen nur in deren Ansicht (ADR 048),
 *  zählen aber in Aktivität und Ungelesen des Vorhabens mit. */
export function visibleSessions(sessions: readonly SessionSummary[]): SessionSummary[] {
  return sessions.filter((session: SessionSummary) => session.stationOf === null);
}

/** Die Session, die die Hauptfläche zeigt: die gewählte, sonst die zuletzt aktive mit eigener Zeile.
 *  Der Rückfall nimmt nie eine Station (ADR 048, 065): Sie hat keine Zeile, auf die er zeigen könnte. */
export function chooseSession(
  sessions: readonly SessionSummary[],
  activeSessionId: string | null,
): SessionSummary | undefined {
  return (
    sessions.find((session: SessionSummary) => session.id === activeSessionId) ??
    visibleSessions(sessions)[0]
  );
}

/** Sessions eines Vorhabens, die neueste Nummer zuerst — die Reihenfolge in der Sidebar (Taiga 101). */
export function sessionsByNumber(
  projectId: string,
  sessions: readonly SessionSummary[],
): SessionSummary[] {
  return sessionsOf(projectId, sessions).reverse();
}

export function hasUnread(sessions: readonly SessionSummary[]): boolean {
  return sessions.some((session: SessionSummary) => session.unread);
}

/** Die dringendste Session; bei Gleichstand die mit der höheren Nummer. */
export function mostUrgent(sessions: readonly SessionSummary[]): SessionSummary | null {
  let best: SessionSummary | null = null;
  for (const session of sessions) {
    if (best === null) {
      best = session;
      continue;
    }
    const rank: number = URGENCY.indexOf(displayStatus(session, sessions));
    const bestRank: number = URGENCY.indexOf(displayStatus(best, sessions));
    if (rank < bestRank || (rank === bestRank && session.number > best.number)) {
      best = session;
    }
  }
  return best;
}

/** Die Session, von der die Metazeile des Vorhabens spricht: die dringendste mit eigener Zeile.
 *  Text, Farbe und Ticken der Zeile kommen alle aus ihr; Symbol und „erledigt“ zählen die Stationen mit. */
export function metaSession(allSessions: readonly SessionSummary[]): SessionSummary | null {
  return mostUrgent(visibleSessions(allSessions));
}

/** Zweite Zeile eines Vorhabens in der Sidebar; `null`, wenn es nichts Nützliches zu sagen gibt.
 *  Sie zählt und nennt nur Sessions mit eigener Zeile; eine Station zeigt ihren Zustand an ihrer
 *  Zeile oder an der Marke der Umsetzung. */
export function projectMetaLine(
  allSessions: readonly SessionSummary[],
  now: number,
): string | null {
  const sessions: SessionSummary[] = visibleSessions(allSessions);
  const urgent: SessionSummary | null = metaSession(allSessions);
  if (urgent === null) {
    return null;
  }
  const status: DisplayStatus = displayStatus(urgent, sessions);
  if (sessions.length === 1) {
    const activity: string | null = activityLabel(urgent, now);
    if (activity !== null) {
      return activity;
    }
    if (status === 'script' && urgent.awaitedScript !== null) {
      return scriptLabel(urgent.awaitedScript, now);
    }
    return status === 'handoff' ? HANDOFF_LABEL : metaLine(urgent);
  }
  if (status === 'completed' || status === 'cancelled') {
    return null;
  }
  return `${String(sessions.length)} Sessions · #${String(urgent.number)} ${SHORT_STATUS[status]}`;
}
