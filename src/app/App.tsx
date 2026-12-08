import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { ReactElement } from 'react';
import type { UnlistenFn } from '@tauri-apps/api/event';
import { ProjectHeader } from '@/app/ProjectHeader';
import { countRunningImplementations } from '@/app/sidebarMarks';
import { SessionActionError } from '@/app/SessionActionError';
import { ResizeHandle } from '@/components/ResizeHandle';
import { SessionHeader } from '@/app/SessionHeader';
import { Sidebar } from '@/app/Sidebar';
import { useAppUpdateCheck } from '@/features/appupdate/useAppUpdate';
import { useEnvironmentCheck } from '@/features/environment/useEnvironment';
import { ArchiveDialog } from '@/features/archive/ArchiveDialog';
import { ActivityArea } from '@/features/background/ActivityArea';
import { countRunning, indexByToolUseId } from '@/features/background/backgroundItems';
import { useSessionBackground } from '@/features/background/useSessionBackground';
import { IMPLEMENTATION_ARTIFACTS_HEADING } from '@/features/artifacts/artifactTexts';
import { ArtifactsView } from '@/features/artifacts/ArtifactsView';
import { useProjectArtifacts } from '@/features/artifacts/useProjectArtifacts';
import { ChatView } from '@/features/chat/ChatView';
import { commandDurations } from '@/features/chat/toolSummary';
import { DashboardView } from '@/features/dashboard/DashboardView';
import { useDashboard } from '@/features/dashboard/useDashboard';
import { useGitStatus } from '@/features/git/useGitStatus';
import {
  implementationAnchor,
  implementationArtifacts,
} from '@/features/implementation/implementationArtifacts';
import { NoteView } from '@/features/notes/NoteView';
import { useNotePlacement } from '@/features/notes/useNotePlacement';
import { ImplementationView as ImplementationMain } from '@/features/implementation/ImplementationView';
import { StationTrail } from '@/features/implementation/StationTrail';
import { useInquiry } from '@/features/implementation/useInquiry';
import { useImplementations } from '@/features/implementation/useImplementations';
import { useAgentQueueSync } from '@/features/queue/useAgentQueueSync';
import { useInboxSync } from '@/features/queue/useInboxSync';
import { countChangedFiles } from '@/features/changes/changesScope';
import { useSessionChanges } from '@/features/changes/useSessionChanges';
import { FilesView } from '@/features/files/FilesView';
import type { FilesPlace } from '@/features/files/filesReach';
import { filesViewKeyOfSession } from '@/features/files/openFromLink';
import { useSessionFileCount } from '@/features/files/useSessionFileCount';
import { ProjectOverview } from '@/features/projects/ProjectOverview';
import { chooseSession, sessionsOf } from '@/features/projects/projectStatus';
import { useProjectGroups } from '@/features/projects/useProjectGroups';
import { useProjectSummaries } from '@/features/projects/useProjectSummaries';
import { CloseGuard } from '@/features/remote/CloseGuard';
import { RemoteBanner } from '@/features/remote/RemoteBanner';
import { RemoteOffer } from '@/features/remote/RemoteOffer';
import { ShareEnded } from '@/features/remote/ShareEnded';
import { useEndpoints } from '@/features/endpoints/useEndpoints';
import { useOperatingMode } from '@/features/remote/useOperatingMode';
import { useProjectAccessSync } from '@/features/remote/useProjectAccess';
import {
  useEndedShares,
  type EndedShare,
  type EndedShares,
} from '@/features/remote/useEndedShares';
import { useRemoteSync } from '@/features/remote/useRemoteSync';
import { useRetroProgress } from '@/features/retro/useRetroProgress';
import { EmptyState } from '@/features/sessions/EmptyState';
import { NewSession } from '@/features/sessions/NewSession';
import { NewSprint } from '@/features/sprints/NewSprint';
import { useSprints } from '@/features/sprints/useSprints';
import { OverlapBar } from '@/features/sessions/OverlapBar';
import { useSessionOverlaps } from '@/features/sessions/useSessionOverlaps';
import { useSessionSummaries } from '@/features/sessions/useSessionSummaries';
import { openSide } from '@/features/side/openSide';
import { TerminalDock } from '@/features/terminal/TerminalDock';
import { useProjectTerminals } from '@/features/terminal/useProjectTerminals';
import { useViewedSession } from '@/features/sessions/useViewedSession';
import { SettingsView } from '@/features/settings/SettingsView';
import { useSettings } from '@/features/settings/useSettings';
import { SkinBackdrop } from '@/features/skins/SkinBackdrop';
import { useActiveSkins } from '@/features/skins/useActiveSkins';
import { UsageAlertBar } from '@/features/usage/UsageAlertBar';
import { useVoiceModel } from '@/features/voice/useVoiceModel';
import { useWaitingJump } from '@/features/waiting/useWaitingJump';
import { WaitingJumpNotice } from '@/features/waiting/WaitingJumpNotice';
import { onArtifactShow } from '@/lib/artifacts';
import type { ArtifactList } from '@/lib/bindings/ArtifactList';
import type { ArtifactShowEvent } from '@/lib/bindings/ArtifactShowEvent';
import type { BackgroundItem } from '@/lib/bindings/BackgroundItem';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { ChangesReach } from '@/lib/bindings/ChangesReach';
import type { GitSessionStatus } from '@/lib/bindings/GitSessionStatus';
import type { ImplementationView } from '@/lib/bindings/ImplementationView';
import type { Sprint } from '@/lib/bindings/Sprint';
import type { SprintCreated } from '@/lib/bindings/SprintCreated';
import type { ProjectCreated } from '@/lib/bindings/ProjectCreated';
import type { ProjectGroup } from '@/lib/bindings/ProjectGroup';
import type { ProjectRestored } from '@/lib/bindings/ProjectRestored';
import type { ProjectSummary } from '@/lib/bindings/ProjectSummary';
import type { SessionChanges } from '@/lib/bindings/SessionChanges';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { TerminalInfo } from '@/lib/bindings/TerminalInfo';
import type { TerminalPlacement } from '@/lib/bindings/TerminalPlacement';
import { setProjectGroupCollapsed } from '@/lib/projectGroups';
import { providerOf, type Provider } from '@/lib/provider';
import { usePanelCollapsed } from '@/lib/usePanelCollapsed';
import { usePanelWidth } from '@/lib/usePanelWidth';
import { useArtifactsStore } from '@/stores/artifacts';
import {
  setActivityOpen,
  toggleActivityOpen,
  useActivityOpen,
  useActivityPlacement,
} from '@/lib/activityArea';
import type { ReaderPlacement } from '@/lib/bindings/ReaderPlacement';
import { useFilesStore } from '@/stores/files';
import type { PendingLink } from '@/stores/files';
import { useImplementationStore } from '@/stores/implementation';
import { useReviewStore } from '@/stores/review';
import {
  useSessionsStore,
  type ImplementationViewKind,
  type ProjectView,
  type SessionView,
} from '@/stores/sessions';
import { useSettingsStore } from '@/stores/settings';
import { useTerminalStore } from '@/stores/terminal';
import './App.css';
import { homeIdOf } from '@/lib/sessionHome';

