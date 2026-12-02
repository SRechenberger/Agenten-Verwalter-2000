import { useId, useState } from 'react';
import type { KeyboardEvent, ReactElement } from 'react';
import './CommitField.css';

interface CommitFieldProps {
  label: string;
  value: string;
  /** Der Fehlersatz, wenn `raw` nicht gespeichert werden darf; `null` = in Ordnung. */
  validate: (raw: string) => string | null;
  /** Speichert; liefert den Fehlersatz des Kerns oder `null`. */
  onCommit: (raw: string) => Promise<string | null>;
}

/**
 * Ein Textfeld, das beim Verlassen speichert (Enter auch). Zu lange oder leere Eingaben werden in
 * der Oberfläche abgewiesen, der Satz des Kerns erscheint unter dem Feld; der eingetippte Text
 * bleibt in beiden Fällen stehen.
 */
export function CommitField({ label, value, validate, onCommit }: CommitFieldProps): ReactElement {
  const inputId: string = useId();
  const errorId: string = useId();
  const [draft, setDraft] = useState<string>(value);
  const [seenValue, setSeenValue] = useState<string>(value);
  const [error, setError] = useState<string | null>(null);

  // Ein neuer Wert von außen (Speichern, Import) ersetzt den Entwurf.
  if (seenValue !== value) {
    setSeenValue(value);
    setDraft(value);
  }

  function commit(): void {
    if (draft === value) {
      setError(null);
      return;
    }
    const problem: string | null = validate(draft);
    if (problem !== null) {
      setError(problem);
      return;
    }
    onCommit(draft)
      .then(setError)
      .catch(() => undefined);
  }

  function handleKeyDown(event: KeyboardEvent<HTMLInputElement>): void {
    if (event.key === 'Enter') {
      event.currentTarget.blur();
    }
  }

  return (
    <div className="commit-field">
      <label className="commit-field__label" htmlFor={inputId}>
        {label}
      </label>
      <input
        id={inputId}
        type="text"
        className="commit-field__input"
        value={draft}
        aria-invalid={error !== null}
        aria-describedby={error === null ? undefined : errorId}
        onChange={(event) => {
          setDraft(event.target.value);
        }}
        onBlur={commit}
        onKeyDown={handleKeyDown}
      />
      {error !== null && (
        <p id={errorId} className="commit-field__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
