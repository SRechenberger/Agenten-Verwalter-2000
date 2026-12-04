import { create } from 'zustand';
import type { EndpointChoice } from '@/lib/bindings/EndpointChoice';
import type { ModelId } from '@/lib/bindings/ModelId';

export const SESSION_VIEWS = ['chat', 'changes', 'files', 'artifacts', 'note'] as const;
export type SessionView = (typeof SESSION_VIEWS)[number];

export const PROJECT_VIEWS = ['overview', 'changes', 'files', 'artifacts', 'note'] as const;
export type ProjectView = (typeof PROJECT_VIEWS)[number];

export const IMPLEMENTATION_VIEWS = ['flow', 'changes', 'files', 'artifacts', 'note'] as const;
export type ImplementationViewKind = (typeof IMPLEMENTATION_VIEWS)[number];

export type RenameKind = 'session' | 'project' | 'implementation' | 'group';

export interface RenameTarget {
  kind: RenameKind;
  id: string;
}

/** Vorbelegung für „Neues Vorhaben“ aus einer Einstiegszeile (ADR 052). */
export interface NewSessionPrefill {
  task: string;
  model: ModelId | null;
  /** Das Endpunkt-Modell aus der Zeile (ADR 083, A6), wenn es ein angebotenes ist; sonst `null`. */
  endpoint: EndpointChoice | null;
  repositoryIds: string[];
}

interface SessionsState {
  activeSessionId: string | null;
  /** Reiter der offenen Session; beim Wechsel kommt der zuletzt gewählte Reiter der Ziel-Session zurück. */
  activeView: SessionView;
  /** Session-ID → zuletzt gewählter Reiter; fehlt ein Eintrag, öffnet die Session im Chat. */
  viewBySession: Record<string, SessionView>;
  showNewSession: boolean;
  /** `true`: die Seite „Neuer Sprint“ (ADR 084) statt Session, Übersicht, Umsetzung oder Einstellungen. */
  showNewSprint: boolean;
  /** Vorbelegung des Dialogs „Neues Vorhaben“; `null` = leerer Dialog. */
  newSessionPrefill: NewSessionPrefill | null;
  /** `true`: die Einstellungsseite statt Session, Übersicht oder „Neues Vorhaben“. */
  showSettings: boolean;
  /** `true`: das Dashboard statt Session, Übersicht, Umsetzung oder Einstellungen; Startansicht (ADR 071). */
  showDashboard: boolean;
  activeProjectId: string | null;
  /** `true`: die Übersicht des Vorhabens `activeProjectId` statt einer Session. */
  showProjectOverview: boolean;
  projectView: ProjectView;
  activeImplementationId: string | null;
  /** `true`: die Umsetzung `activeImplementationId` statt Session, Übersicht oder Einstellungen (ADR 048). */
  showImplementation: boolean;
  implementationView: ImplementationViewKind;
  /** Session, Vorhaben, Umsetzung oder Gruppe, deren Name in der Sidebar gerade bearbeitet wird. */
  renaming: RenameTarget | null;
  /** Vorhaben-ID → aufgeklappt; fehlt ein Eintrag, entscheidet die Sidebar nach ihrem Standard. */
  expanded: Record<string, boolean>;
  /** Vorhaben-ID → alle Sessions gezeigt statt nur der zuletzt aktiven; fehlt ein Eintrag, kürzt die Sidebar. */
  showAllSessions: Record<string, boolean>;
  selectSession: (sessionId: string) => void;
  /** Merkt sich die gezeigte Session; anders als `selectSession` bleibt eine offene Seite offen. */
  holdSession: (sessionId: string) => void;
  selectProject: (projectId: string) => void;
  showView: (view: SessionView) => void;
  showProjectView: (view: ProjectView) => void;
  selectImplementation: (implementationId: string) => void;
  showImplementationView: (view: ImplementationViewKind) => void;
  openNewSession: () => void;
  openNewSprint: () => void;
  closeNewSprint: () => void;
  openNewSessionWith: (prefill: NewSessionPrefill) => void;
  closeNewSession: () => void;
  openSettings: () => void;
  openDashboard: () => void;
  closeSettings: () => void;
  setExpanded: (projectId: string, value: boolean) => void;
  setShowAllSessions: (projectId: string, value: boolean) => void;
  startRename: (kind: RenameKind, id: string) => void;
  stopRename: () => void;
}

