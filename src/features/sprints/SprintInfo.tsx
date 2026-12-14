import type { ReactElement } from 'react';
import {
  delayOf,
  delayText,
  periodFullText,
  PHASE_LABEL,
  progressLong,
  sprintPhase,
  sprintProgress,
  todayOf,
  type Delay,
} from '@/features/sprints/sprintStatus';
import {
  DELAY_TITLE,
  GOAL_LABEL,
  HAND_STATIONS_LABEL,
  handStationsText,
  parallelText,
} from '@/features/sprints/sprintTexts';
import type { ImplementationView } from '@/lib/bindings/ImplementationView';
import type { Sprint } from '@/lib/bindings/Sprint';
import './SprintInfo.css';

interface SprintInfoProps {
  sprint: Sprint;
  implementation: ImplementationView;
}

/** Kopf der Sprint-Ansicht (Entwurf 3): Ziel, Zeitraum, Verzug (nur Anzeige), „Parallel max.“ und der
 *  Fortschritt „n von m angenommen“. Die Knöpfe stehen in der Leiste darunter. */
export function SprintInfo({ sprint, implementation }: SprintInfoProps): ReactElement {
  const delay: Delay = delayOf(sprint, todayOf(new Date()));
  const delayLabel: string = delayText(delay);
  const period: string = periodFullText(sprint);
  return (
    <div className="sprint-info">
      <span className="sprint-info__goal">
        <b>{GOAL_LABEL}:</b> {sprint.goal}
      </span>
      {period !== '' && <span>{period}</span>}
      {delayLabel !== '' && (
        <span
          className={`sprint-info__delay${delay.kind === 'overdue' ? ' sprint-info__delay--overdue' : ''}`}
          title={DELAY_TITLE}
        >
          {delayLabel}
        </span>
      )}
      <span>Parallel max. {parallelText(sprint.parallelMax)}</span>
      <span>
        {HAND_STATIONS_LABEL}: {handStationsText(sprint.handStations)}
      </span>
      <span>{progressLong(sprintProgress(implementation))}</span>
      <span className="sprint-info__phase">{PHASE_LABEL[sprintPhase(sprint)]}</span>
    </div>
  );
}
