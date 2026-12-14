import { useMemo, useState } from 'react';
import type { ReactElement, ReactNode } from 'react';
import { Markdown } from '@/components/Markdown';
import { FileLinkSessionContext } from '@/components/FileLinkSessionContext';
import type { LinkSession } from '@/features/files/openFromLink';
import { QuestionBlock } from '@/features/chat/QuestionBlock';
import { SessionToolBlock } from '@/features/chat/SessionToolBlock';
import {
  useQuestionAnswering,
  useQuestionKeys,
  type QuestionAnswering,
} from '@/features/chat/useQuestionAnswering';
import type { QuestionEntry } from '@/features/chat/questionDraft';
import { openUrl } from '@tauri-apps/plugin-opener';
import { RESUME_WAITS_LABEL, RESUME_WAITS_TITLE } from '@/features/queue/queueTexts';
import { useWaitingSessionIds } from '@/stores/agentQueue';
import {
  isMessageEmpty,
  linkLabel,
  linkTarget,
  OFFER_YES_LABEL,
  offerMessage,
  reportedText,
  SENT_TEXT,
  sentOfferText,
  type LinkTarget,
} from '@/features/dashboard/dashboardTexts';
import { useLastExchange } from '@/features/dashboard/useLastExchange';
import { stationsAfterProposal } from '@/features/implementation/CardStack';
import { CancelRequestCard } from '@/features/implementation/CancelRequestCard';
import {
  answerCancelRequest,
  applyEditedProposal,
} from '@/features/implementation/implementationActions';
import { flatStations, type StationRef } from '@/features/implementation/implementationOrder';
import {
  APPLY_FAILED,
  CANCELLED_NOT_DELETED,
  DONE_BY_USER_LABEL,
  DONE_BY_USER_RESULT,
  DONE_BY_USER_TITLE,
  RESULT_LABEL,
  RESULT_PLACEHOLDER,
  START_FAILED,
} from '@/features/implementation/implementationTexts';
import { isCommandStation, stationDisplay } from '@/features/implementation/commandStation';
import { DoneConfirm } from '@/features/implementation/DoneConfirm';
import { canMarkDone } from '@/features/implementation/markDone';
import { MarkDoneButton } from '@/features/implementation/MarkDoneButton';
import { MasterWarning, MasterPicker } from '@/features/implementation/MasterPicker';
import {
  masterOf,
  RELEASED_MARK,
  RELEASED_TITLE,
  releaseRelayLine,
} from '@/features/implementation/masterTexts';
import { PlanChangeCard } from '@/features/implementation/PlanChangeCard';
import { asksBeforeDone } from '@/features/implementation/stationControls';
import { StationReportSection } from '@/features/implementation/StationReportSection';
import { lockNote } from '@/features/remote/projectAccess';
import { useEndpointList, useOperatingMode } from '@/features/remote/useOperatingMode';
import type { DashboardTask } from '@/lib/bindings/DashboardTask';
import type { ImplementationView } from '@/lib/bindings/ImplementationView';
import type { ProjectSummary } from '@/lib/bindings/ProjectSummary';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { useArtifactsStore } from '@/stores/artifacts';
import { useDashboardStore } from '@/stores/dashboard';
import { useSessionsStore } from '@/stores/sessions';
import { sendMessage } from '@/lib/chat';
import { dismissCard } from '@/lib/dashboard';
import {
  applyImplementationChange,
  completeStationByUser,
  startStation,
} from '@/lib/implementation';
import { agentNameOf } from '@/lib/provider';
import { restartSession, resumeSession } from '@/lib/sessions';
import type { ActionError } from '@/lib/useActionError';
import './PopupBodies.css';
import { homeIdOf } from '@/lib/sessionHome';

