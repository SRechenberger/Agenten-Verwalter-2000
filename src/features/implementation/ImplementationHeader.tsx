import { showsStatusChip } from '@/features/sprints/projectStation';
import type { ReactElement } from 'react';
import { StatusIcon } from '@/components/StatusIcon';
import { formatCount } from '@/features/changes/changesScope';
import { activeLaneCount } from '@/features/implementation/implementationOrder';
import {
  implementationTitle,
  lanesActiveText,
  VIEW_LABEL,
} from '@/features/implementation/implementationTexts';
import { MasterPicker } from '@/features/implementation/MasterPicker';
import { SwitchProviderDialog } from '@/features/implementation/SwitchProviderDialog';
import { implementationIcon } from '@/features/implementation/stationLive';
import { PencilIcon } from '@/features/notes/PencilIcon';
import { useNotePlacement } from '@/features/notes/useNotePlacement';
import { stateLabel } from '@/features/implementation/stationState';
import { RemoteGiveBack, RemoteHostBadge } from '@/features/remote/RemoteHeaderTools';
import type { ImplementationView } from '@/lib/bindings/ImplementationView';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { Sprint } from '@/lib/bindings/Sprint';
import type { ActionError } from '@/lib/useActionError';
import { IMPLEMENTATION_VIEWS, type ImplementationViewKind } from '@/stores/sessions';
import '@/app/SessionHeader.css';
import './ImplementationBar.css';

interface ImplementationHeaderProps {
  implementation: ImplementationView;
  /** Die Umsetzung gehört diesem Sprint (ADR 084): Kopf „Sprint › Name“, ohne Wechsel des Masters. */
  sprint?: Sprint | undefined;
  projectName: string;
  activeView: ImplementationViewKind;
  /** Ohne Repository gibt es keine Changes und keinen Reiter dafür. */
  hasChanges: boolean;
  /** Dateien unter „Alle“; `null`, solange die Changes nicht gelesen sind. */
  changesCount: number | null;
  /** Artefakte aus Sessions der Umsetzung; „Artefakte“ erscheint erst ab dem ersten. */
  artifactCount: number;
  onShowView: (view: ImplementationViewKind) => void;
  onOpenProject: () => void;
  /** Laufende Terminals des Vorhabens. */
  terminalCount: number;
  isTerminalOpen: boolean;
  /** Ohne Funktion kein Knopf `>_`: Die Sprint-Ansicht hat kein Dock. */
  onToggleTerminal?: (() => void) | undefined;
  /** Alle Sessions; „Master“ wählt unter denen des Vorhabens. */
  sessions: readonly SessionSummary[];
  /** Alle Umsetzungen; „Master“ sperrt Sessions, die schon eine unfertige führen. */
  implementations: readonly ImplementationView[];
  /** Gesperrt, solange ein anderes Gerät das Vorhaben steuert oder der Host fehlt. */
  isLocked: boolean;
  run: ActionError['run'];
}

/** Kopfzeile „<Vorhaben> › Umsetzung <Name>“ mit den Reitern „Ablauf · Changes · Artefakte“ und dem
 *  Fortschritt. */
export function ImplementationHeader({
  implementation,
  sprint,
  projectName,
  activeView,
  hasChanges,
  changesCount,
  artifactCount,
  onShowView,
  onOpenProject,
  terminalCount,
  isTerminalOpen,
  onToggleTerminal,
  sessions,
  implementations,
  isLocked,
  run,
}: ImplementationHeaderProps): ReactElement {
  // Die Umsetzung eines Sprints hat kein Vorhaben und damit keine Notiz.
  const notePlacement = useNotePlacement(sprint === undefined ? implementation.projectId : null);
  const views: readonly ImplementationViewKind[] = IMPLEMENTATION_VIEWS.filter(
    (view: ImplementationViewKind) =>
      view === 'flow' ||
      (view === 'changes' && hasChanges) ||
      (view === 'artifacts' && artifactCount > 0) ||
      (view === 'note' && notePlacement === 'tab'),
  );
  const activeLanes: number = activeLaneCount(implementation);
  return (
    <header className="session-header">
      <div className="session-header__title">
        {sprint === undefined ? (
          <button
            type="button"
            className="session-header__project"
            title="Übersicht des Vorhabens öffnen"
            onClick={onOpenProject}
          >
            {projectName}
          </button>
        ) : (
          <button
            type="button"
            className="session-header__project"
            title="Öffnet die Session des Sprint-Masters"
            onClick={onOpenProject}
          >
            Sprint
          </button>
        )}
        <svg
          className="session-header__crumb"
          width="11"
          height="11"
          viewBox="0 0 12 12"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
        >
          <path d="M4.5 2.5 8 6l-3.5 3.5" />
        </svg>
        <h1 className="session-header__name">
          {sprint === undefined ? implementationTitle(implementation) : sprint.title}
        </h1>
        {/* Der Zustand des Sprints steht rechts in der Sprint-Ansicht; der Chip der Umsetzung sagt dort „läuft“ auch im Abbruch. */}
        {showsStatusChip(sprint !== undefined) && (
          <span
            className={`session-header__status session-header__status--${implementationIcon(implementation).tint ?? implementationIcon(implementation).status}`}
          >
            <StatusIcon {...implementationIcon(implementation)} size={10} shape="square" />
            <span>{stateLabel(implementation.urgency)}</span>
          </span>
        )}
        {activeLanes >= 2 && (
          <span className="implementation-bar__lanes">{lanesActiveText(activeLanes)}</span>
        )}
      </div>
      <div className="session-header__tabs" role="tablist" aria-label="Ansicht">
        {views.map((view: ImplementationViewKind) => (
          <button
            key={view}
            type="button"
            className={`session-header__tab${view === activeView ? ' session-header__tab--active' : ''}`}
            role="tab"
            aria-selected={view === activeView}
            onClick={(): void => {
              onShowView(view);
            }}
          >
            {view === 'note' && <PencilIcon />}
            {VIEW_LABEL[view]}
            {view === 'changes' && changesCount !== null && changesCount > 0 && (
              <span className="session-header__tab-count">{formatCount(changesCount)}</span>
            )}
            {view === 'artifacts' && (
              <span className="session-header__tab-count">{formatCount(artifactCount)}</span>
            )}
          </button>
        ))}
      </div>
      <div className="session-header__tools">
        {sprint === undefined && (
          <MasterPicker
            implementation={implementation}
            implementations={implementations}
            sessions={sessions}
            isLocked={isLocked}
            run={run}
          />
        )}
        {implementation.finishedAt === null && implementation.cancelledAt === null && (
          <SwitchProviderDialog implementation={implementation} isLocked={isLocked} />
        )}
        {implementation.projectId !== null && (
          <RemoteHostBadge projectId={implementation.projectId} />
        )}
        {onToggleTerminal !== undefined && (
          <button
            type="button"
            className={`session-header__background${isTerminalOpen ? ' session-header__background--active' : ''}`}
            aria-pressed={isTerminalOpen}
            aria-label="Terminal ein-/ausblenden"
            title="Terminal ein-/ausblenden (Strg+Ö)"
            onClick={onToggleTerminal}
          >
            <span className="session-header__mono">&gt;_</span>
            {terminalCount > 0 && (
              <span className="session-header__background-count">{String(terminalCount)}</span>
            )}
          </button>
        )}
        {implementation.projectId !== null && (
          <RemoteGiveBack projectId={implementation.projectId} />
        )}
      </div>
    </header>
  );
}