export function App(): ReactElement {
  const { sessions, upsertSession, removeSession, error: sessionsError } = useSessionSummaries();
  const { projects, upsertProject, removeProject, error: projectsError } = useProjectSummaries();
  const { groups, error: groupsError } = useProjectGroups();
  const {
    implementations,
    reload: reloadImplementations,
    error: implementationsError,
  } = useImplementations();
  const { sprints, error: sprintsError } = useSprints();
  // Die globale Warteschlange für Leiste, Marke „n warten“ und Zeilen (ADR 068).
  useAgentQueueSync();
  useInboxSync();
  // Aufgaben, Abläufe und Sessions des Dashboards; das Löschen einer Session sendet kein Ereignis.
  const reloadDashboard = useDashboard();
  // Fernsteuerung: Geräte und Hosts für Einstellungen, Leiste und Köpfe; die Rechte der Listen für gesperrte Bedienelemente.
  useRemoteSync();
  useProjectAccessSync(projects, sessions, groups);
  const { ended: endedShares, projectOfEntry }: EndedShares = useEndedShares(
    projects,
    sessions,
    implementations,
  );
  const activeSessionId: string | null = useSessionsStore((state) => state.activeSessionId);
  const activeImplementationId: string | null = useSessionsStore(
    (state) => state.activeImplementationId,
  );
  const showImplementation: boolean = useSessionsStore((state) => state.showImplementation);
  const implementationView: ImplementationViewKind = useSessionsStore(
    (state) => state.implementationView,
  );
  const selectImplementation = useSessionsStore((state) => state.selectImplementation);
  const showImplementationView = useSessionsStore((state) => state.showImplementationView);
  const activeProjectId: string | null = useSessionsStore((state) => state.activeProjectId);
  const showProjectOverview: boolean = useSessionsStore((state) => state.showProjectOverview);
  const showNewSession: boolean = useSessionsStore((state) => state.showNewSession);
  const showNewSprint: boolean = useSessionsStore((state) => state.showNewSprint);
  const showSettings: boolean = useSessionsStore((state) => state.showSettings);
  const showDashboard: boolean = useSessionsStore((state) => state.showDashboard);
  const activeView: SessionView = useSessionsStore((state) => state.activeView);
  const projectView: ProjectView = useSessionsStore((state) => state.projectView);
  const showView = useSessionsStore((state) => state.showView);
  const showProjectView = useSessionsStore((state) => state.showProjectView);
  const selectSession = useSessionsStore((state) => state.selectSession);
  const holdSession = useSessionsStore((state) => state.holdSession);
  const selectProject = useSessionsStore((state) => state.selectProject);
  const openNewSession = useSessionsStore((state) => state.openNewSession);
  const closeNewSession = useSessionsStore((state) => state.closeNewSession);
  const openNewSprint = useSessionsStore((state) => state.openNewSprint);
  const closeNewSprint = useSessionsStore((state) => state.closeNewSprint);
  const openSettings = useSessionsStore((state) => state.openSettings);
  const openDashboard = useSessionsStore((state) => state.openDashboard);
  const [isArchiveOpen, setIsArchiveOpen] = useState<boolean>(false);
  const isActivityOpen: boolean = useActivityOpen();
  const activityPlacement: ReaderPlacement = useActivityPlacement();
  const {
    overview: settingsOverview,
    error: settingsError,
    reload: reloadSettings,
  } = useSettings();
  useActiveSkins();
  // Kontingent-Warnungen kommen nur von der Claude-Kommandozeile mit dem Claude-Abo.
  const isClaude: boolean = useSettingsStore(
    (state) => (state.settings?.operatingMode ?? 'claude') === 'claude',
  );
  // Die Endpunkte (ADR 083) liegen für Anbieter-Marke und Modellmenüs im Store; ein Abo für die ganze App.
  const { endpoints } = useEndpoints();
  const setEndpoints = useSettingsStore((state) => state.setEndpoints);
  const defaultEndpointId: string | null = useSettingsStore(
    (state) => state.settings?.defaultEndpoint?.endpointId ?? null,
  );
  useEffect(() => {
    if (endpoints === null) {
      return;
    }
    setEndpoints(endpoints);
    // Ein gelöschter Standard-Endpunkt ist im Core schon geleert (ADR 083): die Einstellungen ziehen nach.
    if (
      defaultEndpointId !== null &&
      !endpoints.some((endpoint: Endpoint) => endpoint.id === defaultEndpointId)
    ) {
      reloadSettings();
    }
  }, [endpoints, setEndpoints, defaultEndpointId, reloadSettings]);
  const sidebarWidth = usePanelWidth('sidebar');
  const sidebarCollapsed = usePanelCollapsed('sidebar');
  const toggleSidebar = sidebarCollapsed.toggle;
  const backgroundWidth = usePanelWidth('background');
  const activityHeight = usePanelWidth('activityHeight');
  useVoiceModel();
  useRetroProgress();
  // Die Abfrage beim Start füllt den Store; der Punkt an „Einstellungen“ liest ihn.
  useAppUpdateCheck();
  // Dito für die Umgebung: der Punkt an „Einstellungen“ liest den Store.
  useEnvironmentCheck();

  // MCP-Zugang (ADR 046): der Agent wählt ein Artefakt aus. Ausgewählt wird, außer ein Kommentar-Kasten
  // zu einem Artefakt des Vorhabens ist offen (ADR 035: der getippte Text bliebe sonst nicht beim Artefakt);
  // die Ansicht springt nur, wenn der Benutzer gerade diese Session oder die Übersicht ihres Vorhabens sieht.
  const sessionsRef = useRef<SessionSummary[]>(sessions);
  useEffect(() => {
    sessionsRef.current = sessions;
  }, [sessions]);
  useEffect(() => {
    const controller = new AbortController();
    let unlisten: UnlistenFn | null = null;
    onArtifactShow((event: ArtifactShowEvent) => {
      const { boxes } = useReviewStore.getState();
      // Eine Session eines Sprints hat kein Vorhaben (ADR 084): Ihre Artefakte liegen beim Sprint.
      const owner: SessionSummary | undefined = sessionsRef.current.find(
        (session: SessionSummary) => session.id === event.sessionId,
      );
      const homeId: string = event.projectId ?? (owner === undefined ? '' : homeIdOf(owner));
      const isArtifactBoxOpen: boolean = sessionsOf(homeId, sessionsRef.current).some(
        (session: SessionSummary) => boxes[session.id]?.lineId.startsWith('artifact|') ?? false,
      );
      if (!isArtifactBoxOpen) {
        useArtifactsStore.getState().select(homeId, event.file);
      }
      const state = useSessionsStore.getState();
      if (
        state.showNewSession ||
        state.showNewSprint ||
        state.showSettings ||
        state.showDashboard ||
        state.showImplementation
      ) {
        return;
      }
      if (state.showProjectOverview) {
        if (state.activeProjectId === event.projectId) {
          state.showProjectView('artifacts');
        }
        return;
      }
      if (state.activeSessionId === event.sessionId) {
        state.showView('artifacts');
      }
    })
      .then((stop: UnlistenFn) => {
        if (controller.signal.aborted) {
          stop();
          return;
        }
        unlisten = stop;
      })
      .catch((reason: unknown) => {
        console.error('Auswahl von Artefakten nicht abonnierbar', reason);
      });
    return (): void => {
      controller.abort();
      if (unlisten !== null) {
        unlisten();
      }
    };
  }, []);
  useSessionOverlaps();
  // „Neues Vorhaben“, die Einstellungen und das Dashboard ersetzen den Inhalt; Session und Übersicht sind dann
  // nicht sichtbar, und keine Session gilt als gelesen (ADR 019).
  const isPageReplaced: boolean = showNewSession || showNewSprint || showSettings || showDashboard;
  // Beendet der Host die Freigabe, verschwindet das Vorhaben aus den Listen; die offene Ansicht zeigt dann den
  // Hinweis, statt auf eine andere Session auszuweichen.
  const endedSelection: EndedShare | undefined = isPageReplaced
    ? undefined
    : endedShares.find((share: EndedShare) =>
        showImplementation && activeImplementationId !== null
          ? share.entryIds.has(activeImplementationId)
          : showProjectOverview
            ? share.projectId === activeProjectId
            : activeSessionId !== null && share.entryIds.has(activeSessionId),
      );
  // Ein Vorhaben eines Hosts ohne Sessions: nur angeboten, oder gerade übernommen und noch ohne Liste. Das
  // gilt auch für die offene Session, deren Vorhaben der Gast nicht mehr hält (Neustart des Host, Gerät gesperrt):
  // Statt auf eine andere Session auszuweichen, zeigt die Hauptfläche das Angebot.
  const shownEntryId: string | null = showImplementation
    ? activeImplementationId
    : showProjectOverview
      ? null
      : activeSessionId;
  const isEntryMissing: boolean =
    shownEntryId !== null &&
    !sessions.some((session: SessionSummary) => session.id === shownEntryId) &&
    !implementations.some(
      (implementation: ImplementationView) => implementation.id === shownEntryId,
    );
  const offeredProjectId: string | null | undefined =
    showProjectOverview && !showImplementation
      ? activeProjectId
      : isEntryMissing && shownEntryId !== null
        ? projectOfEntry(shownEntryId)
        : null;
  const offeredProject: ProjectSummary | undefined =
    isPageReplaced || endedSelection !== undefined || offeredProjectId === null
      ? undefined
      : projects.find(
          (project: ProjectSummary) =>
            project.id === offeredProjectId &&
            project.access.kind === 'remote' &&
            sessionsOf(project.id, sessions).length === 0,
        );
  const isMainReplaced: boolean =
    isPageReplaced || endedSelection !== undefined || offeredProject !== undefined;

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent): void {
      if (event.ctrlKey && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'n') {
        event.preventDefault();
        openNewSession();
      }
      // Im Terminal verarbeitet xterm die Taste selbst und gibt sie nicht weiter; sie geht an die Shell.
      if (event.ctrlKey && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'b') {
        event.preventDefault();
        // Gehaltene Taste wiederholt das Ereignis; nur der erste Druck schaltet um.
        if (!event.repeat) {
          toggleSidebar();
        }
      }
    }
    window.addEventListener('keydown', handleKeyDown);
    return (): void => {
      window.removeEventListener('keydown', handleKeyDown);
    };
  }, [openNewSession, toggleSidebar]);

  // Ohne gewählte Session öffnet sich die neueste (Sessions kommen neueste zuerst) — nach einem Neustart
  // steht sonst der Leerzustand vor einer vollen Sidebar.
  // Die Übersicht eines Vorhabens gilt nur, solange das Vorhaben da ist (archiviert → bisherige Auswahl); ihre
  // Changes und Zähler liest der Core über die Session mit der höchsten Nummer.
  // Eine Umsetzung (ADR 048) zeigt sich wie die Übersicht in der Reichweite ihres Vorhabens: Changes
  // und Artefakte liest der Core über dessen Session mit der höchsten Nummer.
  const shownImplementation: ImplementationView | undefined =
    showImplementation && !isMainReplaced && activeImplementationId !== null
      ? implementations.find(
          (implementation: ImplementationView) => implementation.id === activeImplementationId,
        )
      : undefined;
  // Die Umsetzung eines Sprints hat kein Vorhaben (ADR 084): Ihre Ansicht trägt den Kopf des Sprints.
  const shownSprint: Sprint | undefined =
    shownImplementation?.sprintId == null
      ? undefined
      : sprints.find((sprint: Sprint) => sprint.id === shownImplementation.sprintId);
  const overviewProjectId: string | null =
    shownImplementation?.projectId ??
    (showProjectOverview && !isMainReplaced ? activeProjectId : null);
  const overviewProject: ProjectSummary | undefined =
    overviewProjectId === null
      ? undefined
      : projects.find((project: ProjectSummary) => project.id === overviewProjectId);
  const overviewSessions: SessionSummary[] =
    overviewProject === undefined ? [] : sessionsOf(overviewProject.id, sessions);
  const isOverview: boolean = overviewProject !== undefined && overviewSessions.length > 0;
  const chosenSession: SessionSummary | undefined = chooseSession(sessions, activeSessionId);
  const isImplementation: boolean = isOverview && shownImplementation !== undefined;
  const hasProjectRepositories: boolean = (overviewProject?.repositoryNames.length ?? 0) > 0;
  // Die Sprint-Ansicht hat keine Session (ADR 085): Dock, Bereich Aktivität und Artefakte hängen an dieser
  // Größe und zeigten sonst die der zuletzt gewählten Session.
  const currentSession: SessionSummary | undefined =
    shownSprint !== undefined
      ? undefined
      : isOverview
        ? overviewSessions[overviewSessions.length - 1]
        : chosenSession;
  // Der Rückfall (`chooseSession`: die erste Session mit eigener Zeile) gilt einmal und bleibt dann stehen: Sie wechselt
  // mit jeder Aktivität, die Ansicht spränge sonst ohne Zutun in eine andere Session.
  const chosenSessionId: string | null = chosenSession?.id ?? null;
  useEffect(() => {
    // Zeigt die Hauptfläche den Hinweis oder das Angebot, bleibt die gewählte Session stehen, auch wenn sie fehlt.
    if (chosenSessionId !== null && endedSelection === undefined && offeredProject === undefined) {
      holdSession(chosenSessionId);
    }
  }, [chosenSessionId, endedSelection, offeredProject, holdSession]);
  const shownSessionId: string | null =
    isMainReplaced || isOverview || shownSprint !== undefined ? null : (currentSession?.id ?? null);
  // Bei offener Umsetzung zählt die Station im Fokus als die gezeigte.
  const shownStationId: string | null = useImplementationStore((state) =>
    shownImplementation === undefined ? null : (state.focused[shownImplementation.id] ?? null),
  );
  const waitingNotice: string | null = useWaitingJump(sessions, implementations, {
    sessionId: shownSessionId,
    stationId: shownStationId,
  });

  // Ohne Repository zeigt „Dateien“ nur die Session-Dateien; ob es welche gibt, wird dafür eigens gezählt. Die
  // Umsetzung bleibt bei den Repositories.
  const fileCountSessionId: string | null =
    !isMainReplaced &&
    currentSession !== undefined &&
    !isImplementation &&
    (isOverview ? !hasProjectRepositories : currentSession.repositoryCount === 0)
      ? currentSession.id
      : null;
  // Ein Dateilink mitten im Zug kann auf die erste Session-Datei zeigen: er muss neu zählen lassen, sonst öffnet
  // sich der Reiter erst beim nächsten Statuswechsel.
  const waitingSessionFile: string = useFilesStore((state) => {
    const link: PendingLink | null | undefined =
      state.selections[filesViewKeyOfSession(fileCountSessionId ?? '')]?.pendingLink;
    return link?.kind === 'session' ? link.path : '';
  });
  const sessionFileCount: number | null = useSessionFileCount(
    fileCountSessionId,
    `${currentSession?.status ?? ''}|${waitingSessionFile}`,
  );
  const hasSessionFiles: boolean = (sessionFileCount ?? 0) > 0;
  // Der gewählte Reiter bleibt beim Session-Wechsel stehen; ohne Repository gibt es „Dateien“ nur mit
  // Session-Dateien.
  let isFilesView: boolean;
  if (!isOverview) {
    isFilesView =
      !isMainReplaced &&
      activeView === 'files' &&
      currentSession !== undefined &&
      (currentSession.repositoryCount > 0 || hasSessionFiles);
  } else if (isImplementation) {
    isFilesView = implementationView === 'files' && hasProjectRepositories;
  } else {
    isFilesView = projectView === 'files' && (hasProjectRepositories || hasSessionFiles);
  }
  // Die Artefakte gehören dem Vorhaben; in der Übersicht fragt die neueste Session ab (wie bei den Changes).
  const { list: artifacts }: { list: ArtifactList | null } = useProjectArtifacts(
    isMainReplaced ? null : (currentSession?.id ?? null),
    isMainReplaced ? null : (currentSession?.projectId ?? null),
  );
  const artifactCount: number = artifacts?.items.length ?? 0;
  // Die Umsetzung zeigt nur, was Sessions ihrer Stationen und Rückfragen angelegt haben.
  const implementationArtifactList: ArtifactList | null = useMemo(
    () =>
      artifacts === null || shownImplementation === undefined
        ? null
        : implementationArtifacts(artifacts, shownImplementation, sessions),
    [artifacts, shownImplementation, sessions],
  );
  // Ohne Artefakt fällt die Ansicht auf Chat bzw. Übersicht zurück.
  const isArtifactsView: boolean = isOverview
    ? !isImplementation && projectView === 'artifacts' && artifactCount > 0
    : !isMainReplaced && activeView === 'artifacts' && artifactCount > 0;
  // Die Notiz oben gehört dem Vorhaben der Übersicht bzw. der Session. Ohne Vorhaben (Sprint), bei einem Vorhaben
  // eines anderen Rechners und ohne die Einstellung „Als Reiter oben“ fällt ein gemerkter Reiter „Notiz“ zurück.
  // Die Umsetzung entscheidet das selbst (`ImplementationView`).
  const noteProjectId: string | null = isMainReplaced
    ? null
    : isOverview
      ? (overviewProject?.id ?? null)
      : (currentSession?.projectId ?? null);
  const isNoteOffered: boolean = useNotePlacement(noteProjectId) === 'tab';
  const isNoteTab: boolean =
    isNoteOffered &&
    (isOverview
      ? !isImplementation && projectView === 'note'
      : shownSprint === undefined && activeView === 'note');
  // Die Umsetzung liest ihre Changes über eine ihrer Sessions; das Vorhaben über die neueste.
  const anchorSession: SessionSummary | null = useMemo(
    () =>
      shownImplementation === undefined
        ? null
        : implementationAnchor(shownImplementation, sessions),
    [shownImplementation, sessions],
  );
  const changesReach: ChangesReach = isImplementation
    ? 'implementation'
    : isOverview
      ? 'project'
      : 'session';
  const {
    changes,
    error: changesError,
    reload: reloadChanges,
  } = useSessionChanges(
    isMainReplaced ? null : isImplementation ? anchorSession : (currentSession ?? null),
    changesReach,
    isFilesView || isOverview,
  );

  const filesViewKey: string = isImplementation
    ? `implementation:${shownImplementation?.id ?? ''}`
    : isOverview
      ? `project:${overviewProjectId ?? ''}`
      : `session:${currentSession?.id ?? ''}`;

  // Strg P: aus jeder Ansicht des Vorhabens in „Dateien“ und mit dem Fokus ins Suchfeld. Ohne Repository gibt
  // es nichts zu suchen, dann bleibt das Kürzel unberührt.
  const canSearchFiles: boolean = isOverview
    ? hasProjectRepositories
    : !isMainReplaced && currentSession !== undefined && currentSession.repositoryCount > 0;
  useEffect(() => {
    if (!canSearchFiles) {
      return undefined;
    }
    function handleKeyDown(event: KeyboardEvent): void {
      if (!event.ctrlKey || event.shiftKey || event.altKey || event.key.toLowerCase() !== 'p') {
        return;
      }
      event.preventDefault();
      if (isImplementation) {
        showImplementationView('files');
      } else if (isOverview) {
        showProjectView('files');
      } else {
        showView('files');
      }
      const files = useFilesStore.getState();
      files.update(filesViewKey, {
        focusSearch: (files.selections[filesViewKey]?.focusSearch ?? 0) + 1,
      });
    }
    window.addEventListener('keydown', handleKeyDown);
    return (): void => {
      window.removeEventListener('keydown', handleKeyDown);
    };
  }, [
    canSearchFiles,
    isImplementation,
    isOverview,
    filesViewKey,
    showImplementationView,
    showProjectView,
    showView,
  ]);

  // Kopfzeile (Zähler), Verlauf (Zeilen) und Panel brauchen dieselben Daten — einmal laden, nicht je Verbraucher.
  // Die Übersicht hat keinen Knopf für das Panel und zeigt deshalb keins.
  const visibleSession: SessionSummary | null =
    isMainReplaced || isOverview ? null : (currentSession ?? null);
  useViewedSession(visibleSession === null ? null : visibleSession.id);
  // Git-Zustand für Branch-Pille (Kopfzeile) und Git-Seite („Dateien“): einmal je sichtbarer Session, nur in der
  // Reichweite Session — die Übersicht des Vorhabens bedient kein Git.
  const { status: gitStatus, reload: reloadGit } = useGitStatus(visibleSession, isFilesView);
  // Baum und Verlauf des Reiters laden von selbst neu, sobald sich die Changes des Vorhabens ändern.
  const reloadAfterGitAction = useCallback((): void => {
    reloadGit();
    reloadChanges();
  }, [reloadGit, reloadChanges]);
  const { background, error: backgroundError } = useSessionBackground(
    visibleSession === null ? null : visibleSession.id,
  );
  const backgroundItems: readonly BackgroundItem[] = useMemo(
    () => (background === null ? [] : background.items),
    [background],
  );
  const backgroundByToolUseId: ReadonlyMap<string, BackgroundItem> = useMemo(
    () => indexByToolUseId(backgroundItems),
    [backgroundItems],
  );
  // Die Dauer beendeter Befehle für die Zeilen der Werkzeuge im Verlauf.
  const durationByToolUseId: ReadonlyMap<string, number> = useMemo(
    () => commandDurations(backgroundItems),
    [backgroundItems],
  );

  // Das Terminal-Dock gehört dem sichtbaren Vorhaben (Session oder Übersicht); in „Neues Vorhaben“ und den
  // Einstellungen gibt es keins.
  const terminalProjectId: string | null = isMainReplaced
    ? null
    : (currentSession?.projectId ?? null);
  const {
    terminals,
    isLoaded: areTerminalsLoaded,
    error: terminalsError,
  } = useProjectTerminals(terminalProjectId);
  const runningTerminalCount: number = terminals.filter(
    (terminal: TerminalInfo) => terminal.running,
  ).length;
  const terminalPlacement: TerminalPlacement = useSettingsStore(
    (state) => state.settings?.terminalPlacement ?? 'bottom',
  );
  const isTerminalOpen: boolean = useTerminalStore((state) => state.isOpen);
  const isTerminalMaximized: boolean = useTerminalStore((state) => state.isMaximized);
  const toggleTerminalOpen = useTerminalStore((state) => state.toggle);
  const isDockShown: boolean = isTerminalOpen && terminalProjectId !== null;
  const isDockFilling: boolean =
    isDockShown && isTerminalMaximized && terminalPlacement === 'bottom';

  // Liegen Dock und Bereich „Aktivität“ in derselben Lage, teilen sie sich den Platz: das eine schließt das andere.
  const handleToggleTerminal = useCallback((): void => {
    if (!isTerminalOpen && isActivityOpen && terminalPlacement === activityPlacement) {
      setActivityOpen(false);
    }
    toggleTerminalOpen();
  }, [isTerminalOpen, isActivityOpen, terminalPlacement, activityPlacement, toggleTerminalOpen]);

  useEffect(() => {
    if (terminalProjectId === null) {
      return undefined;
    }
    function handleKeyDown(event: KeyboardEvent): void {
      if (event.ctrlKey && !event.altKey && event.key.toLowerCase() === 'ö') {
        event.preventDefault();
        handleToggleTerminal();
      }
    }
    window.addEventListener('keydown', handleKeyDown);
    return (): void => {
      window.removeEventListener('keydown', handleKeyDown);
    };
  }, [terminalProjectId, handleToggleTerminal]);

  function renderTerminalDock(): ReactElement | null {
    if (terminalProjectId === null) {
      return null;
    }
    return (
      <TerminalDock
        key={terminalProjectId}
        projectId={terminalProjectId}
        terminals={terminals}
        isLoaded={areTerminalsLoaded}
        listError={terminalsError}
        placement={terminalPlacement}
      />
    );
  }

  // Strg+; öffnet die Nebenfrage der Session, deren Chat gerade vor der Eingabeleiste steht. Auf deutscher
  // Tastatur liegt das Semikolon auf Umschalt+Komma: `shiftKey` darf die Abfrage nicht ausschließen.
  const chatSessionId: string | null =
    visibleSession !== null && !isFilesView && !isArtifactsView && !isNoteTab
      ? visibleSession.id
      : null;
  // Die Nebenfrage fragt den Anbieter der Session ab: mit Endpunkt der Endpunkt, sonst die Betriebsart, in
  // der sie läuft (bei einem Host die seine).
  const chatProvider: Provider = providerOf(
    useOperatingMode(visibleSession?.projectId ?? null),
    visibleSession?.endpoint ?? null,
  );
  useEffect(() => {
    if (chatSessionId === null) {
      return undefined;
    }
    function handleKeyDown(event: KeyboardEvent): void {
      if (event.ctrlKey && !event.altKey && event.key === ';' && chatSessionId !== null) {
        event.preventDefault();
        openSide(chatSessionId, chatProvider);
      }
    }
    window.addEventListener('keydown', handleKeyDown);
    return (): void => {
      window.removeEventListener('keydown', handleKeyDown);
    };
  }, [chatSessionId, chatProvider]);

  // Der Core sendet für den Anfangsstatus keine Änderung — die Rückgabe von `createProject` muss selbst in die Liste.
  function handleCreated(created: ProjectCreated): void {
    upsertProject(created.project);
    upsertSession(created.session);
    selectSession(created.session.id);
    // Das neue Vorhaben soll in der Leiste stehen; bleibt die Gruppe zu, ist es trotzdem offen.
    const collapsedGroup: ProjectGroup | undefined = groups.find(
      (group: ProjectGroup) => group.id === created.project.groupId && group.collapsed,
    );
    if (collapsedGroup !== undefined) {
      setProjectGroupCollapsed(collapsedGroup.id, false).catch((reason: unknown) => {
        console.error('Gruppe nicht aufgeklappt', reason);
      });
    }
  }

  // Der Core sendet beim Wiederherstellen keine Änderung — die Rückgabe muss selbst in die Listen; die Auswahl bleibt.
  function handleRestored(restored: ProjectRestored): void {
    upsertProject(restored.project);
    for (const session of restored.sessions) {
      upsertSession(session);
    }
    reloadImplementations();
  }

  function handleArchived(projectId: string): void {
    removeProject(projectId);
    reloadImplementations();
    for (const session of sessions) {
      if (session.projectId === projectId) {
        removeSession(session.id);
      }
    }
  }

  function handleSessionDeleted(session: SessionSummary, isProjectDeleted: boolean): void {
    removeSession(session.id);
    reloadImplementations();
    // Das Löschen sendet kein Ereignis: Die Karte „Master ausgefallen“ stünde sonst erst beim nächsten.
    reloadDashboard();
    if (isProjectDeleted && session.projectId !== null) {
      removeProject(session.projectId);
    }
  }

  function projectNameOf(session: SessionSummary): string {
    const project: ProjectSummary | undefined = projects.find(
      (candidate: ProjectSummary) => candidate.id === session.projectId,
    );
    return project === undefined ? session.name : project.name;
  }

  // Der Core sendet für den Anfangsstatus keine Änderung — die Rückgabe von `createSessionInProject` muss selbst in die Liste.
  function handleSessionCreated(created: SessionSummary): void {
    upsertSession(created);
    selectSession(created.id);
  }

  const startInquiry = useInquiry(handleSessionCreated);

  // „Dateien“ liest ohne Wahl in der Reichweite des Ortes (wie „Changes“); `changes` sind deren Daten.
  function renderFiles(
    place: FilesPlace,
    base: SessionSummary,
    viewKey: string,
    implementationId: string | null,
    git: GitSessionStatus | null,
  ): ReactElement {
    const homeId: string = homeIdOf(base);
    // Die Git-Seite braucht die Changes der Session (Reichweite Session); in den Übersichten gibt es sie nicht.
    const sessionChanges: SessionChanges | null = place === 'session' ? changes : null;
    return (
      <FilesView
        key={viewKey}
        viewKey={viewKey}
        place={place}
        base={base}
        implementationId={implementationId}
        sessions={sessionsOf(homeId, sessions)}
        implementations={implementations.filter(
          (candidate: ImplementationView) => (candidate.projectId ?? candidate.sprintId) === homeId,
        )}
        defaultChanges={changes}
        defaultError={changesError}
        git={git}
        sessionChanges={sessionChanges}
        onChanged={reloadAfterGitAction}
        hasRepositories={place === 'session' ? base.repositoryCount > 0 : hasProjectRepositories}
      />
    );
  }

  function renderOverview(project: ProjectSummary, latestSession: SessionSummary): ReactElement {
    // Ein Schlüssel für die ganze Ansicht, nicht je Kind: gleiche Schlüssel an Geschwistern lassen React beim
    // Wechsel Kopfzeilen duplizieren statt ersetzen.
    return (
      <Fragment key={project.id}>
        <ProjectHeader
          project={project}
          sessions={overviewSessions}
          runningImplementations={countRunningImplementations(project.id, implementations)}
          activeView={projectViewShown()}
          changesCount={changes === null ? null : countChangedFiles(changes)}
          artifactCount={artifactCount}
          hasSessionFiles={hasSessionFiles}
          onShowView={showProjectView}
          onProjectChanged={upsertProject}
          terminalCount={runningTerminalCount}
          isTerminalOpen={isTerminalOpen}
          onToggleTerminal={handleToggleTerminal}
        />
        {renderOverviewBody(project, latestSession)}
      </Fragment>
    );
  }

  function renderImplementation(
    implementation: ImplementationView,
    project: ProjectSummary,
    latestSession: SessionSummary,
  ): ReactElement {
    return (
      <Fragment key={implementation.id}>
        <ImplementationMain
          implementation={implementation}
          projectName={project.name}
          activeView={implementationView}
          hasChanges={hasProjectRepositories && anchorSession !== null}
          changesCount={changes === null ? null : countChangedFiles(changes)}
          artifactCount={implementationArtifactList?.items.length ?? 0}
          artifacts={
            implementationArtifactList === null ? null : (
              <ArtifactsView
                sessionId={latestSession.id}
                projectId={project.id}
                currentSessionId={null}
                list={implementationArtifactList}
                heading={IMPLEMENTATION_ARTIFACTS_HEADING}
              />
            )
          }
          sessions={sessions}
          implementations={implementations}
          files={renderFiles(
            'implementation',
            anchorSession ?? latestSession,
            `implementation:${implementation.id}`,
            implementation.id,
            null,
          )}
          onNewInquiry={startInquiry}
          terminalCount={runningTerminalCount}
          isTerminalOpen={isTerminalOpen}
          onToggleTerminal={handleToggleTerminal}
          onShowView={showImplementationView}
          onOpenProject={(): void => {
            selectProject(project.id);
          }}
        />
      </Fragment>
    );
  }

  // Der Core hat Sprint und Master angelegt; die Session kommt mit ihrem Ereignis in die Liste.
  function handleSprintCreated(created: SprintCreated): void {
    closeNewSprint();
    selectSession(created.sessionId);
  }

  // Ohne Plan gibt es noch keine Ansicht: Dann zeigt der Sprint den Chat seines Masters.
  function openSprint(sprint: Sprint): void {
    if (sprint.implementationId !== null) {
      selectImplementation(sprint.implementationId);
    } else if (sprint.masterSessionId !== null) {
      selectSession(sprint.masterSessionId);
    }
  }

  function renderSprint(implementation: ImplementationView, sprint: Sprint): ReactElement {
    return (
      <Fragment key={implementation.id}>
        <ImplementationMain
          implementation={implementation}
          sprint={sprint}
          projectName={sprint.title}
          activeView="flow"
          hasChanges={false}
          changesCount={null}
          artifactCount={0}
          artifacts={null}
          sessions={sessions}
          implementations={implementations}
          files={null}
          onNewInquiry={startInquiry}
          terminalCount={runningTerminalCount}
          isTerminalOpen={false}
          onShowView={showImplementationView}
          onOpenProject={(): void => {
            // Der Sprint hat keine Übersicht; sein Master ist die Session, die ihn leitet.
            if (sprint.masterSessionId !== null) {
              selectSession(sprint.masterSessionId);
            }
          }}
        />
      </Fragment>
    );
  }

  function projectViewShown(): ProjectView {
    if (isNoteTab) {
      return 'note';
    }
    if (isArtifactsView) {
      return 'artifacts';
    }
    if (isFilesView) {
      return 'files';
    }
    return 'overview';
  }

  function renderOverviewBody(
    project: ProjectSummary,
    latestSession: SessionSummary,
  ): ReactElement {
    if (isNoteTab) {
      return <NoteView projectId={project.id} />;
    }
    if (isArtifactsView && artifacts !== null) {
      return (
        <ArtifactsView
          sessionId={latestSession.id}
          projectId={project.id}
          currentSessionId={null}
          list={artifacts}
        />
      );
    }
    if (isFilesView) {
      return renderFiles('overview', latestSession, `project:${project.id}`, null, null);
    }
    return (
      <ProjectOverview
        project={project}
        sessions={overviewSessions}
        changes={changes}
        onOpenSession={selectSession}
        onSessionCreated={handleSessionCreated}
        onProjectChanged={upsertProject}
        projects={projects}
        groups={groups}
      />
    );
  }

  function sessionViewShown(): SessionView {
    if (isNoteTab) {
      return 'note';
    }
    if (isArtifactsView) {
      return 'artifacts';
    }
    if (isFilesView) {
      return 'files';
    }
    return 'chat';
  }

  function renderSessionBody(session: SessionSummary): ReactElement {
    if (isNoteTab && session.projectId !== null) {
      return <NoteView projectId={session.projectId} />;
    }
    if (isArtifactsView && artifacts !== null) {
      return (
        <ArtifactsView
          sessionId={session.id}
          projectId={homeIdOf(session)}
          currentSessionId={session.id}
          list={artifacts}
        />
      );
    }
    if (isFilesView) {
      return renderFiles('session', session, `session:${session.id}`, null, gitStatus);
    }
    return (
      <ChatView
        key={session.id}
        session={session}
        projectName={projectNameOf(session)}
        backgroundByToolUseId={backgroundByToolUseId}
        durationByToolUseId={durationByToolUseId}
        artifacts={artifacts}
        onSessionCreated={handleSessionCreated}
        selfRelease={
          projects.find((project: ProjectSummary) => project.id === session.projectId)
            ?.selfRelease ?? null
        }
        sessions={sessions}
        implementations={implementations}
        projects={projects}
        onOpenSession={selectSession}
        onOpenImplementation={selectImplementation}
      />
    );
  }

  function renderMain(): ReactElement {
    if (showSettings) {
      return (
        <SettingsView
          sessions={sessions}
          overview={settingsOverview}
          loadError={settingsError}
          onReload={reloadSettings}
        />
      );
    }
    if (showDashboard) {
      return (
        <DashboardView
          groups={groups}
          sessions={sessions}
          implementations={implementations}
          projects={projects}
          sprints={sprints}
          onOpenSession={selectSession}
          onOpenImplementation={selectImplementation}
        />
      );
    }
    if (showNewSession) {
      return <NewSession groups={groups} onCreated={handleCreated} onCancel={closeNewSession} />;
    }
    if (showNewSprint) {
      return <NewSprint onCreated={handleSprintCreated} onCancel={closeNewSprint} />;
    }
    if (endedSelection !== undefined) {
      return <ShareEnded projectName={endedSelection.projectName} />;
    }
    if (offeredProject !== undefined && offeredProject.access.kind === 'remote') {
      return (
        <RemoteOffer
          project={offeredProject}
          access={offeredProject.access}
          onProjectChanged={upsertProject}
        />
      );
    }
    if (shownImplementation !== undefined && shownSprint !== undefined) {
      return renderSprint(shownImplementation, shownSprint);
    }
    if (
      shownImplementation !== undefined &&
      overviewProject !== undefined &&
      isImplementation &&
      currentSession !== undefined
    ) {
      return renderImplementation(shownImplementation, overviewProject, currentSession);
    }
    if (overviewProject !== undefined && isOverview && currentSession !== undefined) {
      return renderOverview(overviewProject, currentSession);
    }
    if (currentSession !== undefined) {
      const trailImplementation: ImplementationView | undefined =
        currentSession.stationOf === null
          ? undefined
          : implementations.find(
              (candidate: ImplementationView) => candidate.id === currentSession.stationOf,
            );
      // Ein Schlüssel für die ganze Ansicht: Kopfzeile, Fehlerleiste und Inhalt wechseln beim Session-Wechsel als Einheit.
      return (
        <Fragment key={currentSession.id}>
          <SessionHeader
            session={currentSession}
            projectName={projectNameOf(currentSession)}
            activeView={sessionViewShown()}
            changesCount={changes === null ? null : countChangedFiles(changes)}
            changes={changes}
            gitStatus={gitStatus}
            artifactCount={artifactCount}
            hasSessionFiles={hasSessionFiles}
            runningActivityCount={countRunning(backgroundItems)}
            isActivityOpen={isActivityOpen}
            onToggleActivity={toggleActivityOpen}
            terminalCount={runningTerminalCount}
            isTerminalOpen={isTerminalOpen}
            onToggleTerminal={handleToggleTerminal}
            onShowView={showView}
            isMaster={implementations.some(
              (candidate: ImplementationView) =>
                candidate.masterSessionId === currentSession.id && candidate.finishedAt === null,
            )}
            onOpenProject={(): void => {
              // Eine Session eines Sprints hat kein Vorhaben zum Öffnen (ADR 084).
              if (currentSession.projectId !== null) {
                selectProject(currentSession.projectId);
              }
            }}
          />
          {currentSession.projectId !== null && (
            <RemoteBanner projectId={currentSession.projectId} />
          )}
          {trailImplementation !== undefined && (
            <StationTrail
              implementation={trailImplementation}
              sessionId={currentSession.id}
              onOpenImplementation={selectImplementation}
            />
          )}
          <SessionActionError sessionId={currentSession.id} />
          {isClaude && <UsageAlertBar />}
          <OverlapBar sessionId={currentSession.id} projectId={homeIdOf(currentSession)} />
          <div className="app__session-split">
            <div className="app__session-body" data-resize-fill>
              {renderSessionBody(currentSession)}
            </div>
            {isActivityOpen && activityPlacement === 'bottom' && (
              <>
                <ResizeHandle
                  edge="start"
                  axis="y"
                  label="Höhe der Aktivität"
                  {...activityHeight.handleProps}
                />
                <ActivityArea
                  key={currentSession.id}
                  placement="bottom"
                  size={activityHeight.width}
                  session={currentSession}
                  background={background}
                  error={backgroundError}
                />
              </>
            )}
          </div>
        </Fragment>
      );
    }
    return <EmptyState onCreate={openNewSession} />;
  }

  return (
    <div className="app">
      <CloseGuard />
      <Sidebar
        width={sidebarWidth.width}
        isMinimized={sidebarCollapsed.isCollapsed}
        onToggleMinimized={sidebarCollapsed.toggle}
        projects={projects}
        groups={groups}
        sessions={sessions}
        implementations={implementations}
        sprints={sprints}
        activeSessionId={shownSessionId}
        activeProjectId={activeProjectId}
        activeImplementationId={isImplementation ? (shownImplementation?.id ?? null) : null}
        activeSprintId={shownSprint?.id ?? null}
        showProjectOverview={(isOverview && !isImplementation) || offeredProject !== undefined}
        isSettingsOpen={showSettings}
        isDashboardOpen={showDashboard}
        loadError={
          projectsError ?? groupsError ?? sessionsError ?? implementationsError ?? sprintsError
        }
        onSelectSession={selectSession}
        onSelectProject={selectProject}
        onSelectImplementation={selectImplementation}
        onSelectSprint={openSprint}
        onNewSprint={openNewSprint}
        onNew={openNewSession}
        onOpenSettings={openSettings}
        onOpenDashboard={openDashboard}
        onOpenArchive={(): void => {
          setIsArchiveOpen(true);
        }}
        onArchived={handleArchived}
        onProjectChanged={upsertProject}
        onSessionDeleted={handleSessionDeleted}
      />
      {!sidebarCollapsed.isCollapsed && (
        <ResizeHandle edge="end" label="Breite der Seitenleiste" {...sidebarWidth.handleProps} />
      )}
      <main className="app__main" data-resize-fill>
        <SkinBackdrop area="content" />
        <div className={`app__content${isDockFilling ? ' app__content--hidden' : ''}`}>
          {renderMain()}
        </div>
        {isDockShown && terminalPlacement === 'bottom' && renderTerminalDock()}
        <WaitingJumpNotice text={waitingNotice} />
      </main>
      {isDockShown && terminalPlacement === 'right' && renderTerminalDock()}
      {isActivityOpen && activityPlacement === 'right' && visibleSession !== null && (
        <>
          <ResizeHandle
            edge="start"
            label="Breite der Aktivität"
            {...backgroundWidth.handleProps}
          />
          <ActivityArea
            key={visibleSession.id}
            placement="right"
            size={backgroundWidth.width}
            session={visibleSession}
            background={background}
            error={backgroundError}
          />
        </>
      )}
      {isArchiveOpen && (
        <ArchiveDialog
          onRestored={handleRestored}
          onClose={(): void => {
            setIsArchiveOpen(false);
          }}
        />
      )}
    </div>
  );
}