/** Was jeder Inhalt eines Popups braucht; `open` ist der Knopf „Session öffnen“ bzw. „Umsetzung öffnen“. */
export interface PopupProps {
  task: DashboardTask;
  sessions: readonly SessionSummary[];
  implementations: readonly ImplementationView[];
  projects: readonly ProjectSummary[];
  /** Ein anderes Gerät steuert das Vorhaben, oder der Host fehlt: Die Knöpfe, die schreiben, ruhen. */
  isLocked: boolean;
  run: ActionError['run'];
  report: ActionError['report'];
  open: ReactElement | null;
  /** Nur ein Ort je Karte antwortet auf Ziffern der Rückfrage (`useQuestionKeys`): das Popup und der Lesebereich;
   *  eine aufgeklappte Zeile setzt `false`, sonst sendete die Ziffer doppelt. Ohne Angabe gilt `true`. */
  keys?: boolean | undefined;
  /** Nach „Senden“ und „Ja, mach das“: Das Postfach meldet es in seiner Leiste; im Popup bleibt es leer, und das
   *  Popup bleibt offen. */
  onSent?: ((text: string) => void) | undefined;
}

const NOT_OPEN_ANYMORE = 'Diese Sache ist nicht mehr offen.';

export function Layout({
  open,
  children,
  actions,
}: {
  open: ReactElement | null;
  children?: ReactNode;
  actions?: ReactNode;
}): ReactElement {
  return (
    <>
      <div className="popup-body">{children}</div>
      <div className="popup-foot">
        {open}
        {actions}
      </div>
    </>
  );
}

function implementationOf(props: PopupProps): ImplementationView | undefined {
  return props.implementations.find(
    (candidate: ImplementationView) => candidate.id === props.task.implementationId,
  );
}

function stationOf(props: PopupProps, implementation: ImplementationView): StationRef | undefined {
  return flatStations(implementation).find(
    (ref: StationRef) => ref.station.id === props.task.stationId,
  );
}

/** „Als fertig markieren …“ in den Popups `error` und `paused`, nur für eine Station in einem erlaubten
 *  Zustand (dieselbe Regel wie die Kartei). */
function MarkDoneAction(props: PopupProps): ReactElement | null {
  const implementation = implementationOf(props);
  const ref = implementation === undefined ? undefined : stationOf(props, implementation);
  if (
    implementation === undefined ||
    ref === undefined ||
    !canMarkDone(ref.station, implementation.cancelledAt !== null)
  ) {
    return null;
  }
  return (
    <MarkDoneButton
      implementationId={implementation.id}
      stationId={ref.station.id}
      label={stationDisplay(ref.station)}
      className="popup-button"
      isCommand={isCommandStation(ref.station)}
      isLocked={props.isLocked}
    />
  );
}

/** Rückfrage, Rechte-Abfrage und Kasten: dieselben Bausteine und dieselbe Antwort-Logik wie im Chat. */
export function RequestBody(props: PopupProps): ReactElement {
  const { task, open } = props;
  const entry = task.entry;
  if (task.sessionId === null || entry === null || entry.kind !== 'question') {
    return <Layout open={open}>{NOT_OPEN_ANYMORE}</Layout>;
  }
  return <OpenRequestBody {...props} sessionId={task.sessionId} entry={entry} />;
}

