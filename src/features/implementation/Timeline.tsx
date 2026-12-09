import {
  isCommandStation,
  isMessageStation,
  recipientText,
  stationDisplay,
  stepsSummary,
  stepsTitle,
} from '@/features/implementation/commandStation';
import { Fragment, useState, type ReactElement } from 'react';
import { agentSessionId, projectRowText } from '@/features/sprints/projectStation';
import {
  changeFocusId,
  flatStations,
  isBegun,
  type StationRef,
} from '@/features/implementation/implementationOrder';
import {
  AUTO_RESUME_GLYPH,
  AUTO_RESUME_LABEL,
  AUTOMATIC_MARK,
  AUTOMATIC_MARK_TITLE,
  BY_USER_MARK,
  BY_USER_MARK_TITLE,
  CHANGE_MARKER_TITLE,
  changeMarkerText,
  CHIP_TITLE,
  DONE_BY_USER_LABEL,
  DONE_BY_USER_TITLE,
  END_OF_PLAN_CHIP,
  MANUAL_MARK,
  MANUAL_MARK_TITLE,
  metaTitle,
  NEXT_LEAD,
  NO_PHASES,
  PHASE_MARK_LABEL,
  PHASE_MARK_TITLE,
  ROW_OPEN_CHAT_TITLE,
  ROW_OPEN_LABEL,
  ROW_OPEN_TITLE,
  ROW_START_LABEL,
  ROW_START_TITLE,
  ROW_TITLE,
  rowResumeTitle,
  rowStateText,
  shortEffort,
  shortModel,
  stageTitle,
  stampText,
  START_STATION_CHIP,
  START_STATION_HINT,
  TIMELINE_LABEL,
  CANCEL_COUNTDOWN_LABEL,
  CANCEL_COUNTDOWN_TITLE,
  waitsOnLead,
  ENDPOINT_META_TITLE,
} from '@/features/implementation/implementationTexts';
import {
  cardAgentFacts,
  latestSessionOf,
  type CardAgentFacts,
} from '@/features/implementation/stationAgent';
import { RELEASED_CHIP, RELEASED_TITLE, returnsChip } from '@/features/implementation/masterTexts';
import { DoneConfirm } from '@/features/implementation/DoneConfirm';
import { asksBeforeDone, isDoneByYou } from '@/features/implementation/stationControls';
import { StationDot } from '@/features/implementation/StationDot';
import { showsFailure } from '@/features/implementation/stationState';
import { type WaitChip, isSettled, waitChip } from '@/features/implementation/stationLive';
import { choiceLabel, stationEndpointOf } from '@/features/implementation/stationProvider';
import {
  isQuotaHeld,
  messageWaitText,
  quotaHeldUntil,
  sessionWaitPosition,
} from '@/features/queue/queueTexts';
import { useEndpointList, useOperatingMode } from '@/features/remote/useOperatingMode';
import type { ChangeView } from '@/lib/bindings/ChangeView';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointChoice } from '@/lib/bindings/EndpointChoice';
import type { ImplementationView } from '@/lib/bindings/ImplementationView';
import type { OperatingMode } from '@/lib/bindings/OperatingMode';
import type { AgentQueue } from '@/lib/bindings/AgentQueue';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { StationView } from '@/lib/bindings/StationView';
import { useAgentQueueStore, waitQueuesOf } from '@/stores/agentQueue';
import { TempoStation } from '@/features/tempo/TempoStation';
import { sessionTitle } from '@/features/tempo/tempoTexts';
import './Timeline.css';
import { homeIdOf } from '@/lib/sessionHome';

