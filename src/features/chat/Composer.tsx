import { useRef, useState } from 'react';
import type { ChangeEvent, KeyboardEvent, ReactElement } from 'react';
import { ModeMenu } from '@/components/ModeMenu';
import { ModelMenu } from '@/components/ModelMenu';
import type { ModelMenuEndpoints } from '@/components/ModelMenu';
import { ProviderMark } from '@/components/ProviderMark';
import { AttachMenu } from '@/features/attachments/AttachMenu';
import { AttachmentRow } from '@/features/attachments/AttachmentRow';
import { useAttachmentInput } from '@/features/attachments/useAttachmentInput';
import { CommandMenu } from '@/features/chat/CommandMenu';
import { CompactHint } from '@/features/chat/CompactHint';
import { compactPhaseOf } from '@/features/chat/compactTexts';
import { QueuedHint } from '@/features/chat/QueuedHint';
import { applySkillToDraft } from '@/features/chat/commandMenuRows';
import type { CommandRow, SessionCommand } from '@/features/chat/commandMenuRows';
import { useCommandMenu } from '@/features/chat/useCommandMenu';
import {
  codexEffort,
  codexEfforts,
  codexModelLabel,
  codexModelOptions,
  selectedCodexModel,
} from '@/features/codex/codexModels';
import { useCodexModels } from '@/features/codex/useCodexModels';
import { McpDialog } from '@/features/mcp/McpDialog';
import { McpProblemChip } from '@/features/mcp/McpProblemChip';
import { CacheAwareModelMenu } from '@/features/promptcache/CacheAwareModelMenu';
import { CacheColdHint } from '@/features/promptcache/CacheColdHint';
import {
  COMMAND_TITLE_DICTATING,
  DICTATION_HINT,
} from '@/features/prompttemplates/promptTemplateTexts';
import { LockedComposer } from '@/features/remote/LockedComposer';
import {
  useEndpointList,
  useHostProfile,
  useOperatingMode,
  useShowsProviderMark,
} from '@/features/remote/useOperatingMode';
import { useProjectIsRemote, useProjectLock } from '@/features/remote/useProjectAccess';
import { ReviewCommentList } from '@/features/review/ReviewCommentList';
import { isQuotaPause } from '@/features/sessions/sessionStatus';
import { openSide } from '@/features/side/openSide';
import { SideWindow } from '@/features/side/SideWindow';
import { VoiceButton } from '@/features/voice/VoiceButton';
import type { Attachment } from '@/lib/bindings/Attachment';
import type { CommandError } from '@/lib/bindings/CommandError';
import type { CodexModel } from '@/lib/bindings/CodexModel';
import type { Effort } from '@/lib/bindings/Effort';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointChoice } from '@/lib/bindings/EndpointChoice';
import type { Mode } from '@/lib/bindings/Mode';
import type { ModelId } from '@/lib/bindings/ModelId';
import type { SessionStatus } from '@/lib/bindings/SessionStatus';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { sendMessage } from '@/lib/chat';
import {
  CODEX_NOT_FOUND_MESSAGE,
  MODE_OPTIONS,
  effortLabel,
  modeOption,
  modelName,
  operatingModeLabel,
  reportedModelName,
} from '@/lib/labels';
import type { ModeOption } from '@/lib/labels';
import {
  pauseSession,
  setSessionChrome,
  setSessionCodexModel,
  setSessionEffort,
  setSessionEndpoint,
  setSessionMode,
  setSessionModel,
  startPlanning,
} from '@/lib/sessions';
import { useAttachmentsStore } from '@/stores/attachments';
import { useChatStore } from '@/stores/chat';
import { NO_COMMENTS, useReviewStore } from '@/stores/review';
import type { CollectedComment } from '@/stores/review';
import { endpointDetail } from '@/features/endpoints/endpointTexts';
import { agentNameOf, endpointOf, providerOf, switchableEndpoints } from '@/lib/provider';
import type { Provider } from '@/lib/provider';
import { useSessionsStore } from '@/stores/sessions';
import { useSideStore } from '@/stores/side';
import { useVoiceStore } from '@/stores/voice';
import './Composer.css';