export const useSessionsStore = create<SessionsState>((set) => ({
  activeSessionId: null,
  activeView: 'chat',
  viewBySession: {},
  showNewSession: false,
  showNewSprint: false,
  newSessionPrefill: null,
  showSettings: false,
  showDashboard: true,
  activeProjectId: null,
  showProjectOverview: false,
  showImplementation: false,
  projectView: 'overview',
  activeImplementationId: null,
  implementationView: 'flow',
  renaming: null,
  expanded: {},
  showAllSessions: {},
  selectSession: (sessionId: string): void => {
    set((state: SessionsState) => ({
      activeSessionId: sessionId,
      activeView: state.viewBySession[sessionId] ?? 'chat',
      showNewSession: false,
      showNewSprint: false,
      showSettings: false,
      showDashboard: false,
      showProjectOverview: false,
      showImplementation: false,
    }));
  },
  holdSession: (sessionId: string): void => {
    set({ activeSessionId: sessionId });
  },
  selectProject: (projectId: string): void => {
    set({
      activeProjectId: projectId,
      showProjectOverview: true,
      showImplementation: false,
      projectView: 'overview',
      showNewSession: false,
      showNewSprint: false,
      showSettings: false,
      showDashboard: false,
    });
  },
  showView: (view: SessionView): void => {
    set((state: SessionsState) => ({
      activeView: view,
      viewBySession:
        state.activeSessionId === null
          ? state.viewBySession
          : { ...state.viewBySession, [state.activeSessionId]: view },
    }));
  },
  showProjectView: (view: ProjectView): void => {
    set({ projectView: view });
  },
  selectImplementation: (implementationId: string): void => {
    set({
      activeImplementationId: implementationId,
      showImplementation: true,
      implementationView: 'flow',
      showProjectOverview: false,
      showSettings: false,
      showDashboard: false,
      showNewSession: false,
      showNewSprint: false,
    });
  },
  showImplementationView: (view: ImplementationViewKind): void => {
    set({ implementationView: view });
  },
  openNewSession: (): void => {
    set({
      showNewSession: true,
      showNewSprint: false,
      newSessionPrefill: null,
      showSettings: false,
      showDashboard: false,
      showProjectOverview: false,
      showImplementation: false,
    });
  },
  openNewSprint: (): void => {
    set({
      showNewSprint: true,
      showNewSession: false,
      showSettings: false,
      showDashboard: false,
      showProjectOverview: false,
      showImplementation: false,
    });
  },
  closeNewSprint: (): void => {
    set({ showNewSprint: false });
  },
  openNewSessionWith: (prefill: NewSessionPrefill): void => {
    set({
      showNewSession: true,
      showNewSprint: false,
      newSessionPrefill: prefill,
      showSettings: false,
      showDashboard: false,
      showProjectOverview: false,
      showImplementation: false,
    });
  },
  closeNewSession: (): void => {
    set({ showNewSession: false, newSessionPrefill: null });
  },
  openSettings: (): void => {
    set({
      showSettings: true,
      showDashboard: false,
      showNewSession: false,
      showNewSprint: false,
      showProjectOverview: false,
      showImplementation: false,
    });
  },
  openDashboard: (): void => {
    set({
      showDashboard: true,
      showSettings: false,
      showNewSession: false,
      showNewSprint: false,
      showProjectOverview: false,
      showImplementation: false,
    });
  },
  closeSettings: (): void => {
    set({ showSettings: false });
  },
  setExpanded: (projectId: string, value: boolean): void => {
    set((state: SessionsState) => ({ expanded: { ...state.expanded, [projectId]: value } }));
  },
  setShowAllSessions: (projectId: string, value: boolean): void => {
    set((state: SessionsState) => ({
      showAllSessions: { ...state.showAllSessions, [projectId]: value },
    }));
  },
  startRename: (kind: RenameKind, id: string): void => {
    set({ renaming: { kind, id } });
  },
  stopRename: (): void => {
    set({ renaming: null });
  },
}));
