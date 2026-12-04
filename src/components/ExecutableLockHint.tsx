import type { ReactElement } from 'react';
import './ExecutableLockHint.css';

/** Der Grund, warum „Mit Standardprogramm öffnen“ gesperrt ist (ADR 091). */
export const EXECUTABLE_LOCK_TEXT =
  'Standardprogramm gesperrt: Dieser Dateityp könnte ein Programm starten.';

interface ExecutableLockHintProps {
  /** Wird vom gesperrten Knopf per `aria-describedby` genannt. */
  id: string;
}

/** Die Zeile unter dem Kopf einer Datei, deren Standardprogramm gesperrt ist: sagt, warum. */
export function ExecutableLockHint({ id }: ExecutableLockHintProps): ReactElement {
  return (
    <span id={id} className="executable-lock-hint">
      <span aria-hidden="true">⚠</span>
      {EXECUTABLE_LOCK_TEXT}
    </span>
  );
}
