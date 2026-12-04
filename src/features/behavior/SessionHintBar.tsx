import type { ReactElement } from 'react';
import { hintSummary, locksChanged, ruleChanges } from '@/features/behavior/behaviorTexts';
import { useSessionBehavior } from '@/features/behavior/useSessionBehavior';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { useSessionBehaviorStore } from '@/stores/sessionBehavior';
import './behaviorLevels.css';

/** Leiste über der Eingabe, solange der Verwalter dem Agenten eine Änderung der Regeln mit der nächsten Nachricht
 *  nachreicht (`pendingHint`). „Rückgängig“ setzt die Ebene Session auf den Stand vor der Änderung zurück. */
export function SessionHintBar({ session }: { session: SessionSummary }): ReactElement | null {
  const behavior = useSessionBehavior(session);
  const before = useSessionBehaviorStore((state) => state.before[session.id]);
  const setSession = useSessionBehaviorStore((state) => state.set);
  if (behavior?.pendingHint === undefined || behavior.knownRules === undefined) {
    return null;
  }
  return (
    <div className="behavior-hint-bar" role="status">
      <span className="behavior-hint-bar__text">
        {'Geändert für diese Session: '}
        <b title={hintSummary(behavior.pendingHint)}>
          {ruleChanges(behavior.knownRules, behavior.effective.value)}
        </b>
        {locksChanged(behavior.knownRules, behavior.effective.value)
          ? '. Der Agent startet mit deiner nächsten Nachricht neu und bekommt die neuen Regeln beim Start.'
          : '. Geht als Hinweis mit deiner nächsten Nachricht an den Agenten.'}
      </span>
      {before !== undefined && (
        <button
          type="button"
          className="behavior-levels__link"
          title="Setzt die Regeln dieser Session auf den Stand vor der Änderung"
          aria-label="Änderung der Regeln rückgängig machen"
          onClick={(): void => {
            setSession(session.id, before, true).catch((reason: unknown) => {
              console.error('Rückgängig scheiterte', reason);
            });
          }}
        >
          Rückgängig
        </button>
      )}
    </div>
  );
}
