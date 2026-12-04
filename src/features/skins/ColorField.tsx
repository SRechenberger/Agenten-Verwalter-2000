import { useId } from 'react';
import type { ReactElement } from 'react';
import { useDebouncedDraft } from './useDebouncedDraft';
import './ColorField.css';

interface ColorFieldProps {
  label: string;
  /** `#rrggbb`. */
  value: string;
  /** Hinweis zum Kontrast; `null` = in Ordnung. */
  warning: string | null;
  onCommit: (value: string) => void;
}

/** Ein Farbfeld: der native Farbwähler samt Hex-Text; Ziehen speichert entprellt, Verlassen sofort. */
export function ColorField({ label, value, warning, onCommit }: ColorFieldProps): ReactElement {
  const inputId: string = useId();
  const { draft, change, flush } = useDebouncedDraft<string>(value, onCommit);
  return (
    <div className="color-field">
      <label className="color-field__label" htmlFor={inputId}>
        {label}
      </label>
      <input
        id={inputId}
        type="color"
        className="color-field__input"
        value={draft}
        onChange={(event) => {
          change(event.target.value);
        }}
        onBlur={flush}
      />
      <code className="color-field__hex">{draft}</code>
      {warning !== null && <span className="color-field__warning">{warning}</span>}
    </div>
  );
}
