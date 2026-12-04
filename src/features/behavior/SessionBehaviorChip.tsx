import { useRef, useState } from 'react';
import type { ReactElement } from 'react';
import { Popover } from '@/components/Popover';
import { BehaviorRuleControl } from '@/features/behavior/BehaviorRuleControl';
import { SessionSystemPromptDialog } from '@/features/behavior/SessionSystemPromptDialog';
import {
  RULES,
  chipText,
  levelLabel,
  selectionOf,
  sessionLine,
  valueLabel,
  withSelection,
} from '@/features/behavior/behaviorTexts';
import type { RuleDef } from '@/features/behavior/behaviorTexts';
import { useSessionBehavior } from '@/features/behavior/useSessionBehavior';
import { useProjectLocked } from '@/features/remote/useProjectAccess';
import type { SessionBehavior } from '@/lib/bindings/SessionBehavior';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { commandErrorText } from '@/lib/errors';
import { useSessionBehaviorStore } from '@/stores/sessionBehavior';
import './behaviorLevels.css';

const POPOVER_WIDTH = 430;

/** Chip „Verhalten“ im Kopf der Session mit dem Popover „Verhalten dieser Session“ (ADR 092): wirksamer Wert, Herkunft
 *  und Auswahl der Ebene Session. Der Systemprompt-Dialog öffnet von hier. */
export function SessionBehaviorChip({
  session,
  projectName,
}: {
  session: SessionSummary;
  projectName: string;
}): ReactElement | null {
  const behavior: SessionBehavior | null = useSessionBehavior(session);
  const setSession = useSessionBehaviorStore((state) => state.set);
  const isLocked: boolean = useProjectLocked(session.projectId);
  const [isOpen, setIsOpen] = useState<boolean>(false);
  const [isPromptOpen, setIsPromptOpen] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);
  const chipRef = useRef<HTMLButtonElement>(null);
  if (behavior === null) {
    return null;
  }
  const { effective, overrides } = behavior;

  function change(rule: RuleDef, selection: string): void {
    setError(null);
    setSession(session.id, withSelection(overrides, rule.key, selection)).catch(
      (reason: unknown) => {
        setError(commandErrorText(reason));
      },
    );
  }

  return (
    <div className="behavior-chip">
      <button
        ref={chipRef}
        type="button"
        className={`session-header__background behavior-chip__button${isOpen ? ' session-header__background--active' : ''}`}
        aria-expanded={isOpen}
        aria-haspopup="dialog"
        aria-label="Verhalten dieser Session"
        title="Verhalten dieser Session: Stil und Schalter, woher sie kommen und was sie hier ändern."
        onClick={(): void => {
          setIsOpen(!isOpen);
        }}
      >
        {chipText(effective.value)}
      </button>
      {isOpen && (
        <Popover
          label="Verhalten dieser Session"
          placement="below"
          align="end"
          width={POPOVER_WIDTH}
          onClose={(): void => {
            setIsOpen(false);
          }}
        >
          <div className="behavior-popover behavior-levels">
            <div className="behavior-levels__head">
              <b className="behavior-levels__grow">Verhalten dieser Session</b>
              <button
                type="button"
                className="settings-view__button"
                title="Schließen"
                aria-label="Popover Verhalten dieser Session schließen"
                onClick={(): void => {
                  setIsOpen(false);
                }}
              >
                Schließen
              </button>
            </div>
            <span className="behavior-levels__note">
              {sessionLine(
                behavior.agentType === undefined ? undefined : session.name,
                behavior.agentType,
                projectName,
              )}
            </span>
            {RULES.map((rule: RuleDef) => (
              <div key={rule.key} className="behavior-levels__row">
                <span className="behavior-levels__text">
                  {rule.label}
                  <span className="behavior-levels__note">
                    {valueLabel(rule.key, effective.value)}{' '}
                    <span className="behavior-levels__origin">
                      {levelLabel(effective.sources[rule.key])}
                    </span>
                  </span>
                </span>
                <fieldset className="behavior-levels__fieldset" disabled={isLocked}>
                  <BehaviorRuleControl
                    rule={rule}
                    selection={selectionOf(overrides, rule.key)}
                    canInherit
                    onChange={(selection: string): void => {
                      change(rule, selection);
                    }}
                  />
                </fieldset>
              </div>
            ))}
            {error !== null && <p className="project-overview__error">{error}</p>}
            <div className="behavior-popover__foot">
              <button
                type="button"
                className="settings-view__button"
                title="Zeigt den Systemprompt, mit dem der Agent dieser Session gestartet ist"
                aria-label="Systemprompt dieser Session ansehen"
                onClick={(): void => {
                  setIsOpen(false);
                  setIsPromptOpen(true);
                }}
              >
                Systemprompt ansehen …
              </button>
              <span className="behavior-levels__grow" />
              <span>Änderungen gelten ab der nächsten Nachricht.</span>
            </div>
          </div>
        </Popover>
      )}
      {isPromptOpen && (
        <SessionSystemPromptDialog
          session={session}
          onClose={(): void => {
            setIsPromptOpen(false);
            // Das Popover ist beim Öffnen des Dialogs schon weg, der Dialog findet kein Fokusziel.
            chipRef.current?.focus();
          }}
        />
      )}
    </div>
  );
}
