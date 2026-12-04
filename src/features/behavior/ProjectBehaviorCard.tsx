import { useState } from 'react';
import type { ReactElement } from 'react';
import { BehaviorRuleControl } from '@/features/behavior/BehaviorRuleControl';
import {
  RULES,
  levelLabel,
  projectValue,
  valueLabel,
  withSelection,
} from '@/features/behavior/behaviorTexts';
import type { RuleDef } from '@/features/behavior/behaviorTexts';
import { useProjectLocked } from '@/features/remote/useProjectAccess';
import { projectSetBehavior } from '@/lib/behavior';
import type { Behavior } from '@/lib/bindings/Behavior';
import type { BehaviorOverrides } from '@/lib/bindings/BehaviorOverrides';
import type { ProjectSummary } from '@/lib/bindings/ProjectSummary';
import { commandErrorText } from '@/lib/errors';
import { useSettingsStore } from '@/stores/settings';
import './behaviorLevels.css';

const NO_OVERRIDES: BehaviorOverrides = {};

/** Karte „Verhalten in diesem Vorhaben“ (ADR 092): je Regel „Wie global.“ oder eine Abweichung. Die globalen Regeln
 *  kommen aus den Einstellungen dieses Rechners, deshalb steht die Karte nicht bei einem Vorhaben eines Hosts. */
export function ProjectBehaviorCard({ project }: { project: ProjectSummary }): ReactElement | null {
  const global: Behavior | undefined = useSettingsStore((state) => state.settings?.behavior);
  const isLocked: boolean = useProjectLocked(project.id);
  const [error, setError] = useState<string | null>(null);
  if (global === undefined) {
    return null;
  }
  const own: BehaviorOverrides = project.behavior ?? NO_OVERRIDES;

  function save(next: BehaviorOverrides): void {
    setError(null);
    projectSetBehavior(project.id, next).catch((reason: unknown) => {
      setError(commandErrorText(reason));
    });
  }

  function renderRow(rule: RuleDef, globalValues: Behavior): ReactElement {
    const { selection, level } = projectValue(rule.key, globalValues, own);
    const isOwn: boolean = level === 'project';
    return (
      <div key={rule.key} className="behavior-levels__row">
        <span className="behavior-levels__text">
          <b>{rule.label}</b>
          <span className="behavior-levels__note">
            {isOwn ? 'Weicht in diesem Vorhaben ab.' : 'Wie global.'}
          </span>
        </span>
        <span className="behavior-levels__ctl">
          {isOwn ? (
            <>
              <fieldset className="behavior-levels__fieldset" disabled={isLocked}>
                <BehaviorRuleControl
                  rule={rule}
                  selection={selection}
                  onChange={(next: string): void => {
                    save(withSelection(own, rule.key, next));
                  }}
                />
              </fieldset>
              <button
                type="button"
                className="behavior-levels__link"
                title={`${rule.label}: wieder den globalen Wert nehmen`}
                aria-label={`${rule.label}: zurück auf global`}
                disabled={isLocked}
                onClick={(): void => {
                  save(withSelection(own, rule.key, ''));
                }}
              >
                zurück auf global
              </button>
            </>
          ) : (
            <>
              <span>{valueLabel(rule.key, globalValues)}</span>
              <span className="behavior-levels__origin">{levelLabel(level)}</span>
              <button
                type="button"
                className="behavior-levels__link"
                title={`${rule.label}: in diesem Vorhaben einen eigenen Wert setzen`}
                aria-label={`${rule.label}: abweichen`}
                disabled={isLocked}
                onClick={(): void => {
                  save(withSelection(own, rule.key, selection));
                }}
              >
                abweichen
              </button>
            </>
          )}
        </span>
      </div>
    );
  }

  return (
    <section
      className="project-overview__auto behavior-levels"
      aria-label="Verhalten in diesem Vorhaben"
    >
      <div className="behavior-levels__head">
        <b className="behavior-levels__grow">Verhalten in diesem Vorhaben</b>
        <span className="behavior-levels__note">gilt für alle Sessions des Vorhabens</span>
      </div>
      {RULES.map((rule: RuleDef) => renderRow(rule, global))}
      <p className="project-overview__note">
        Agententyp und Session können weiter abweichen. Laufende Sessions bekommen eine Änderung als
        Hinweis mit der nächsten Nachricht.
      </p>
      {error !== null && <p className="project-overview__error">{error}</p>}
    </section>
  );
}
