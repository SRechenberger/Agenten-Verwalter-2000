import type { ReactElement } from 'react';
import {
  isMasterAlarming,
  masterStateText,
  PRIORITY_LABEL,
  progressOf,
} from '@/features/sprints/projectStation';
import { MASTER_JUMP_TITLE, PROJECT_JUMP_TITLE } from '@/features/sprints/sprintTexts';
import type { ProjectStation } from '@/lib/bindings/ProjectStation';
import { useSessionsStore } from '@/stores/sessions';
import './ProjectStationSection.css';

interface ProjectStationSectionProps {
  project: ProjectStation;
}

/** „Vorhaben“ der Karte einer Sprint-Station (Entwurf 4): Vorhaben mit Sprung hinein, Repositories, Gruppe,
 *  Priorität, Fortschritt „n von m“ und der Zustand des Masters mit Sprung zu ihm. Bis zum Start legt die Karte
 *  nur fest, was das Vorhaben wird; danach verweist sie auf Vorhaben und Master. Annehmen oder zurückgeben
 *  entscheidet der Sprint-Master. */
export function ProjectStationSection({ project }: ProjectStationSectionProps): ReactElement {
  const selectProject = useSessionsStore((state) => state.selectProject);
  const selectSession = useSessionsStore((state) => state.selectSession);
  const { childProjectId, childMasterSessionId } = project;
  const isStarted: boolean = childProjectId !== null;
  return (
    <section className="project-station" aria-label="Vorhaben">
      <dl className="project-station__facts">
        <dt>Vorhaben</dt>
        <dd>
          {project.name}
          {childProjectId !== null && (
            <button
              type="button"
              className="project-station__jump"
              title={PROJECT_JUMP_TITLE}
              aria-label={`Vorhaben ${project.name} öffnen`}
              onClick={(): void => {
                selectProject(childProjectId);
              }}
            >
              ↗
            </button>
          )}
        </dd>
        <dt>Repositories</dt>
        <dd>{project.repositories.length === 0 ? '–' : project.repositories.join(', ')}</dd>
        <dt>Gruppe</dt>
        <dd>{project.group ?? '–'}</dd>
        <dt>Priorität</dt>
        <dd>{PRIORITY_LABEL[project.priority]}</dd>
        {isStarted && (
          <>
            <dt>Fortschritt</dt>
            <dd>{progressOf(project.progress)}</dd>
            <dt>Master</dt>
            <dd
              className={
                isMasterAlarming(project.masterState) ? 'project-station__alarm' : undefined
              }
            >
              {masterStateText(project.masterState)}
              {childMasterSessionId !== null && (
                <button
                  type="button"
                  className="project-station__jump"
                  title={MASTER_JUMP_TITLE}
                  aria-label="Master-Session des Vorhabens öffnen"
                  onClick={(): void => {
                    selectSession(childMasterSessionId);
                  }}
                >
                  ↗
                </button>
              )}
            </dd>
          </>
        )}
      </dl>
      {isStarted && (
        <p className="project-station__note">
          Annehmen oder zurückgeben entscheidet der Sprint-Master.
        </p>
      )}
    </section>
  );
}
