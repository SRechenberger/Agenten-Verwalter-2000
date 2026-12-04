import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { CSSProperties, ReactElement, ReactNode } from 'react';
import { ResizeHandle } from '@/components/ResizeHandle';
import { useAgentTypes } from '@/features/agenttypes/useAgentTypes';
import { useNow } from '@/features/background/useNow';
import { countChangedFiles } from '@/features/changes/changesScope';
import { useSessionChanges } from '@/features/changes/useSessionChanges';
import { CardStack } from '@/features/implementation/CardStack';
import { ImplementationBar } from '@/features/implementation/ImplementationBar';
import { ImplementationHeader } from '@/features/implementation/ImplementationHeader';
import {
  autoFocus,
  flatStations,
  focusOrder,
  isFocusValid,
  openingLevel,
  type StationRef,
} from '@/features/implementation/implementationOrder';
import {
  APPLY_FAILED,
  CANCELLED_NOT_DELETED,
  DONE_BY_USER_RESULT,
  START_FAILED,
} from '@/features/implementation/implementationTexts';
import {
  answerCancelRequest,
  applyEditedProposal,
  freshStations,
} from '@/features/implementation/implementationActions';
import { MasterWarning } from '@/features/implementation/MasterPicker';
import { NewLaneForm } from '@/features/implementation/NewLaneForm';
import type { ProposalOverride } from '@/features/implementation/PlanChangeCard';
import { QuotaWaitBar } from '@/features/implementation/QuotaWaitBar';
import { NoteView } from '@/features/notes/NoteView';
import { useNotePlacement } from '@/features/notes/useNotePlacement';
import { ReportPanel } from '@/features/implementation/ReportPanel';
import { Timeline } from '@/features/implementation/Timeline';
import { useProjectLocked } from '@/features/remote/useProjectAccess';
import type { ImplementationView as Implementation } from '@/lib/bindings/ImplementationView';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { Sprint } from '@/lib/bindings/Sprint';
import { SprintInfo } from '@/features/sprints/SprintInfo';
import { setSprintPaused } from '@/lib/sprints';
import {
  applyImplementationChange,
  cancelImplementation,
  cancelStationCountdown,
  completeStationByUser,
  deleteImplementation,
  loadImplementationReport,
  setImplementationAutoResume,
  setImplementationAutoStart,
  setImplementationStopAfterCurrent,
  setStationAutoResume,
  startImplementation,
  startStation,
} from '@/lib/implementation';
import { useActionError } from '@/lib/useActionError';
import { usePanelWidth } from '@/lib/usePanelWidth';
import { useImplementationStore } from '@/stores/implementation';
import { useSessionsStore, type ImplementationViewKind } from '@/stores/sessions';
import './ImplementationView.css';

interface ImplementationViewProps {
  implementation: Implementation;
  /** Die Umsetzung ist der Plan dieses Sprints (ADR 084): Kopf mit Ziel und Zeitraum, „▶ Sprint starten“. */
  sprint?: Sprint | undefined;
  projectName: string;
  activeView: ImplementationViewKind;
  hasChanges: boolean;
  changesCount: number | null;
  /** Alle Sessions; die Kachel der Station im Fokus liest daraus die Changes ihrer Session. */
  sessions: readonly SessionSummary[];
  /** Alle Umsetzungen; der Master-Wechsel sperrt Sessions, die schon eine unfertige führen. */
  implementations: readonly Implementation[];
  /** Inhalt des Reiters „Changes“ (Reichweite Vorhaben); gezeigt, wenn er aktiv ist. */
  changes: ReactNode;
  /** Inhalt des Reiters „Dateien“ (Reichweite Umsetzung als Standard); gezeigt, wenn er aktiv ist. */
  files: ReactNode;
  /** Artefakte aus Sessions der Umsetzung (Stationen und Rückfragen). */
  artifactCount: number;
  /** Inhalt des Reiters „Artefakte“; gezeigt, wenn er aktiv ist und es Artefakte gibt. */
  artifacts: ReactNode;
  /** Legt eine Rückfrage zur Umsetzung an und öffnet sie (`useInquiry`). */
  onNewInquiry: (implementationId: string) => Promise<void>;
  onShowView: (view: ImplementationViewKind) => void;
  onOpenProject: () => void;
  /** Laufende Terminals des Vorhabens. */
  terminalCount: number;
  isTerminalOpen: boolean;
  onToggleTerminal: () => void;
}

