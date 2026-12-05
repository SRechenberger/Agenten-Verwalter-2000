import { useState } from 'react';
import type { ReactElement } from 'react';
import { CancelRequestCard } from '@/features/implementation/CancelRequestCard';
import {
  changeIdOf,
  flatStations,
  isBegun,
  neighbors,
  PENDING_FOCUS,
  type StationNeighbors,
  type StationRef,
} from '@/features/implementation/implementationOrder';
import {
  AGENT_TYPE_NAME_TITLE,
  BACK_TO_CURRENT_LABEL,
  BACK_TO_CURRENT_TITLE,
  SHOW_PENDING_LABEL,
  SHOW_PENDING_TITLE,
  stationMeta,
} from '@/features/implementation/implementationTexts';
import { masterOf } from '@/features/implementation/masterTexts';
import { PlanChangeCard, type ProposalOverride } from '@/features/implementation/PlanChangeCard';
import { latestSessionOf } from '@/features/implementation/stationAgent';
import { agentSessionId, isProjectStation } from '@/features/sprints/projectStation';
import { stationDisplay } from '@/features/implementation/commandStation';
import { StationCard, type CardSectionKey } from '@/features/implementation/StationCard';
import { StationDot } from '@/features/implementation/StationDot';
import { useOperatingMode } from '@/features/remote/useOperatingMode';
import { useProjectLocked } from '@/features/remote/useProjectAccess';
import type { ChangeView } from '@/lib/bindings/ChangeView';
import type { ImplementationView } from '@/lib/bindings/ImplementationView';
import type { OperatingMode } from '@/lib/bindings/OperatingMode';
import type { PendingCancel } from '@/lib/bindings/PendingCancel';
import type { PendingChange } from '@/lib/bindings/PendingChange';
import type { PhaseInput } from '@/lib/bindings/PhaseInput';
import type { PhaseView } from '@/lib/bindings/PhaseView';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { ActionError } from '@/lib/useActionError';
import './CardStack.css';
import { homeIdOf } from '@/lib/sessionHome';

interface CardStackProps {
  implementation: ImplementationView;
  /** Station, übernommene Änderung (`change:<ID>`) oder der offene Vorschlag (`plan:pending`). */
  focusedId: string;
  /** Der Fokus weicht von der Automatik ab; erst dann gibt es „Zur aktuellen“. */
  isManualFocus: boolean;
  now: number;
  changesCount: number | null;
  /** Alle Sessions: Die Karte liest daraus Modell und Denkaufwand der Session der Station und der „allgemeinen Regel“. */
  sessions: readonly SessionSummary[];
  onFocus: (focusId: string) => void;
  onBackToCurrent: () => void;
  onOpenChat: (stationId: string) => void;
  onOpenSession: (sessionId: string) => void;
  onShowChanges: (stationId: string) => void;
  onStart: (stationId: string) => void;
  onCancelCountdown: (stationId: string) => void;
  onCompleteByUser: (stationId: string, result: string) => void;
  onApplyChange: (accept: boolean) => void;
  /** „Übernehmen“ mit geänderten Werten des Vorschlags (`PlanChangeCard`). */
  onApplyEdited: (overrides: readonly ProposalOverride[]) => void;
  /** „Bestätigen“ (`true`) oder „Verwerfen“ der Anfrage „Umsetzung abbrechen?“ (ADR 066). */
  onApplyCancel: (accept: boolean) => void;
  run: ActionError['run'];
}

const ALL_OPEN: Record<CardSectionKey, boolean> = {
  flow: true,
  brief: true,
  agent: true,
  automation: true,
};

/** Stationen nach einer Übernahme. Ein Delta (`implementation_edit`) zählt neue und entfernte Stationen
 *  zum heutigen Stand; ein Vorschlag ganzer Phasen ersetzt die nicht begonnenen. */
export function stationsAfterProposal(
  implementation: ImplementationView,
  pending: PendingChange,
): number {
  if (pending.edit !== undefined) {
    const lanes: number = pending.edit.lanes.reduce(
      (sum: number, lane: PhaseInput) => sum + lane.stations.length,
      0,
    );
    return (
      implementation.stationsTotal + pending.edit.add.length + lanes - pending.edit.remove.length
    );
  }
  const kept: number = implementation.phases
    .filter((phase: PhaseView) => phase.stations.some(isBegun))
    .reduce((sum: number, phase: PhaseView) => sum + phase.stations.length, 0);
  const proposed: number = pending.phases.reduce(
    (sum: number, phase: PhaseInput) => sum + phase.stations.length,
    0,
  );
  return kept + proposed;
}