interface TimelineProps {
  implementation: ImplementationView;
  focusedId: string | null;
  now: number;
  /** Alle Sessions: Modell und Denkaufwand gestarteter Stationen kommen aus ihrer Session. */
  sessions: readonly SessionSummary[];
  /** Gesperrt, solange ein anderes Gerät das Vorhaben steuert oder der Host fehlt. */
  isLocked: boolean;
  /** Station oder Änderungsmarke (`change:<ID>`) nach vorn holen. */
  onFocus: (focusId: string) => void;
  onOpenChat: (stationId: string) => void;
  onStart: (stationId: string) => void;
  onCancelCountdown: (stationId: string) => void;
  /** ↻ der Zeile: schreibt den Wert nur dieser Station. */
  onSetAutoResume: (stationId: string, enabled: boolean) => void;
  /** „Erledigt“ der Zeile an einer Station „durch dich“, mit dem Standardtext (#136). */
  onCompleteByUser: (stationId: string) => void;
}

/** Eine Stufe: die Stationen mit derselben errechneten Stufe, in Plan-Reihenfolge. */
interface StageGroup {
  level: number;
  refs: StationRef[];
}

function stageGroups(refs: readonly StationRef[]): StageGroup[] {
  const groups: StageGroup[] = [];
  for (const ref of refs) {
    const last: StageGroup | undefined = groups[groups.length - 1];
    if (last !== undefined && last.level === ref.station.level) {
      last.refs.push(ref);
    } else {
      groups.push({ level: ref.station.level, refs: [ref] });
    }
  }
  return groups;
}

/** Die Zeitleiste nach Entwurf 1 (ADR 061): je Stufe eine Überschrift, darunter je Station eine Zeile
 *  mit Lane, Modell und Denkaufwand, Marken und Zustand, in der zweiten Zeile die Kanten als Chips. */