const NO_CODEX_MODELS: readonly CodexModel[] = [];

const ENDPOINT_MODEL_TITLE =
  'Modell des Endpunkts — hier gibt es kein anderes Modell dieses Endpunkts zur Wahl. Claude, Codex oder ein anderer Endpunkt nur in einer neuen Session.';
const FALLBACK_MODEL_TITLE =
  'Claude ist nach einer Markierung durch den Sicherheitsfilter auf dieses Modell ausgewichen. Wähle ein Modell, um zurückzuwechseln.';
const NOTE_ENDPOINT_SWITCH =
  'Gilt ab der nächsten Nachricht. Claude, Codex oder ein anderer Endpunkt nur in einer neuen Session.';
const NOTE_WHILE_ACTIVE =
  'Gilt ab der nächsten Nachricht an den Agenten. Der bisherige Verlauf bleibt erhalten.';
const NOTE_WHILE_IDLE = 'Gilt ab der nächsten Nachricht in dieser Session.';
const BROWSER_TITLE_ON =
  'Browser-Zugriff an — der Agent darf deinen Chrome bedienen (Erweiterung „Claude in Chrome“ nötig). Klicken schaltet ab.';
const BROWSER_TITLE_OFF =
  'Browser-Zugriff aus — klicken erlaubt dem Agenten, deinen Chrome zu bedienen (Erweiterung „Claude in Chrome“ nötig).';
const PLAN_LABEL = 'Plane Vorhaben';
const PLAN_TITLE =
  'Plane Vorhaben — der Verwalter setzt die erste Nachricht: dein Text wird der Auftrag, der Plan kommt als Umsetzung. Anhänge und Kommentare gehen nicht mit.';
const PLAN_TITLE_EMPTY = 'Schreib zuerst den Auftrag ins Feld.';
const PLAN_TITLE_WAITING = 'Beantworte zuerst die Rückfrage des Agenten.';
const PLAN_TITLE_NO_TOOLS =
  'Plane Vorhaben gibt es nur in Claude- und Endpunkt-Sessions, nicht in Codex: Nur dort hat die Session die Werkzeuge des Verwalters.';
const ATTACH_TITLE = 'Bilder und Dateien hinzufügen';
const ATTACH_TITLE_WHILE_WAITING = 'Anhänge gehen erst, wenn die Rückfrage beantwortet ist';

const ACTIVE_STATUSES: readonly SessionStatus[] = ['starting', 'running', 'waiting'];
const NO_ATTACHMENTS: Attachment[] = [];

type OpenMenu = 'model' | 'mode' | 'plus' | 'command' | 'mcp' | null;

interface ComposerProps {
  session: SessionSummary;
  /** Nimmt eine aus der Eingabeleiste angelegte Session in die Liste und wählt sie aus. */
  onSessionCreated: (created: SessionSummary) => void;
  /** Hinweis auf die erste Aufforderung der Session (#128), über den Hinweisen des Feldes; `null` ohne. */
  taskHint?: ReactElement | null;
  /** Eigene Nachrichten, die auf einen freien Platz warten (Taiga-Story 190): Hinweis mit „Jetzt senden“. */
  queuedCount?: number;
}

/** Die Eingabeleiste; solange das Vorhaben gesperrt ist (ein Gast steuert, der Host fehlt), steht an ihrer
 *  Stelle die Sperrzeile. Der Entwurf liegt im Store und überlebt den Wechsel. */
export function Composer({
  session,
  onSessionCreated,
  taskHint = null,
  queuedCount = 0,
}: ComposerProps): ReactElement {
  const lock = useProjectLock(session.projectId);
  if (lock !== null) {
    return <LockedComposer session={session} lock={lock} />;
  }
  return (
    <ComposerForm
      session={session}
      onSessionCreated={onSessionCreated}
      taskHint={taskHint}
      queuedCount={queuedCount}
    />
  );
}