function OpenRequestBody({
  task,
  sessions,
  projects,
  open,
  keys = true,
  sessionId,
  entry,
}: PopupProps & { sessionId: string; entry: QuestionEntry }): ReactElement {
  const answering: QuestionAnswering = useQuestionAnswering(sessionId, task.projectId);
  useQuestionKeys(keys ? entry : null, answering);
  const request = entry.toolRequest;
  const asking: SessionSummary | undefined = sessions.find(
    (session: SessionSummary) => session.id === sessionId,
  );
  const agent: string = agentNameOf(
    useOperatingMode(task.projectId),
    asking?.endpoint ?? null,
    useEndpointList(),
  );
  const sessionNumber: number | null = asking?.number ?? task.sessionNumber;
  if (request !== null && request.kind === 'agentType') {
    return (
      <Layout open={open}>
        <p>Ein Agent schlägt einen Agententyp vor. Beantworte den Vorschlag im Chat der Session.</p>
      </Layout>
    );
  }
  if (request !== null && request.kind === 'promptTemplate') {
    return (
      <Layout open={open}>
        <p>
          Ein Agent schlägt eine Prompt-Vorlage vor. Beantworte den Vorschlag im Chat der Session.
        </p>
      </Layout>
    );
  }
  if (request !== null) {
    return (
      <Layout open={open}>
        <SessionToolBlock
          entry={entry}
          request={request}
          sessionId={sessionId}
          sessionNumber={sessionNumber ?? 0}
          projectId={task.projectId}
          agentName={agent}
          sessions={sessions}
          selfRelease={
            projects.find((project: ProjectSummary) => project.id === task.projectId)
              ?.selfRelease ?? null
          }
          draft={answering.toolDraftFor(entry.requestId)}
          isSending={answering.isSending(entry.requestId)}
          onPick={(optionIndex: number): void => {
            answering.pick(entry, 0, optionIndex);
          }}
          onSubmit={(answer): void => {
            answering.submit(entry, answer);
          }}
          onDraft={(next): void => {
            answering.storeToolDraft(entry.requestId, next);
          }}
        />
      </Layout>
    );
  }
  return (
    <Layout open={open}>
      <QuestionBlock
        entry={entry}
        agentName={agent}
        relay={asking?.questionRelay ?? null}
        draft={answering.draftFor(entry)}
        lockNote={answering.lock === null ? null : lockNote(answering.lock)}
        isSending={answering.isSending(entry.requestId)}
        onPick={(questionIndex: number, optionIndex: number): void => {
          answering.pick(entry, questionIndex, optionIndex);
        }}
        onSubmit={(answer): void => {
          answering.submit(entry, answer);
        }}
        onDraft={(next): void => {
          answering.storeDraft(entry, next);
        }}
      />
    </Layout>
  );
}

export function PlanChangeBody(props: PopupProps): ReactElement {
  const { sessions, isLocked, run, open } = props;
  const implementation: ImplementationView | undefined = implementationOf(props);
  const pending = implementation?.pendingChange ?? null;
  if (implementation === undefined || pending === null) {
    return <Layout open={open}>{NOT_OPEN_ANYMORE}</Layout>;
  }
  const refs: StationRef[] = flatStations(implementation);
  return (
    <Layout open={open}>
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
        onApply={(accept: boolean): void => {
          run(() => applyImplementationChange(implementation.id, accept), APPLY_FAILED);
        }}
        onApplyEdited={(overrides): void => {
          const before = new Set<string>(refs.map((ref: StationRef) => ref.station.planId));
          run(() => applyEditedProposal(implementation.id, before, overrides), APPLY_FAILED);
        }}
        isLocked={isLocked}
      />
    </Layout>
  );
}

export function CancelRequestBody(props: PopupProps): ReactElement {
  const { isLocked, run, report, open } = props;
  const implementation: ImplementationView | undefined = implementationOf(props);
  const request = implementation?.pendingCancel ?? null;
  if (implementation === undefined || request === null) {
    return <Layout open={open}>{NOT_OPEN_ANYMORE}</Layout>;
  }
  return (
    <Layout open={open}>
      <CancelRequestCard
        request={request}
        isLocked={isLocked}
        onApply={(accept: boolean): void => {
          run(
            async (): Promise<void> => {
              const notDeleted: string | null = await answerCancelRequest(
                implementation.id,
                accept,
              );
              if (notDeleted !== null) {
                report(`${CANCELLED_NOT_DELETED}: ${notDeleted}`);
              }
            },
            accept ? 'Bestätigen fehlgeschlagen' : 'Verwerfen fehlgeschlagen',
          );
        }}
      />
    </Layout>
  );
}

/** Die Marke „vom Master freigegeben“ und, im Sprint, die Zeile, wo die Freigabe liegt (Handstationen). */
function ReleasedMarks({ task }: { task: DashboardTask }): ReactElement | null {
  if (!task.released) {
    return null;
  }
  return (
    <>
      <span className="popup-approve" title={RELEASED_TITLE}>
        {RELEASED_MARK}
      </span>
      {task.releaseRelay !== undefined && (
        <span className="popup-approve-line">{releaseRelayLine(task.releaseRelay)}</span>
      )}
    </>
  );
}

