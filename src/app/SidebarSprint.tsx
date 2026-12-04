import type { ReactElement } from 'react';
import { DELAY_TITLE, PROGRESS_TITLE } from '@/features/sprints/sprintTexts';
import {
  delayOf,
  delayText,
  periodText,
  PHASE_LABEL,
  progressShort,
  sprintPhase,
  sprintProgress,
  todayOf,
  type Delay,
} from '@/features/sprints/sprintStatus';
import type { ImplementationView } from '@/lib/bindings/ImplementationView';
import type { Sprint } from '@/lib/bindings/Sprint';
import './SidebarSprint.css';

interface SidebarSprintProps {
  sprint: Sprint;
  /** Die Umsetzung des Sprints (sein Plan); `null`, solange der Planer keine angelegt hat. */
  implementation: ImplementationView | null;
  isActive: boolean;
  /** Ob der Master unter der Zeile steht; nur mit `onToggle` zu sehen. */
  isExpanded: boolean;
  /** Der Chevron eines abgeschlossenen oder abgebrochenen Sprints (Taiga 366); ohne ihn kein Chevron. */
  onToggle?: (() => void) | undefined;
  onOpen: () => void;
}

/** Die Zeile eines Sprints in der Leiste (Entwurf 1, L-A): Name, darunter Zeitraum und Verzug, rechts der
 *  Fortschritt „angenommene/alle Sprint-Stationen“. Die Vorhaben und der Sprint-Master stehen darunter. */
export function SidebarSprint({
  sprint,
  implementation,
  isActive,
  isExpanded,
  onToggle,
  onOpen,
}: SidebarSprintProps): ReactElement {
  const delay: Delay = delayOf(sprint, todayOf(new Date()));
  const delayLabel: string = delayText(delay);
  const progress: string = progressShort(sprintProgress(implementation));
  const meta: string = [periodText(sprint), sprint.goal === '' ? '' : sprint.goal]
    .filter((part: string) => part !== '')
    .join(' · ');
  const phase = sprintPhase(sprint);
  const button = (
    <button
      type="button"
      className={`sidebar-sprint${isActive ? ' sidebar-sprint--active' : ''}`}
      aria-current={isActive ? 'page' : undefined}
      title={sprint.goal === '' ? sprint.title : `${sprint.title} — ${sprint.goal}`}
      onClick={onOpen}
    >
      <span className="sidebar-sprint__mark" aria-hidden="true">
        ◆
      </span>
      <span className="sidebar-sprint__text">
        <span className="sidebar-sprint__heading">
          <span className="sidebar-sprint__name">{sprint.title}</span>
          {phase !== 'running' && phase !== 'planning' && (
            <span
              className="sidebar-sprint__phase"
              {...(phase === 'paused'
                ? { role: 'img', title: PHASE_LABEL[phase], 'aria-label': PHASE_LABEL[phase] }
                : {})}
            >
              {phase === 'paused' ? '⏸' : PHASE_LABEL[phase]}
            </span>
          )}
          {delayLabel !== '' && (
            <span
              className={`sidebar-sprint__delay${delay.kind === 'overdue' ? ' sidebar-sprint__delay--overdue' : ''}`}
              title={DELAY_TITLE}
            >
              {delayLabel}
            </span>
          )}
        </span>
        <span className="sidebar-sprint__meta">{meta === '' ? PHASE_LABEL[phase] : meta}</span>
      </span>
      {progress !== '' && (
        <span className="sidebar-sprint__progress" title={PROGRESS_TITLE}>
          {progress}
        </span>
      )}
    </button>
  );
  if (onToggle === undefined) {
    return button;
  }
  return (
    <div className="sidebar-sprint-row">
      <button
        type="button"
        className="sidebar-sprint__chevron"
        aria-expanded={isExpanded}
        aria-label={`Master von ${sprint.title} ${isExpanded ? 'einklappen' : 'aufklappen'}`}
        title={isExpanded ? 'Master einklappen' : 'Master aufklappen'}
        onClick={onToggle}
      >
        <svg
          className={`sidebar-sprint__chevron-icon${isExpanded ? ' sidebar-sprint__chevron-icon--open' : ''}`}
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
      </button>
      {button}
    </div>
  );
}
