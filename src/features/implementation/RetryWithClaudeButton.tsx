import type { ReactElement } from 'react';
import { RETRY_NOT_DONE } from '@/features/implementation/implementationTexts';
import { retryButtonText, retryTitle } from '@/features/implementation/stationProvider';
import type { OperatingMode } from '@/lib/bindings/OperatingMode';
import { retryWithClaude } from '@/lib/implementation';
import { useActionError } from '@/lib/useActionError';

interface RetryWithClaudeButtonProps {
  implementationId: string;
  stationId: string;
  /** Klasse des Knopfs; Kartei und Popups haben je ihre. */
  className: string;
  isLocked: boolean;
  /** Die Wiederholung läuft nach der Betriebsart; der Knopf nennt sie. */
  operatingMode: OperatingMode;
}

/** „✳ Mit Claude wiederholen“ (in Codex „◎ Mit Codex wiederholen“) an einer Endpunkt-Station mit Fehler,
 *  Startfehler oder Zugende ohne Meldung (ADR 083, V7a). Lehnt der Core ab, steht sein Satz unter dem Knopf. */
export function RetryWithClaudeButton({
  implementationId,
  stationId,
  className,
  isLocked,
  operatingMode,
}: RetryWithClaudeButtonProps): ReactElement {
  const { error, run } = useActionError(stationId);
  return (
    <>
      <button
        type="button"
        className={className}
        title={retryTitle(operatingMode)}
        aria-label={retryButtonText(operatingMode)}
        disabled={isLocked}
        onClick={(): void => {
          run(() => retryWithClaude(implementationId, stationId), RETRY_NOT_DONE);
        }}
      >
        {retryButtonText(operatingMode)}
      </button>
      {error !== null && (
        <p className="station-card__hint station-card__hint--over" role="alert">
          {error}
        </p>
      )}
    </>
  );
}