function ComposerForm({
  session,
  onSessionCreated,
  taskHint = null,
  queuedCount = 0,
}: ComposerProps): ReactElement {
  const [openMenu, setOpenMenu] = useState<OpenMenu>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [isSending, setIsSending] = useState<boolean>(false);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const draft: string = useChatStore((state) => state.drafts[session.id] ?? '');
  const setDraft = useChatStore((state) => state.setDraft);
  const clearDraft = useChatStore((state) => state.clearDraft);
  const pending: Attachment[] = useAttachmentsStore(
    (state) => state.pending[session.id] ?? NO_ATTACHMENTS,
  );
  const removeAttachment = useAttachmentsStore((state) => state.remove);
  const openViewer = useAttachmentsStore((state) => state.openViewer);
  const collected: readonly CollectedComment[] = useReviewStore(
    (state) => state.collected[session.id] ?? NO_COMMENTS,
  );
  const sideNotice: string | null = useSideStore((state) => state.notices[session.id] ?? null);
  const showView = useSessionsStore((state) => state.showView);
  const startRename = useSessionsStore((state) => state.startRename);
  const operatingMode = useOperatingMode(session.projectId);
  // Mit Endpunkt läuft die Session in jeder Betriebsart auf dem eigenen Agenten (ADR 083).
  const provider: Provider = providerOf(operatingMode, session.endpoint);
  const isEndpoint: boolean = provider === 'endpoint';
  const endpointList: Endpoint[] = useEndpointList();
  const showsMark: boolean = useShowsProviderMark();
  // Claude in Chrome gibt es nur mit der Claude-Kommandozeile und dem Claude-Abo, und nicht an einem
  // entfernten Vorhaben: Dort ginge der Browser am Bildschirm des Hosts auf.
  const isRemote: boolean = useProjectIsRemote(session.projectId);
  const hasBrowser: boolean = provider === 'claude' && !isRemote;
  // Codex nutzt seine eigenen MCP-Server aus `~/.codex/config.toml`; die Hinweise gelten nur für die der Claude-Kommandozeile.
  const hasMcp: boolean = provider !== 'codex';
  const isCodex: boolean = provider === 'codex';
  // Das Menü einer neuen Endpunkt-Session bietet auch die Modelle der Betriebsart an (V4).
  const isCodexMenu: boolean = operatingMode === 'codex';
  // Ein Gast kennt die Kennungen der Endpunkte seines Hosts nicht: Dort bleibt es bei den Modellen des Hosts.
  const menuEndpoints: Endpoint[] = isRemote
    ? []
    : switchableEndpoints(endpointList, session.endpoint, session.status === 'new');
  const endpointMenu: ModelMenuEndpoints | undefined =
    menuEndpoints.length === 0
      ? undefined
      : {
          endpoints: menuEndpoints,
          value: session.endpoint,
          onChange: changeEndpoint,
          mainProvider: operatingMode,
        };
  // Eine gestartete Endpunkt-Session wechselt nur innerhalb ihres Endpunkts; ohne Auswahl ist das Modell fest.
  const isModelStatic: boolean = isEndpoint && endpointMenu === undefined;
  const isEndpointOnlyMenu: boolean = isEndpoint && session.status !== 'new';
  // Die Modelle von Codex stehen auf dem Host: Bei seinem Vorhaben gilt sein Profil, nicht die Kommandozeile hier.
  const hostProfile = useHostProfile(session.projectId);
  const ownCodexModels = useCodexModels(isCodexMenu && !isEndpointOnlyMenu && !isRemote);
  const codexModels = {
    models: isRemote ? (hostProfile?.codexModels ?? null) : ownCodexModels.models,
  };
  const codexList: readonly CodexModel[] = codexModels.models?.models ?? NO_CODEX_MODELS;
  const sessionCodexModel: CodexModel | null = selectedCodexModel(codexList, session.codexModel);

  // Während des Diktats wächst der Text an der Stelle des Cursors: Tippen und Senden würden sie verschieben.
  const isDictating: boolean = useVoiceStore(
    (state) => state.owner === session.id && state.phase !== 'idle',
  );

  const isLocked: boolean = session.status === 'cancelled' || session.status === 'error';
  const isWaiting: boolean = session.status === 'waiting';
  const hasContent: boolean = draft.trim() !== '' || pending.length > 0 || collected.length > 0;
  const canSend: boolean = hasContent && !isSending && !isLocked && !isDictating;
  // Der Planungs-Prompt verweist auf die Werkzeuge des Verwalters; die haben Claude- und Endpunkt-Sessions, nicht Codex.
  const canPlan: boolean =
    draft.trim() !== '' && !isSending && !isLocked && !isWaiting && !isDictating && hasMcp;
  let planTitle: string = PLAN_TITLE;
  if (!hasMcp) {
    planTitle = PLAN_TITLE_NO_TOOLS;
  } else if (isWaiting) {
    planTitle = PLAN_TITLE_WAITING;
  } else if (draft.trim() === '') {
    planTitle = PLAN_TITLE_EMPTY;
  }
  const currentMode = modeOption(session.mode);
  // Nach einer Markierung durch den Sicherheitsfilter antwortet nur die Claude-Kommandozeile mit einem Ersatzmodell.
  const fallbackModel: string | null = provider === 'claude' ? session.fallbackModel : null;
  let modelLabel: string = modelName(session.model);
  if (session.endpoint !== null) {
    modelLabel = session.endpoint.model;
  } else if (isCodex) {
    modelLabel = codexModelLabel(codexList, session.codexModel);
  } else if (fallbackModel !== null) {
    modelLabel = `${reportedModelName(session.fallbackModelId, fallbackModel)} · Ersatz`;
  }
  const effortText: string = effortLabel(
    isCodex ? codexEffort(sessionCodexModel, session.effort) : session.effort,
  );
  const codexEmptyText: string =
    codexModels.models === null
      ? 'Modelle werden geladen …'
      : (codexModels.models.error ?? 'Keine Modelle verfügbar.');
  const modelNote: string = ACTIVE_STATUSES.includes(session.status)
    ? NOTE_WHILE_ACTIVE
    : NOTE_WHILE_IDLE;

  const { openPicker, handlePaste, isDragging } = useAttachmentInput({
    key: session.id,
    enabled: !isLocked && !isWaiting,
    onError: setErrorMessage,
  });
  const commandMenu = useCommandMenu({
    draft,
    isButtonOpen: openMenu === 'command',
    isSuppressed: isLocked || openMenu !== null,
    buttonScope: 'full',
    slashScope: 'slash',
    skillSource: { sessionId: session.id },
    session,
  });

  function closeMenu(): void {
    setOpenMenu(null);
  }

  function toggleMenu(menu: 'model' | 'mode' | 'plus' | 'command'): void {
    if (menu === 'command' && openMenu !== 'command') {
      commandMenu.resetFilter();
    }
    setOpenMenu(openMenu === menu ? null : menu);
  }

  function closeCommandMenu(): void {
    if (openMenu === 'command') {
      setOpenMenu(null);
    }
    commandMenu.dismissSlash();
  }

  function report(reason: unknown): void {
    setErrorMessage(describeError(reason));
  }

  function send(): void {
    if (!canSend) {
      return;
    }
    const text: string = draft.trim();
    const attachmentIds: string[] = pending.map((attachment: Attachment) => attachment.id);
    const sentComments: readonly CollectedComment[] = collected;
    const commentIds: string[] = sentComments.map((entry: CollectedComment) => entry.id);
    setIsSending(true);
    setErrorMessage(null);
    useSideStore.getState().clearNotice(session.id);
    sendMessage(
      session.id,
      text,
      attachmentIds,
      sentComments.map((entry: CollectedComment) => entry.comment),
    )
      .then(() => {
        useAttachmentsStore.getState().clearIds(session.id, attachmentIds);
        useReviewStore.getState().clearIds(session.id, commentIds);
        // Wurde während des Sendens weitergetippt, bleibt der neuere Text erhalten.
        if ((useChatStore.getState().drafts[session.id] ?? '') === draft) {
          clearDraft(session.id);
        }
      })
      .catch(report)
      .finally(() => {
        setIsSending(false);
      });
  }

  function plan(): void {
    if (!canPlan) {
      return;
    }
    const task: string = draft.trim();
    setIsSending(true);
    setErrorMessage(null);
    startPlanning(session.id, task)
      .then(() => {
        // Wurde während des Sendens weitergetippt, bleibt der neuere Text erhalten.
        if ((useChatStore.getState().drafts[session.id] ?? '') === draft) {
          clearDraft(session.id);
        }
      })
      .catch(report)
      .finally(() => {
        setIsSending(false);
      });
  }

  // Ein Modell der Betriebsart hebt vorher den Endpunkt auf; das geht nur vor dem ersten Start (V4).
  async function leaveEndpoint(): Promise<void> {
    if (session.endpoint !== null) {
      await setSessionEndpoint(session.id, null);
    }
  }

  function changeModel(model: ModelId): void {
    closeMenu();
    setErrorMessage(null);
    leaveEndpoint()
      .then(() => setSessionModel(session.id, model))
      .catch(report);
  }

  function changeCodexModel(model: string): void {
    closeMenu();
    setErrorMessage(null);
    leaveEndpoint()
      .then(() => setSessionCodexModel(session.id, model))
      .catch(report);
  }

  function changeEndpoint(choice: EndpointChoice): void {
    closeMenu();
    setErrorMessage(null);
    setSessionEndpoint(session.id, choice).catch(report);
  }

  function changeMode(mode: Mode): void {
    closeMenu();
    setErrorMessage(null);
    setSessionMode(session.id, mode).catch(report);
  }

  function changeEffort(effort: Effort): void {
    setErrorMessage(null);
    setSessionEffort(session.id, effort).catch(report);
  }

  function cycleMode(): void {
    const currentIndex: number = MODE_OPTIONS.findIndex(
      (option: ModeOption) => option.id === session.mode,
    );
    const next: ModeOption | undefined = MODE_OPTIONS[(currentIndex + 1) % MODE_OPTIONS.length];
    if (next !== undefined) {
      changeMode(next.id);
    }
  }

  function runSessionCommand(command: SessionCommand): void {
    if (command === 'rename') {
      startRename('session', session.id);
    } else if (command === 'changes') {
      showView('changes');
    } else if (command === 'mcp') {
      setOpenMenu('mcp');
    } else if (command === 'chrome') {
      setErrorMessage(null);
      setSessionChrome(session.id, !session.chrome).catch(report);
    } else if (command === 'btw') {
      setErrorMessage(null);
      openSide(session.id, provider);
    } else {
      setErrorMessage(null);
      pauseSession(session.id).catch(report);
    }
  }

  function pickRow(row: CommandRow): void {
    const wasSlashMenu: boolean = commandMenu.isSlashOpen;
    closeCommandMenu();
    if (row.kind === 'attach') {
      openPicker();
    } else if (row.kind === 'model') {
      if (isModelStatic) {
        setErrorMessage(ENDPOINT_MODEL_TITLE);
      } else {
        setOpenMenu('model');
      }
    } else if (row.kind === 'skill') {
      setDraft(session.id, applySkillToDraft(draft, row.skill.name));
      inputRef.current?.focus();
    } else if (row.kind === 'session') {
      if (wasSlashMenu) {
        clearDraft(session.id);
      }
      runSessionCommand(row.command);
    }
  }

  function pickFromPlusMenu(): void {
    closeMenu();
    openPicker();
  }

  function pickSideFromPlusMenu(): void {
    closeMenu();
    runSessionCommand('btw');
  }

  function handleKeyDown(event: KeyboardEvent<HTMLTextAreaElement>): void {
    if (commandMenu.handleSlashKeyDown(event, pickRow)) {
      return;
    }
    // Enter sendet, Umschalt+Enter bleibt der Zeilenumbruch des Textfelds; Enter während einer IME-Eingabe gehört der IME.
    if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      send();
      return;
    }
    if (event.key.toLowerCase() === 'u' && event.ctrlKey) {
      event.preventDefault();
      openPicker();
      return;
    }
    if (event.key === 'Tab' && event.shiftKey) {
      event.preventDefault();
      cycleMode();
    }
  }

  function renderModelName(): ReactElement {
    if (!showsMark) {
      return <span>{modelLabel}</span>;
    }
    const endpoint: Endpoint | null = endpointOf(endpointList, session.endpoint);
    return (
      <ProviderMark
        provider={provider}
        name={agentNameOf(operatingMode, session.endpoint, endpointList)}
        model={modelLabel}
        detail={endpoint === null ? undefined : endpointDetail(endpoint)}
      />
    );
  }

  function renderModelMenu(): ReactElement {
    if (isEndpointOnlyMenu) {
      return (
        <ModelMenu
          options={[]}
          value=""
          onChange={(): void => undefined}
          onClose={closeMenu}
          placement="above"
          note={NOTE_ENDPOINT_SWITCH}
          endpoints={endpointMenu}
        />
      );
    }
    if (isCodexMenu) {
      return (
        <ModelMenu
          options={codexModelOptions(codexList)}
          value={session.endpoint === null ? (sessionCodexModel?.id ?? '') : ''}
          onChange={changeCodexModel}
          onClose={closeMenu}
          placement="above"
          note={modelNote}
          emptyText={codexEmptyText}
          endpoints={endpointMenu}
          effort={
            isEndpoint
              ? undefined
              : {
                  value: codexEffort(sessionCodexModel, session.effort),
                  onChange: changeEffort,
                  efforts: codexEfforts(sessionCodexModel),
                }
          }
        />
      );
    }
    return (
      <CacheAwareModelMenu
        session={session}
        onChange={changeModel}
        onClose={closeMenu}
        note={modelNote}
        endpoints={endpointMenu}
        effort={isEndpoint ? undefined : { value: session.effort, onChange: changeEffort }}
      />
    );
  }

  const shownError: string | null = errorMessage ?? sideNotice;
  const boxClass = `composer__box${isDragging ? ' composer__box--dragging' : ''}`;

  return (
    <div className="composer">
      <SideWindow session={session} />
      <div className={boxClass}>
        {taskHint}
        {compactPhaseOf(session) === null ? (
          <QueuedHint sessionId={session.id} count={queuedCount} />
        ) : (
          <CompactHint session={session} />
        )}
        <CacheColdHint session={session} onSessionCreated={onSessionCreated} />
        <ReviewCommentList sessionId={session.id} />
        {pending.length > 0 && (
          <AttachmentRow
            attachments={pending}
            size="input"
            onRemove={(attachmentId: string): void => {
              removeAttachment(session.id, attachmentId);
            }}
            onOpen={(attachment: Attachment): void => {
              openViewer(session.id, attachment);
            }}
          />
        )}
        <label className="composer__label" htmlFor="composer-input">
          Nachricht an den Agenten
        </label>
        <div className="composer__input-row">
          <textarea
            id="composer-input"
            ref={inputRef}
            className="composer__input"
            rows={2}
            disabled={isLocked}
            readOnly={isDictating}
            placeholder={placeholderFor(
              session,
              collected.length > 0,
              isEndpoint ? agentNameOf(operatingMode, session.endpoint, endpointList) : 'Claude',
            )}
            value={draft}
            onChange={(event: ChangeEvent<HTMLTextAreaElement>): void => {
              setDraft(session.id, event.target.value);
            }}
            onKeyDown={handleKeyDown}
            onPaste={handlePaste}
          />
          <VoiceButton
            owner={session.id}
            inputRef={inputRef}
            getValue={(): string => useChatStore.getState().drafts[session.id] ?? ''}
            setValue={(next: string): void => {
              setDraft(session.id, next);
            }}
            onError={setErrorMessage}
            setupPlacement="above"
            disabled={isLocked}
          />
        </div>
        <div className="composer__bar">
          <div className="composer__anchor">
            <button
              type="button"
              className="composer__icon-button"
              aria-haspopup="dialog"
              aria-expanded={openMenu === 'plus'}
              aria-label={ATTACH_TITLE}
              title={isWaiting ? ATTACH_TITLE_WHILE_WAITING : ATTACH_TITLE}
              disabled={isLocked || isWaiting}
              onClick={(): void => {
                toggleMenu('plus');
              }}
            >
              <PlusIcon />
            </button>
            {openMenu === 'plus' && (
              <AttachMenu
                onPick={pickFromPlusMenu}
                onSide={pickSideFromPlusMenu}
                onClose={closeMenu}
              />
            )}
          </div>
          <button
            type="button"
            className="composer__icon-button"
            aria-haspopup="dialog"
            aria-expanded={openMenu === 'command'}
            aria-label="Befehle und Skills"
            title={
              isDictating ? COMMAND_TITLE_DICTATING : 'Befehle und Skills – oder / ins Feld tippen'
            }
            disabled={isLocked || isDictating}
            onClick={(): void => {
              toggleMenu('command');
            }}
          >
            <SlashIcon />
          </button>
          {isDictating && <span className="composer__hint">{DICTATION_HINT}</span>}
          {isModelStatic ? (
            <span className="composer__model composer__model--static" title={ENDPOINT_MODEL_TITLE}>
              {renderModelName()}
            </span>
          ) : (
            <div className="composer__anchor">
              <button
                type="button"
                className={
                  fallbackModel === null
                    ? 'composer__model'
                    : 'composer__model composer__model--fallback'
                }
                title={fallbackModel === null ? undefined : FALLBACK_MODEL_TITLE}
                aria-haspopup="dialog"
                aria-expanded={openMenu === 'model'}
                aria-label={
                  isEndpoint
                    ? `Modell: ${modelLabel}`
                    : `Modell: ${modelLabel}, Denkaufwand ${effortText}`
                }
                onClick={(): void => {
                  toggleMenu('model');
                }}
              >
                {renderModelName()}
                {!isEndpoint && <span className="composer__effort">{effortText}</span>}
              </button>
              {openMenu === 'model' && renderModelMenu()}
            </div>
          )}
          <button
            type="button"
            className="composer__plan"
            aria-label={PLAN_LABEL}
            title={planTitle}
            disabled={!canPlan}
            onClick={plan}
          >
            <PlanIcon />
            <span>{PLAN_LABEL}</span>
          </button>
          {isRemote && (
            <span className="composer__host-mode" title="Betriebsart des Hosts">
              {operatingModeLabel(operatingMode)} · Host
            </span>
          )}
          {hasBrowser && (
            <button
              type="button"
              className={`composer__browser${session.chrome ? ' composer__browser--on' : ''}`}
              aria-pressed={session.chrome}
              title={`${session.chrome ? BROWSER_TITLE_ON : BROWSER_TITLE_OFF} ${modelNote}`}
              onClick={(): void => {
                runSessionCommand('chrome');
              }}
            >
              <GlobeIcon />
              <span>Browser</span>
            </button>
          )}
          <div className="composer__anchor composer__anchor--end">
            <button
              type="button"
              className="composer__mode"
              aria-haspopup="dialog"
              aria-expanded={openMenu === 'mode'}
              aria-label={`Modus: ${currentMode.label}`}
              onClick={(): void => {
                toggleMenu('mode');
              }}
            >
              <span className="composer__mode-icon">{currentMode.icon}</span>
              <span>{currentMode.label}</span>
            </button>
            {openMenu === 'mode' && (
              <ModeMenu
                mode={session.mode}
                effort={session.effort}
                onModeChange={changeMode}
                onEffortChange={changeEffort}
                onClose={closeMenu}
                placement="above"
                showEffort={!isEndpoint}
                efforts={isCodex ? codexEfforts(sessionCodexModel) : undefined}
              />
            )}
          </div>
          {hasMcp && (
            <McpProblemChip
              count={session.mcpProblems}
              onOpen={(): void => {
                setOpenMenu('mcp');
              }}
            />
          )}
          <button
            type="button"
            className="composer__send"
            aria-label="Senden (Enter)"
            title="Senden (Enter) – Umschalt+Enter für einen Zeilenumbruch"
            disabled={!canSend}
            onClick={send}
          >
            <SendArrow />
          </button>
        </div>
        {commandMenu.isOpen && (
          <CommandMenu
            sections={commandMenu.sections}
            highlighted={commandMenu.highlighted}
            onHighlight={commandMenu.setHighlighted}
            onPick={(row: CommandRow): void => {
              commandMenu.pick(row, pickRow);
            }}
            showFilter={commandMenu.showFilter}
            filter={commandMenu.filter}
            onFilterChange={commandMenu.setFilter}
            onNavigationKey={(event: KeyboardEvent<HTMLElement>): boolean =>
              commandMenu.handleNavigationKey(event, pickRow)
            }
            onClose={closeCommandMenu}
            session={session}
            onEffortChange={changeEffort}
            isSkillsOnly={false}
          />
        )}
      </div>
      {shownError !== null && (
        <p className="composer__error" role="alert">
          {shownError}
        </p>
      )}
      {openMenu === 'mcp' && <McpDialog session={session} onClose={closeMenu} />}
    </div>
  );
}

