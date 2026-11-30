import type { ReactElement } from 'react';
import {
  RETRY_BUTTON,
  RETRY_NOT_DONE,
  RETRY_TITLE,
} from '@/features/implementation/implementationTexts';
import { retryWithClaude } from '@/lib/implementation';
import { useActionError } from '@/lib/useActionError';

interface RetryWithClaudeButtonProps {
  implementationId: string;
  stationId: string;
  /** Klasse des Knopfs; Kartei und Popups haben je ihre. */
  className: string;
  isLocked: boolean;
}

/** „✳ Mit Claude wiederholen“ an einer Endpunkt-Station mit Fehler, Startfehler oder Zugende ohne Meldung
 *  (ADR 083, V7a). Lehnt der Core ab, steht sein Satz unter dem Knopf. */
export function RetryWithClaudeButton({
  implementationId,
  stationId,
  className,
  isLocked,
}: RetryWithClaudeButtonProps): ReactElement {
  const { error, run } = useActionError(stationId);
  return (
    <>
      <button
        type="button"
        className={className}
        title={RETRY_TITLE}
        aria-label={RETRY_BUTTON}
        disabled={isLocked}
        onClick={(): void => {
          run(() => retryWithClaude(implementationId, stationId), RETRY_NOT_DONE);
        }}
      >
        {RETRY_BUTTON}
      </button>
      {error !== null && (
        <p className="station-card__hint station-card__hint--over" role="alert">
          {error}
        </p>
      )}
    </>
  );
}