/** Station „durch dich“: der Auftrag, ein Ergebnis nach Wahl und „Erledigt“. */
export function ByYouBody(props: PopupProps): ReactElement {
  const { task, isLocked, run, open } = props;
  const result: string = useDashboardStore((state) => state.drafts[task.id] ?? '');
  const setDraft = useDashboardStore((state) => state.setDraft);
  const [isAskingDone, setIsAskingDone] = useState<boolean>(false);
  const implementation: ImplementationView | undefined = implementationOf(props);
  const ref: StationRef | undefined =
    implementation === undefined ? undefined : stationOf(props, implementation);
  if (implementation === undefined || ref === undefined) {
    return <Layout open={open}>{NOT_OPEN_ANYMORE}</Layout>;
  }
  const complete = (): void => {
    run(
      () =>
        completeStationByUser(
          implementation.id,
          ref.station.id,
          result.trim() === '' ? DONE_BY_USER_RESULT : result.trim(),
        ),
      'Erledigen fehlgeschlagen',
    );
  };
  return (
    <Layout
      open={open}
      actions={
        <button
          type="button"
          className="popup-button popup-button--primary"
          title={DONE_BY_USER_TITLE}
          disabled={isLocked}
          aria-expanded={isAskingDone}
          onClick={(): void => {
            if (asksBeforeDone(ref.station, implementation)) {
              setIsAskingDone(true);
            } else {
              complete();
            }
          }}
        >
          {DONE_BY_USER_LABEL}
        </button>
      }
    >
      <ReleasedMarks task={task} />
      <div className="popup-message">{ref.station.brief}</div>
      <input
        type="text"
        className="popup-input"
        maxLength={200}
        placeholder={RESULT_PLACEHOLDER}
        aria-label={RESULT_LABEL}
        value={result}
        onChange={(event): void => {
          setDraft(task.id, event.target.value);
        }}
      />
      {isAskingDone && (
        <DoneConfirm
          isLocked={isLocked}
          onConfirm={(): void => {
            setIsAskingDone(false);
            complete();
          }}
          onBack={(): void => {
            setIsAskingDone(false);
          }}
        />
      )}
    </Layout>
  );
}

export function ReturnsExhaustedBody(props: PopupProps): ReactElement {
  const { sessions, isLocked, run, open } = props;
  const implementation: ImplementationView | undefined = implementationOf(props);
  const ref: StationRef | undefined =
    implementation === undefined ? undefined : stationOf(props, implementation);
  if (implementation === undefined || ref === undefined) {
    return <Layout open={open}>{NOT_OPEN_ANYMORE}</Layout>;
  }
  return (
    <Layout open={open}>
      <StationReportSection
        implementationId={implementation.id}
        station={ref.station}
        master={masterOf(implementation, sessions)}
        isLocked={isLocked}
        run={run}
      />
    </Layout>
  );
}

export function MasterMissingBody(props: PopupProps): ReactElement {
  const { sessions, isLocked, run, open } = props;
  const implementation: ImplementationView | undefined = implementationOf(props);
  if (implementation === undefined) {
    return <Layout open={open}>{NOT_OPEN_ANYMORE}</Layout>;
  }
  return (
    <Layout open={open}>
      <MasterWarning implementation={implementation} sessions={sessions} />
      <MasterPicker
        implementation={implementation}
        implementations={props.implementations}
        sessions={sessions}
        isLocked={isLocked}
        run={run}
      />
    </Layout>
  );
}

/** „Gelesen“ gibt es, wo die Karte eine Session hat; ein Startfehler einer Station ohne Session bleibt ohne. */
function ReadButton({
  task,
  run,
  isLocked,
}: Pick<PopupProps, 'task' | 'run' | 'isLocked'>): ReactElement | null {
  const { sessionId } = task;
  if (sessionId === null) {
    return null;
  }
  return (
    <button
      type="button"
      className="popup-button"
      disabled={isLocked}
      onClick={(): void => {
        run(() => dismissCard(sessionId), 'Gelesen fehlgeschlagen');
      }}
    >
      Gelesen
    </button>
  );
}