function placeholderFor(session: SessionSummary, hasComments: boolean, agent: string): string {
  const { status } = session;
  if (status === 'cancelled') {
    return 'Session abgebrochen – leg eine neue Session an.';
  }
  if (status === 'error') {
    return 'Agent beendet – starte ihn im Chat neu.';
  }
  if (hasComments) {
    return 'Nachricht zu den Kommentaren (optional) …';
  }
  if (isQuotaPause(session)) {
    return 'Pausiert – Kontingent aufgebraucht. Eine Nachricht setzt fort.';
  }
  if (status === 'waiting') {
    return `Antwort an ${agent} …`;
  }
  if (status === 'new') {
    return `Erste Nachricht an ${agent} … (/ für Skills)`;
  }
  return `Nachricht an ${agent} … (/ für Skills)`;
}

function isCommandError(reason: unknown): reason is CommandError {
  return typeof reason === 'object' && reason !== null && 'kind' in reason;
}

function describeError(reason: unknown): string {
  if (isCommandError(reason)) {
    if (reason.kind === 'sessionClosed') {
      return 'Die Session ist abgebrochen und nimmt keine Nachrichten mehr an.';
    }
    if (reason.kind === 'agentStopped') {
      return 'Der Agent läuft nicht mehr. Starte ihn im Chat neu.';
    }
    if (reason.kind === 'claudeNotFound') {
      return 'Claude-Kommandozeile nicht gefunden.';
    }
    if (reason.kind === 'codexNotFound') {
      return CODEX_NOT_FOUND_MESSAGE;
    }
    if (reason.kind === 'attachmentsWhileWaiting') {
      return 'Anhänge gehen erst, wenn die Rückfrage beantwortet ist.';
    }
    if (reason.kind === 'commentsWhileWaiting') {
      return 'Review-Kommentare gehen erst, wenn die Rückfrage beantwortet ist.';
    }
    if ('message' in reason) {
      return `Aktion fehlgeschlagen: ${reason.message}`;
    }
  }
  return `Aktion fehlgeschlagen: ${String(reason)}`;
}