export function Timeline({
  implementation,
  focusedId,
  now,
  sessions,
  isLocked,
  onFocus,
  onOpenChat,
  onStart,
  onCancelCountdown,
  onSetAutoResume,
  onCompleteByUser,
}: TimelineProps): ReactElement {
  /** Station, deren „Erledigt“ gerade nachfragt (ohne Freigabe des Masters). */
  const [askingDoneId, setAskingDoneId] = useState<string | null>(null);
  const operatingMode: OperatingMode = useOperatingMode(implementation.projectId);
  const endpoints: Endpoint[] = useEndpointList();
  const queue: AgentQueue | null = useAgentQueueStore((state) => state.queue);
  const hostQueues: Readonly<Record<string, AgentQueue>> = useAgentQueueStore(
    (state) => state.hostQueues,
  );
  const waitQueues: (AgentQueue | null)[] = waitQueuesOf({ queue, hostQueues });
  const refs: StationRef[] = flatStations(implementation);
  const byPlanId = new Map<string, StationRef>(
    refs.map((ref: StationRef) => [ref.station.planId, ref]),
  );
  const byId = new Map<string, StationRef>(refs.map((ref: StationRef) => [ref.station.id, ref]));
  const ruleSession: SessionSummary | null = latestSessionOf(sessions, homeIdOf(implementation));

  /** „Nachricht wartet · Platz n“ vor dem Zustand, sonst der Zustand (ADR 068). */
  function rowText(station: StationView): string {
    const position: number | null =
      station.sessionId === null ? null : sessionWaitPosition(waitQueues, station.sessionId);
    return position === null
      ? rowStateText(station, now, isQuotaHeld(waitQueues, station.id))
      : messageWaitText(position);
  }

  function sessionById(id: string | null): SessionSummary | null {
    return id === null
      ? null
      : (sessions.find((session: SessionSummary) => session.id === id) ?? null);
  }

  function sessionOf(station: StationView): SessionSummary | null {
    return sessionById(station.sessionId);
  }

  /** Ein Chip zu einer Station: `after` nennt Plan-Kennungen, `next` die `id` der Stationen (Core, `link_view`). */
  function renderChip(key: string, target: StationRef | undefined): ReactElement | null {
    if (target === undefined) {
      return null;
    }
    const isDone: boolean = target.station.state === 'done';
    return (
      <button
        key={key}
        type="button"
        className={`timeline__chip${isDone ? ' timeline__chip--ok' : ''}`}
        title={CHIP_TITLE}
        onClick={(): void => {
          onFocus(target.station.id);
        }}
      >
        {stationDisplay(target.station)}
        {isDone && ' ✓'}
      </button>
    );
  }

  function renderSub(station: StationView): ReactElement {
    const begun: boolean = isBegun(station);
    return (
      <span className="timeline__sub">
        {station.after.length > 0 ? (
          <>
            {waitsOnLead(begun)}{' '}
            {station.after.map((planId: string) => renderChip(planId, byPlanId.get(planId)))}
          </>
        ) : (
          <>
            <span className="timeline__chip timeline__chip--static">{START_STATION_CHIP}</span>
            {!begun && START_STATION_HINT}
          </>
        )}
        {' · '}
        {station.next.length > 0 ? (
          <>
            {NEXT_LEAD} {station.next.map((id: string) => renderChip(id, byId.get(id)))}
          </>
        ) : (
          <span className="timeline__chip timeline__chip--static">{END_OF_PLAN_CHIP}</span>
        )}
      </span>
    );
  }

  /** „Opus · hoch“ hinter dem Titel, bei „durch dich“ die Marke; dazu die Abweichung von „Automatisch starten“. */
  function renderMeta(station: StationView): ReactElement {
    if (station.project !== null) {
      return (
        <span className="timeline__meta" title={station.project.name}>
          {projectRowText(station.project)}
        </span>
      );
    }
    if (isCommandStation(station) && station.command !== null) {
      return (
        <span className="timeline__meta timeline__meta--steps" title={stepsTitle(station.command)}>
          {stepsSummary(station.command)}
        </span>
      );
    }
    if (isMessageStation(station) && station.message !== null) {
      return (
        <span className="timeline__meta" title={station.message.text}>
          {recipientText(
            station.message.to,
            refs.map((ref: StationRef) => ref.station),
          )}
        </span>
      );
    }
    if (station.byUser) {
      return (
        <span className="timeline__meta" title={BY_USER_MARK_TITLE}>
          {BY_USER_MARK}
        </span>
      );
    }
    const session: SessionSummary | null = sessionById(agentSessionId(station));
    const facts: CardAgentFacts = cardAgentFacts(station, operatingMode, session, ruleSession);
    // Auf einem Endpunkt steht dessen Modell statt „Modell · Denkaufwand“ (ADR 083, Taiga 366).
    const endpoint: EndpointChoice | null = stationEndpointOf(station, session);
    const text: string =
      endpoint === null
        ? [
            facts.model === null ? null : shortModel(facts.model.value),
            facts.effort === null ? null : shortEffort(facts.effort.value),
          ]
            .filter((part: string | null): part is string => part !== null)
            .join(' · ')
        : choiceLabel(endpoints, endpoint);
    const isWaiting: boolean = !isBegun(station);
    const isManual: boolean = isWaiting && station.autoStart === false && implementation.autoStart;
    const isAutomatic: boolean =
      isWaiting && station.autoStart === true && !implementation.autoStart;
    return (
      <>
        {text !== '' && (
          <span
            className="timeline__meta"
            title={
              endpoint === null
                ? metaTitle(facts.model, facts.effort, facts.isStarted)
                : ENDPOINT_META_TITLE
            }
          >
            {text}
          </span>
        )}
        {isManual && (
          <span className="timeline__mark" title={MANUAL_MARK_TITLE}>
            {MANUAL_MARK}
          </span>
        )}
        {isAutomatic && (
          <span className="timeline__mark" title={AUTOMATIC_MARK_TITLE}>
            {AUTOMATIC_MARK}
          </span>
        )}
      </>
    );
  }

  function renderAction(station: StationView): ReactElement | null {
    const action = (label: string, title: string, onClick: () => void): ReactElement => (
      <button
        type="button"
        className="timeline__mini"
        title={title}
        disabled={isLocked}
        onClick={onClick}
      >
        {label}
      </button>
    );
    switch (station.state) {
      case 'ready':
        return action(ROW_START_LABEL, ROW_START_TITLE, (): void => {
          onStart(station.id);
        });
      case 'countdown':
        return action(CANCEL_COUNTDOWN_LABEL, CANCEL_COUNTDOWN_TITLE, (): void => {
          onCancelCountdown(station.id);
        });
      case 'waitsForYou':
        return isDoneByYou(station) ? (
          <>
            <button
              type="button"
              className={`timeline__mini${station.released ? ' timeline__mini--primary' : ''}`}
              title={DONE_BY_USER_TITLE}
              disabled={isLocked}
              aria-expanded={askingDoneId === station.id}
              onClick={(): void => {
                if (asksBeforeDone(station, implementation)) {
                  setAskingDoneId(station.id);
                } else {
                  onCompleteByUser(station.id);
                }
              }}
            >
              {DONE_BY_USER_LABEL}
            </button>
            {action(ROW_OPEN_LABEL, ROW_OPEN_TITLE, (): void => {
              onFocus(station.id);
            })}
          </>
        ) : (
          action(ROW_OPEN_LABEL, ROW_OPEN_TITLE, (): void => {
            onFocus(station.id);
          })
        );
      case 'asking':
        return action(ROW_OPEN_LABEL, ROW_OPEN_CHAT_TITLE, (): void => {
          onOpenChat(station.id);
        });
      default:
        return null;
    }
  }

  /** „ab 17:04“ hinter „setzt automatisch fort“ und „wartet auf Kontingent“, bernsteinfarben „Kontingent bis
   *  14:00“ hinter einer Pause ohne Zeitgeber, auch einer fertigen oder gemeldeten (`waitChip`). */
  function renderWaitChip(station: StationView): ReactElement | null {
    const chip: WaitChip | null = waitChip(station, quotaHeldUntil(waitQueues, station.id));
    return chip === null ? null : (
      <span
        className={`timeline__chip timeline__chip--static timeline__chip--state${chip.isWarn ? ' timeline__chip--warn' : ''}`}
      >
        {chip.text}
      </span>
    );
  }

  /** „zurückgegeben 1/3“ und „✓ freigegeben“ vor dem Zustand (ADR 070). */
  function renderMasterChips(station: StationView): ReactElement | null {
    if (station.returns === 0 && !station.released) {
      return null;
    }
    return (
      <>
        {station.returns > 0 && (
          <span className="timeline__chip timeline__chip--static timeline__chip--state">
            {returnsChip(station.returns)}
          </span>
        )}
        {station.released && (
          <span
            className="timeline__chip timeline__chip--static timeline__chip--state timeline__chip--ok"
            title={RELEASED_TITLE}
          >
            {RELEASED_CHIP}
          </span>
        )}
      </>
    );
  }

  /** ↻ neben der Mini-Aktion, außerhalb des Titel-Knopfs; ein Punkt zeigt die Abweichung von der Umsetzung. */
  function renderResume(station: StationView): ReactElement | null {
    if (station.byUser) {
      return null;
    }
    const differs: boolean =
      station.autoResume !== null && station.autoResume !== implementation.autoResume;
    return (
      <button
        type="button"
        className={`timeline__resume${differs ? ' timeline__resume--differs' : ''}`}
        aria-pressed={station.resumesAutomatically}
        aria-label={AUTO_RESUME_LABEL}
        title={rowResumeTitle(station)}
        disabled={isLocked || isSettled(station.state)}
        onClick={(): void => {
          onSetAutoResume(station.id, !station.resumesAutomatically);
        }}
      >
        {AUTO_RESUME_GLYPH}
      </button>
    );
  }

  function renderRow(ref: StationRef): ReactElement {
    const { station, phase } = ref;
    const isFocused: boolean = station.id === focusedId;
    // Hat die Zeile `live`, steht der Text neutral; die Farbe der Session trägt der Punkt.
    const tone: string = showsFailure(station)
      ? 'failed'
      : station.live === null
        ? station.state
        : 'live';
    return (
      <div
        key={station.id}
        role="listitem"
        className={`timeline__row${isFocused ? ' timeline__row--focused' : ''}${station.state === 'discarded' ? ' timeline__row--discarded' : ''}`}
        data-focus-id={station.id}
      >
        <StationDot station={station} />
        <button
          type="button"
          className="timeline__title"
          aria-current={isFocused ? 'true' : undefined}
          title={ROW_TITLE}
          onClick={(): void => {
            onFocus(station.id);
          }}
          onDoubleClick={(): void => {
            onOpenChat(station.id);
          }}
        >
          <span className="timeline__name">{stationDisplay(station)}</span>
          {phase.mark !== null && (
            <span className="timeline__new" title={PHASE_MARK_TITLE[phase.mark]}>
              {PHASE_MARK_LABEL[phase.mark]}
            </span>
          )}
          {renderMeta(station)}
        </button>
        <TempoStation
          projectId={implementation.projectId}
          sessionId={station.sessionId}
          label={sessionTitle(sessionOf(station), stationDisplay(station))}
        />
        <span className={`timeline__state timeline__state--${tone}`}>
          {rowText(station)}
          {renderMasterChips(station)}
          {renderWaitChip(station)}
          {renderAction(station)}
          {renderResume(station)}
        </span>
        {renderSub(station)}
        {askingDoneId === station.id && isDoneByYou(station) && (
          <span className="timeline__confirm">
            <DoneConfirm
              isLocked={isLocked}
              onConfirm={(): void => {
                setAskingDoneId(null);
                onCompleteByUser(station.id);
              }}
              onBack={(): void => {
                setAskingDoneId(null);
              }}
            />
          </span>
        )}
      </div>
    );
  }

  function renderMarker(change: ChangeView): ReactElement {
    const focusId: string = changeFocusId(change);
    const isFocused: boolean = focusId === focusedId;
    return (
      <div
        key={focusId}
        role="listitem"
        className={`timeline__row timeline__row--marker${isFocused ? ' timeline__row--focused' : ''}`}
        data-focus-id={focusId}
      >
        <span className="timeline__marker-icon" aria-hidden="true">
          ⟳
        </span>
        <button
          type="button"
          className="timeline__title"
          aria-current={isFocused ? 'true' : undefined}
          title={CHANGE_MARKER_TITLE}
          onClick={(): void => {
            onFocus(focusId);
          }}
        >
          <span className="timeline__name">
            {changeMarkerText(change.sessionNumber, change.summary.atOnce)}
          </span>
        </button>
        <span className="timeline__state">{stampText(change.at)}</span>
      </div>
    );
  }

  function markersAfter(stationId: string | null): ReactElement[] {
    return implementation.changes
      .filter((change: ChangeView) => change.afterStationId === stationId)
      .map(renderMarker);
  }

  function renderGroup(group: StageGroup): ReactElement {
    const isParallel: boolean = group.refs.length > 1;
    return (
      <section
        key={`stage-${String(group.level)}`}
        className="timeline__group"
        data-scroll-anchor={group.level}
      >
        <h3 className="timeline__stage">{stageTitle(group.level, group.refs.length)}</h3>
        <div
          role="list"
          className={`timeline__rows${isParallel ? ' timeline__rows--parallel' : ''}`}
        >
          {group.refs.map((ref: StationRef) => (
            <Fragment key={ref.station.id}>
              {renderRow(ref)}
              {markersAfter(ref.station.id)}
            </Fragment>
          ))}
        </div>
      </section>
    );
  }

  if (implementation.phases.length === 0) {
    return <p className="timeline__empty">{NO_PHASES}</p>;
  }
  return (
    <div className="timeline" aria-label={TIMELINE_LABEL}>
      <div role="list">{markersAfter(null)}</div>
      {stageGroups(refs).map(renderGroup)}
    </div>
  );
}