function isTextTarget(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"])') !==
      null
  );
}

/**
 * Ein Dialog (Einstellungen der Station, Agententyp) steht über der Kartei: Die Pfeiltasten blättern
 * nicht dahinter. Gefragt wird, ob einer offen ist, nicht, wo das Ziel der Taste liegt: Nach einem
 * Klick auf Text im Dialog oder auf einen Knopf, der sich selbst entfernt („Zurücksetzen“), liegt
 * der Fokus auf `body`.
 */
function isDialogOpen(): boolean {
  return document.querySelector('[aria-modal="true"]') !== null;
}

/** Schritt in der Stationsfolge für eine Taste; 0, wenn sie nicht blättert. */
function arrowStep(key: string): number {
  if (key === 'ArrowDown') {
    return 1;
  }
  return key === 'ArrowUp' ? -1 : 0;
}

/** Hauptfläche einer Umsetzung (ADR 048): Kopfzeile, darunter Zeitleiste mit Kartei oder die Changes. */
export function ImplementationView({
  implementation,
  sprint,
  projectName,
  activeView,
  hasChanges,
  changesCount,
  sessions,
  implementations,
  changes,
  files,
  artifactCount,
  artifacts,
  onNewInquiry,
  onShowView,
  onOpenProject,
  terminalCount,
  isTerminalOpen,
  onToggleTerminal,
}: ImplementationViewProps): ReactElement {
  // Text des geöffneten Lageberichts; `null`: das Fenster ist zu.
  const [report, setReport] = useState<string | null>(null);
  const [isReportBusy, setIsReportBusy] = useState<boolean>(false);
  const [isInquiryBusy, setIsInquiryBusy] = useState<boolean>(false);
  const [isNewLaneOpen, setIsNewLaneOpen] = useState<boolean>(false);
  const timelineRef = useRef<HTMLDivElement>(null);
  const timelineWidth = usePanelWidth('implementationTimeline');
  const storedFocus: string | undefined = useImplementationStore(
    (state) => state.focused[implementation.id],
  );
  const setFocused = useImplementationStore((state) => state.setFocused);
  const clearFocused = useImplementationStore((state) => state.clearFocused);
  const selectSession = useSessionsStore((state) => state.selectSession);
  const showSessionView = useSessionsStore((state) => state.showView);
  const { error: actionError, run, report: reportFailure } = useActionError(implementation.id);
  const isLocked: boolean = useProjectLocked(implementation.projectId);
  const { agentTypes } = useAgentTypes();

  const stations: StationRef[] = useMemo(() => flatStations(implementation), [implementation]);
  // Ohne Repository bzw. ohne Artefakt fällt der Reiter auf den Ablauf zurück.
  const isChangesShown: boolean = activeView === 'changes' && hasChanges;
  const isFilesShown: boolean = activeView === 'files' && hasChanges;
  const isArtifactsShown: boolean = activeView === 'artifacts' && artifactCount > 0;
  // „Notiz“ gibt es nur mit „Als Reiter oben“, bei einem eigenen Vorhaben und nicht im Sprint; sonst fällt der Reiter auf den Ablauf zurück.
  const notePlacement = useNotePlacement(sprint === undefined ? implementation.projectId : null);
  const isNoteShown: boolean = activeView === 'note' && notePlacement === 'tab';
  const isFlow: boolean = !isChangesShown && !isFilesShown && !isArtifactsShown && !isNoteShown;
  const isTicking: boolean = stations.some((ref: StationRef) =>
    ['running', 'starting', 'waitsForScript', 'countdown'].includes(ref.station.state),
  );
  const now: number = useNow(isTicking);

  const automaticId: string | null = autoFocus(implementation);
  const order: string[] = useMemo(() => focusOrder(implementation), [implementation]);
  const isStoredValid: boolean =
    storedFocus !== undefined && isFocusValid(implementation, storedFocus);
  const focusedId: string | null =
    isStoredValid && storedFocus !== undefined ? storedFocus : automaticId;
  const isManualFocus: boolean = isStoredValid && storedFocus !== automaticId;
  const implementationId: string = implementation.id;

  // Die Kachel der Station im Fokus zählt nur die Changes ihrer eigenen Session (Reichweite Session).
  const focusedSessionId: string | null =
    stations.find((ref: StationRef) => ref.station.id === focusedId)?.station.sessionId ?? null;
  const focusedSession: SessionSummary | null =
    focusedSessionId === null
      ? null
      : (sessions.find((session: SessionSummary) => session.id === focusedSessionId) ?? null);
  const { changes: stationChanges } = useSessionChanges(focusedSession, 'session', isFlow);
  const stationChangesCount: number | null =
    stationChanges === null ? null : countChangedFiles(stationChanges);

  // Beim Öffnen steht die Stufe der ersten aktiven Station oben in der Zeitleiste (ADR 065). Im schmalen
  // Layout rollt die Zeitleiste nicht selbst, `scrollTop` bleibt dort wirkungslos.
  useLayoutEffect(() => {
    const level: number | null = openingLevel(implementation);
    const container: HTMLDivElement | null = timelineRef.current;
    if (!isFlow || level === null || container === null) {
      return;
    }
    const anchor: HTMLElement | null = container.querySelector<HTMLElement>(
      `[data-scroll-anchor="${String(level)}"]`,
    );
    if (anchor === null) {
      return;
    }
    container.scrollTop +=
      anchor.getBoundingClientRect().top - container.getBoundingClientRect().top;
    // Nur das Öffnen scrollt, nicht jede neue Fassung der Umsetzung.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [implementationId, isFlow]);

  useEffect(() => {
    if (!isFlow || focusedId === null) {
      return undefined;
    }
    const currentFocus: string = focusedId;
    function handleKeyDown(event: KeyboardEvent): void {
      const step: number = arrowStep(event.key);
      if (step === 0 || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) {
        return;
      }
      if (isTextTarget(event.target) || isDialogOpen()) {
        return;
      }
      const position: number = order.indexOf(currentFocus);
      const target: string | undefined = order[position + step];
      if (position < 0 || target === undefined) {
        return;
      }
      event.preventDefault();
      setFocused(implementationId, target);
      // Nur die Pfeiltaste holt die Zeile ins Bild; Klick und automatischer Fokus lassen die Zeitleiste stehen.
      requestAnimationFrame((): void => {
        timelineRef.current
          ?.querySelector<HTMLElement>(`[data-focus-id="${CSS.escape(target)}"]`)
          ?.scrollIntoView({ block: 'nearest' });
      });
    }
    window.addEventListener('keydown', handleKeyDown);
    return (): void => {
      window.removeEventListener('keydown', handleKeyDown);
    };
  }, [isFlow, focusedId, order, implementationId, setFocused]);

  // Der Bericht wird gelesen, bevor das Fenster aufgeht; bis dahin dreht sich der Knopf.
  function openReport(): void {
    setIsReportBusy(true);
    run(
      () =>
        loadImplementationReport(implementationId)
          .then((text: string): void => {
            setReport(text);
          })
          .finally((): void => {
            setIsReportBusy(false);
          }),
      'Lagebericht nicht ladbar',
    );
  }

  function startInquiry(): void {
    setIsInquiryBusy(true);
    run(
      () =>
        onNewInquiry(implementationId).finally((): void => {
          setIsInquiryBusy(false);
        }),
      'Rückfrage nicht angelegt',
    );
  }

  /** Die neue Lane steht an ihrer Stufe; ihre erste Station kommt in den Fokus. */
  function focusCreated(firstPlanId: string): void {
    setIsNewLaneOpen(false);
    run(async (): Promise<void> => {
      const created: StationRef | undefined = (await freshStations(implementationId)).find(
        (ref: StationRef) => ref.station.planId === firstPlanId,
      );
      if (created !== undefined) {
        setFocused(implementationId, created.station.id);
      }
    });
  }

  function openChat(stationId: string): void {
    const sessionId: string | null =
      stations.find((ref: StationRef) => ref.station.id === stationId)?.station.sessionId ?? null;
    if (sessionId !== null) {
      selectSession(sessionId);
    }
  }

  // Die Changes einer Station öffnen sich in ihrer Session, nicht in der Reichweite des Vorhabens.
  function openStationChanges(stationId: string): void {
    const sessionId: string | null =
      stations.find((ref: StationRef) => ref.station.id === stationId)?.station.sessionId ?? null;
    if (sessionId !== null) {
      selectSession(sessionId);
      showSessionView('changes');
    }
  }

  function setAutoResume(enabled: boolean): void {
    run(() => setImplementationAutoResume(implementationId, enabled));
  }

  function renderActionError(): ReactElement | null {
    if (actionError === null) {
      return null;
    }
    return (
      <div className="implementation-view__error" role="alert">
        {actionError}
      </div>
    );
  }

  function renderCards(): ReactElement | null {
    if (focusedId === null) {
      return null;
    }
    return (
      <CardStack
        implementation={implementation}
        focusedId={focusedId}
        isManualFocus={isManualFocus}
        now={now}
        changesCount={hasChanges ? stationChangesCount : null}
        sessions={sessions}
        onFocus={(focusId: string): void => {
          setFocused(implementationId, focusId);
        }}
        onBackToCurrent={(): void => {
          clearFocused(implementationId);
        }}
        onOpenChat={openChat}
        onOpenSession={selectSession}
        onShowChanges={(stationId: string): void => {
          openStationChanges(stationId);
        }}
        onStart={(stationId: string): void => {
          run(() => startStation(implementationId, stationId), START_FAILED);
        }}
        onCancelCountdown={(stationId: string): void => {
          run(() => cancelStationCountdown(implementationId, stationId));
        }}
        onCompleteByUser={(stationId: string, result: string): void => {
          run(() => completeStationByUser(implementationId, stationId, result));
        }}
        onApplyChange={(accept: boolean): void => {
          run(() => applyImplementationChange(implementationId, accept), APPLY_FAILED);
        }}
        onApplyEdited={(overrides: readonly ProposalOverride[]): void => {
          const before = new Set<string>(stations.map((ref: StationRef) => ref.station.planId));
          run(() => applyEditedProposal(implementationId, before, overrides), APPLY_FAILED);
        }}
        onApplyCancel={(accept: boolean): void => {
          run(
            async (): Promise<void> => {
              const notDeleted: string | null = await answerCancelRequest(implementationId, accept);
              if (notDeleted !== null) {
                reportFailure(`${CANCELLED_NOT_DELETED}: ${notDeleted}`);
              }
            },
            accept ? 'Bestätigen fehlgeschlagen' : 'Verwerfen fehlgeschlagen',
          );
        }}
        run={run}
      />
    );
  }

  function activeViewShown(): ImplementationViewKind {
    if (isNoteShown) {
      return 'note';
    }
    if (isChangesShown) {
      return 'changes';
    }
    if (isFilesShown) {
      return 'files';
    }
    return isArtifactsShown ? 'artifacts' : 'flow';
  }

  function renderBody(): ReactNode {
    if (isNoteShown && implementation.projectId !== null) {
      return <NoteView projectId={implementation.projectId} />;
    }
    if (isChangesShown) {
      return changes;
    }
    if (isFilesShown) {
      return files;
    }
    if (isArtifactsShown) {
      return artifacts;
    }
    return (
      <div
        className="implementation-view"
        style={{ '--timeline-width': `${String(timelineWidth.width)}px` } as CSSProperties}
      >
        <div ref={timelineRef} className="implementation-view__timeline">
          <Timeline
            implementation={implementation}
            focusedId={focusedId}
            now={now}
            sessions={sessions}
            isLocked={isLocked}
            onFocus={(focusId: string): void => {
              setFocused(implementationId, focusId);
            }}
            onOpenChat={openChat}
            onStart={(stationId: string): void => {
              run(() => startStation(implementationId, stationId), START_FAILED);
            }}
            onCancelCountdown={(stationId: string): void => {
              run(() => cancelStationCountdown(implementationId, stationId));
            }}
            onSetAutoResume={(stationId: string, enabled: boolean): void => {
              run(() => setStationAutoResume(implementationId, stationId, enabled));
            }}
            onCompleteByUser={(stationId: string): void => {
              run(() => completeStationByUser(implementationId, stationId, DONE_BY_USER_RESULT));
            }}
          />
        </div>
        <ResizeHandle edge="end" label="Breite der Zeitleiste" {...timelineWidth.handleProps} />
        <div className="implementation-view__cards" data-resize-fill>
          {renderCards()}
        </div>
      </div>
    );
  }

  return (
    <>
      <ImplementationHeader
        implementation={implementation}
        sprint={sprint}
        projectName={projectName}
        activeView={activeViewShown()}
        hasChanges={hasChanges}
        changesCount={changesCount}
        artifactCount={artifactCount}
        onShowView={onShowView}
        onOpenProject={onOpenProject}
        terminalCount={terminalCount}
        isTerminalOpen={isTerminalOpen}
        onToggleTerminal={onToggleTerminal}
        sessions={sessions}
        implementations={implementations}
        isLocked={isLocked}
        run={run}
      />
      {sprint !== undefined && <SprintInfo sprint={sprint} implementation={implementation} />}
      {sprint === undefined && (
        <MasterWarning implementation={implementation} sessions={sessions} />
      )}
      <ImplementationBar
        key={implementationId}
        implementation={implementation}
        sprint={sprint}
        onSetPaused={(paused: boolean): void => {
          if (sprint !== undefined) {
            run(async (): Promise<void> => {
              await setSprintPaused(sprint.id, paused);
            }, 'Pausieren fehlgeschlagen');
          }
        }}
        onCancel={(): void => {
          run(() => cancelImplementation(implementationId), 'Abbrechen fehlgeschlagen');
        }}
        onDelete={(): void => {
          run(() => deleteImplementation(implementationId), 'Löschen fehlgeschlagen');
        }}
        isReportShown={report !== null}
        isInquiryBusy={isInquiryBusy}
        isLocked={isLocked}
        isReportBusy={isReportBusy}
        onNewInquiry={startInquiry}
        onOpenReport={openReport}
        onStart={(): void => {
          run(() => startImplementation(implementationId), START_FAILED);
        }}
        onSetAutoStart={(enabled: boolean): void => {
          run(() => setImplementationAutoStart(implementationId, enabled));
        }}
        onSetAutoResume={setAutoResume}
        onSetStopAfterCurrent={(enabled: boolean): void => {
          run(() => setImplementationStopAfterCurrent(implementationId, enabled));
        }}
        isNewLaneOpen={isNewLaneOpen}
        onToggleNewLane={(): void => {
          setIsNewLaneOpen(!isNewLaneOpen);
        }}
      />
      <QuotaWaitBar
        implementation={implementation}
        sessions={sessions}
        isLocked={isLocked}
        onSetAutoResume={setAutoResume}
      />
      {renderActionError()}
      {isNewLaneOpen && isFlow && (
        <NewLaneForm
          implementation={implementation}
          agentTypes={agentTypes ?? []}
          sessions={sessions}
          run={run}
          isLocked={isLocked}
          onClose={(): void => {
            setIsNewLaneOpen(false);
          }}
          onCreated={focusCreated}
        />
      )}
      {renderBody()}
      {report !== null && (
        <ReportPanel
          implementation={implementation}
          initialText={report}
          onClose={(): void => {
            setReport(null);
          }}
        />
      )}
    </>
  );
}