/** Unter „Gelesen“ bei einer Station: Die Karte verschwindet nur aus der Liste, der Ablauf bleibt, wie er ist. */
function StationReadNote({ task }: Pick<PopupProps, 'task'>): ReactElement | null {
  if (task.sessionId === null || task.stationId === null) {
    return null;
  }
  return (
    <p className="popup-note">
      Mit „Gelesen“ verschwindet die Karte aus der Liste. Sie kommt zurück, wenn die Station danach
      erneut pausiert, einen Fehler meldet oder neu aktiv wird. Zustand und Zahl des Ablaufs ändern
      sich nicht.
    </p>
  );
}

export function ErrorBody(props: PopupProps): ReactElement {
  const { task, isLocked, run, open } = props;
  const { sessionId } = task;
  return (
    <Layout
      open={open}
      actions={
        <>
          <ReadButton task={task} run={run} isLocked={isLocked} />
          {sessionId !== null && (
            <button
              type="button"
              className="popup-button popup-button--primary"
              disabled={isLocked}
              onClick={(): void => {
                run(() => restartSession(sessionId), 'Neustart fehlgeschlagen');
              }}
            >
              Agent neu starten
            </button>
          )}
          <MarkDoneAction {...props} />
        </>
      }
    >
      <div className="popup-code">{task.title}</div>
      {task.detail != null && <p className="popup-note">{task.detail}</p>}
      <StationReadNote task={task} />
    </Layout>
  );
}

export function PausedBody(props: PopupProps): ReactElement {
  const { task, isLocked, run, open } = props;
  const { sessionId } = task;
  // Wartet die Nachricht der Session auf einen Platz, startet sie über die Warteschlange: „Fortsetzen“ tut nichts.
  const waiting: ReadonlySet<string> = useWaitingSessionIds();
  const isWaiting: boolean = sessionId !== null && waiting.has(sessionId);
  return (
    <Layout
      open={open}
      actions={
        <>
          <ReadButton task={task} run={run} isLocked={isLocked} />
          {sessionId !== null && isWaiting && (
            <span
              className="popup-button popup-button--static"
              role="status"
              title={RESUME_WAITS_TITLE}
            >
              {RESUME_WAITS_LABEL}
            </span>
          )}
          {sessionId !== null && !isWaiting && (
            <button
              type="button"
              className="popup-button popup-button--primary"
              disabled={isLocked}
              onClick={(): void => {
                run(() => resumeSession(sessionId), 'Fortsetzen fehlgeschlagen');
              }}
            >
              Fortsetzen
            </button>
          )}
          <MarkDoneAction {...props} />
        </>
      }
    >
      <p>{task.title}</p>
      <StationReadNote task={task} />
    </Layout>
  );
}

export function ReadyBody(props: PopupProps): ReactElement {
  const { task, isLocked, run, open } = props;
  const { implementationId, stationId } = task;
  return (
    <Layout
      open={open}
      actions={
        implementationId !== null &&
        stationId !== null && (
          <button
            type="button"
            className="popup-button popup-button--primary"
            disabled={isLocked}
            onClick={(): void => {
              run(() => startStation(implementationId, stationId), START_FAILED);
            }}
          >
            ▶ Jetzt starten
          </button>
        )
      }
    >
      <ReleasedMarks task={task} />
      <p>
        {task.stationLabel ?? task.title} hat keine offenen Vorgänger und startet nicht von selbst.
      </p>
    </Layout>
  );
}

/** „Zum Ansehen“: ein Artefakt wählt der Reiter „Artefakte“ der Session aus, eine Adresse geht in den Browser. */
function openLink(task: DashboardTask, sessionId: string, target: LinkTarget): Promise<void> {
  if (target.kind === 'url') {
    return openUrl(target.url);
  }
  useArtifactsStore.getState().select(task.projectId, target.file);
  const sessions = useSessionsStore.getState();
  sessions.selectSession(sessionId);
  sessions.showView('artifacts');
  return Promise.resolve();
}

