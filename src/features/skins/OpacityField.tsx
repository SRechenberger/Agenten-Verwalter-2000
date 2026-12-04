import { useId } from 'react';
import type { ReactElement } from 'react';
import { useDebouncedDraft } from './useDebouncedDraft';
import './OpacityField.css';

interface OpacityFieldProps {
  label: string;
  value: number;
  max: number;
  onCommit: (value: number) => void;
}

/** Deckkraft in Prozent als Regler von 0 bis `max`; Ziehen speichert entprellt, Loslassen sofort. */
export function OpacityField({ label, value, max, onCommit }: OpacityFieldProps): ReactElement {
  const inputId: string = useId();
  const { draft, change, flush } = useDebouncedDraft<number>(value, onCommit);
  return (
    <div className="opacity-field">
      <label className="opacity-field__label" htmlFor={inputId}>
        {label}
      </label>
      <input
        id={inputId}
        type="range"
        className="opacity-field__input"
        min={0}
        max={max}
        step={1}
        value={draft}
        onChange={(event) => {
          change(Number(event.target.value));
        }}
        onPointerUp={flush}
        onBlur={flush}
      />
      <span className="opacity-field__value">{String(draft)} %</span>
    </div>
  );
}