function PlusIcon(): ReactElement {
  return (
    <svg
      width="15"
      height="15"
      viewBox="0 0 14 14"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinecap="round"
      aria-hidden="true"
    >
      <path d="M7 2v10M2 7h10" />
    </svg>
  );
}

function SlashIcon(): ReactElement {
  return (
    <svg
      width="15"
      height="15"
      viewBox="0 0 14 14"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinecap="round"
      aria-hidden="true"
    >
      <rect x="1.5" y="1.5" width="11" height="11" rx="2" />
      <path d="M8.6 4 5.4 10" />
    </svg>
  );
}

function GlobeIcon(): ReactElement {
  return (
    <svg
      width="14"
      height="14"
      viewBox="0 0 14 14"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinecap="round"
      aria-hidden="true"
    >
      <circle cx="7" cy="7" r="5.5" />
      <path d="M1.5 7h11M7 1.5c1.6 1.6 2.4 3.4 2.4 5.5S8.6 10.9 7 12.5C5.4 10.9 4.6 9.1 4.6 7S5.4 3.1 7 1.5Z" />
    </svg>
  );
}

function PlanIcon(): ReactElement {
  return (
    <svg
      width="13"
      height="13"
      viewBox="0 0 14 14"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d="M2 3.5h10M2 7h6.5M2 10.5h4M10 9l1.2 1.2L13 8.4" />
    </svg>
  );
}

function SendArrow(): ReactElement {
  return (
    <svg width="15" height="15" viewBox="0 0 14 14" fill="none" aria-hidden="true">
      <path
        d="M7 12V2.5M3 6.5 7 2.5l4 4"
        stroke="currentColor"
        strokeWidth="1.7"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}