/** `asks`, `requests`, `done`, `review`, `blocked`, `answer`: die letzte Antwort, die Nachricht davor und ein
 *  Antwortfeld; „Ja, mach das“ bei einem Angebot, „Artefakt öffnen“ bei „Zum Ansehen“ (ADR 077). */
export function AnswerBody(props: PopupProps): ReactElement {
  const { task, open } = props;
  if (task.sessionId === null) {
    return <Layout open={open}>{NOT_OPEN_ANYMORE}</Layout>;
  }
  return <OpenAnswerBody {...props} sessionId={task.sessionId} />;
}

function OpenAnswerBody({
  task,
  isLocked,
  run,
  open,
  onSent,
  sessionId,
}: PopupProps & { sessionId: string }): ReactElement {
  // Der Entwurf gehört der Karte: Lesebereich, aufgeklappte Zeile und Popup im Chat zeigen denselben.
  const text: string = useDashboardStore((state) => state.drafts[task.id] ?? '');
  const setDraft = useDashboardStore((state) => state.setDraft);
  const { exchange, error } = useLastExchange(sessionId);
  // Ein Dateilink im Popup führt zur Session des Popups; ihr Vorhaben trägt die Karte.
  const linkSession: LinkSession = useMemo(
    () => ({ sessionId, projectId: task.projectId }),
    [sessionId, task.projectId],
  );
  const isEmpty: boolean = isMessageEmpty(text);
  const send = (): void => {
    run(async () => {
      await sendMessage(sessionId, text.trim(), [], []);
      setDraft(task.id, '');
      onSent?.(SENT_TEXT);
    }, 'Senden fehlgeschlagen');
  };
  return (
    <Layout
      open={open}
      actions={
        <>
          <ReadButton task={task} run={run} isLocked={isLocked} />
          <button
            type="button"
            className="popup-button popup-button--primary"
            disabled={isLocked || isEmpty}
            title={isEmpty ? 'Leere Nachricht: erst Text eingeben' : undefined}
            onClick={send}
          >
            Senden
          </button>
        </>
      }
    >
      {/* Gemeldet steht schon im Kopf; hier nur der Hinweis, dass der Agent das Werkzeug nicht gerufen hat. */}
      {!task.reported && <p className="popup-note">{reportedText(task)}</p>}
      {task.offer !== null && (
        <div className="popup-offer">
          <span>Angebot: {task.offer}</span>
          <button
            type="button"
            className="popup-button popup-button--primary"
            disabled={isLocked}
            onClick={(): void => {
              const offer: string = task.offer ?? '';
              run(async () => {
                await sendMessage(sessionId, offerMessage(offer), [], []);
                onSent?.(sentOfferText(offer));
              }, 'Senden fehlgeschlagen');
            }}
          >
            {OFFER_YES_LABEL}
          </button>
        </div>
      )}
      {task.link !== null && (
        <div className="popup-offer">
          <span className="popup-offer__link">{task.link}</span>
          <button
            type="button"
            className="popup-button popup-button--primary"
            onClick={(): void => {
              const target: LinkTarget = linkTarget(task.link ?? '');
              run(() => openLink(task, sessionId, target), 'Öffnen fehlgeschlagen');
            }}
          >
            {linkLabel(linkTarget(task.link))}
          </button>
        </div>
      )}
      {error !== null && <p role="alert">{error}</p>}
      <FileLinkSessionContext.Provider value={linkSession}>
        {exchange !== null && exchange.before !== null && (
          <div className="popup-message popup-message--markdown popup-message--before">
            <Markdown text={exchange.before} />
          </div>
        )}
        <div className="popup-message popup-message--markdown">
          <Markdown text={exchange?.answer ?? task.title} />
        </div>
      </FileLinkSessionContext.Provider>
      <textarea
        className="popup-input"
        rows={3}
        placeholder="Antwort …"
        aria-label="Antwort"
        value={text}
        onChange={(event): void => {
          setDraft(task.id, event.target.value);
        }}
        onKeyDown={(event): void => {
          // Strg+Enter sendet, wie im Chat.
          if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && !isLocked && !isEmpty) {
            event.preventDefault();
            send();
          }
        }}
      />
    </Layout>
  );
}