/** Die Kartei: groß die Karte im Fokus, darüber bis zu drei vorige, darunter bis zu drei kommende. */
export function CardStack({
  implementation,
  focusedId,
  isManualFocus,
  now,
  changesCount,
  sessions,
  onFocus,
  onBackToCurrent,
  onOpenChat,
  onOpenSession,
  onShowChanges,
  onStart,
  onCancelCountdown,
  onCompleteByUser,
  onApplyChange,
  onApplyEdited,
  onApplyCancel,
  run,
}: CardStackProps): ReactElement | null {
  const [openSections, setOpenSections] = useState<Record<CardSectionKey, boolean>>(ALL_OPEN);
  // Ein anderes Gerät steuert das Vorhaben, oder der Host fehlt: Die Karten zeigen, die Knöpfe ruhen.
  const isLocked: boolean = useProjectLocked(implementation.projectId);
  const operatingMode: OperatingMode = useOperatingMode(implementation.projectId);
  const pending: PendingChange | null = implementation.pendingChange;
  const changeId: string | null = changeIdOf(focusedId);
  const focusedChange: ChangeView | undefined =
    changeId === null
      ? undefined
      : implementation.changes.find((change: ChangeView) => change.id === changeId);
  const refs: StationRef[] = flatStations(implementation);
  const focusedStation: StationRef | undefined = refs.find(
    (ref: StationRef) => ref.station.id === focusedId,
  );
  const around: StationNeighbors = neighbors(implementation, focusedId);

  function renderSmall(ref: StationRef): ReactElement {
    return (
      <button
        key={ref.station.id}
        type="button"
        className="card-stack__small"
        title="Holt diese Station nach vorn"
        onClick={(): void => {
          onFocus(ref.station.id);
        }}
      >
        <StationDot station={ref.station} />
        <span className="card-stack__small-title">
          {stationDisplay(ref.station)}
          {ref.station.agentType !== null && (
            <span className="card-stack__small-agent" title={AGENT_TYPE_NAME_TITLE}>
              {ref.station.agentType}
            </span>
          )}
        </span>
        <span className="card-stack__small-meta">{stationMeta(ref.station, now)}</span>
      </button>
    );
  }

  function renderCurrent(): ReactElement | null {
    if (focusedId === PENDING_FOCUS && pending !== null) {
      return (
        <PlanChangeCard
          key={pending.at}
          kind="proposal"
          sessionNumber={pending.sessionNumber}
          at={pending.at}
          summary={pending.summary}
          stationsBefore={implementation.stationsTotal}
          stationsAfter={stationsAfterProposal(implementation, pending)}
          edit={pending.edit ?? null}
          stations={refs}
          projectId={homeIdOf(implementation)}
          sessions={sessions}
          onApply={onApplyChange}
          onApplyEdited={onApplyEdited}
          isLocked={isLocked}
        />
      );
    }
    if (focusedChange !== undefined) {
      return (
        <PlanChangeCard
          kind="applied"
          sessionNumber={focusedChange.sessionNumber}
          at={focusedChange.at}
          summary={focusedChange.summary}
          stationsBefore={focusedChange.stationsBefore}
          stationsAfter={focusedChange.stationsAfter}
          onOpenChat={(): void => {
            onOpenSession(focusedChange.sessionId);
          }}
        />
      );
    }
    if (focusedStation === undefined) {
      return null;
    }
    const stationSessionId: string | null = agentSessionId(focusedStation.station);
    return (
      <StationCard
        key={focusedStation.station.id}
        implementationId={implementation.id}
        masterSessionId={implementation.masterSessionId}
        projectId={homeIdOf(implementation)}
        isImplementationCancelled={implementation.cancelledAt !== null}
        stationRef={focusedStation}
        refs={refs}
        isImplementationAutomatic={implementation.autoStart}
        isImplementationResuming={implementation.autoResume}
        now={now}
        operatingMode={operatingMode}
        session={
          stationSessionId === null
            ? null
            : (sessions.find((session: SessionSummary) => session.id === stationSessionId) ?? null)
        }
        // Eine Sprint-Station startet keine eigene Session: Ohne Kind-Master gilt keine Regel, auch nicht die
        // des Sprint-Masters (Taiga 366).
        ruleSession={
          isProjectStation(focusedStation.station)
            ? null
            : latestSessionOf(sessions, homeIdOf(implementation))
        }
        changesCount={changesCount}
        openSections={openSections}
        onToggleSection={(key: CardSectionKey): void => {
          setOpenSections((current: Record<CardSectionKey, boolean>) => ({
            ...current,
            [key]: !current[key],
          }));
        }}
        run={run}
        onFocus={onFocus}
        onOpenChat={onOpenChat}
        onShowChanges={onShowChanges}
        onStart={onStart}
        onCancelCountdown={onCancelCountdown}
        onCompleteByUser={onCompleteByUser}
        master={implementation.masterMissing ? null : masterOf(implementation, sessions)}
        isLocked={isLocked}
      />
    );
  }

  const request: PendingCancel | null = implementation.pendingCancel;
  // Die Anfrage eines Agenten steht über der Kartei, egal welche Karte im Fokus ist.
  const requestCard: ReactElement | null =
    request === null ? null : (
      <CancelRequestCard request={request} isLocked={isLocked} onApply={onApplyCancel} />
    );
  const current: ReactElement | null = renderCurrent();
  if (current === null) {
    return requestCard === null ? null : <div className="card-stack">{requestCard}</div>;
  }
  const canShowPending: boolean = pending !== null && focusedId !== PENDING_FOCUS;
  return (
    <div className="card-stack" aria-live="polite">
      {requestCard}
      <div className="card-stack__bar">
        <span className="card-stack__label">Kartei</span>
        {canShowPending && (
          <button
            type="button"
            className="card-stack__back"
            title={SHOW_PENDING_TITLE}
            onClick={(): void => {
              onFocus(PENDING_FOCUS);
            }}
          >
            {SHOW_PENDING_LABEL}
          </button>
        )}
        {isManualFocus && (
          <button
            type="button"
            className="card-stack__back"
            title={BACK_TO_CURRENT_TITLE}
            onClick={onBackToCurrent}
          >
            {BACK_TO_CURRENT_LABEL}
          </button>
        )}
      </div>
      <div className="card-stack__previous">{around.previous.map(renderSmall)}</div>
      <div className="card-stack__current">{current}</div>
      <div className="card-stack__next">{around.next.map(renderSmall)}</div>
      <p className="card-stack__hint">
        <kbd>↑</kbd> <kbd>↓</kbd> blättern durch die Stationen.
      </p>
    </div>
  );
}
