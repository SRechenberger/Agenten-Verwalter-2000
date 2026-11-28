import { useState } from 'react';
import type { KeyboardEvent, ReactElement } from 'react';
import { MASTER_WARM_INVALID_TEXT, parseMasterWarmHours } from '@/features/settings/masterWarmText';
import { SettingRow } from '@/features/settings/SettingRow';
import type { SettingsChange } from '@/lib/bindings/SettingsChange';
import './MasterWarmRow.css';

interface MasterWarmRowProps {
  /** Gespeicherte Ruhezeit; `null` = Aus. */
  value: number | null;
  save: (change: SettingsChange) => Promise<boolean>;
}

/** „Master warmhalten bis … Stunden Ruhe“ (ADR 082): 1 bis 24, leer = Aus; gespeichert bei Enter und beim
 *  Verlassen des Felds, Esc nimmt die Eingabe zurück. */
export function MasterWarmRow({ value, save }: MasterWarmRowProps): ReactElement {
  // `null`: Das Feld zeigt den gespeicherten Wert.
  const [draft, setDraft] = useState<string | null>(null);
  const [draftError, setDraftError] = useState<string | null>(null);

  function commit(): void {
    if (draft === null) {
      return;
    }
    const parsed: number | null | undefined = parseMasterWarmHours(draft);
    if (parsed === undefined) {
      setDraftError(MASTER_WARM_INVALID_TEXT);
      return;
    }
    setDraftError(null);
    setDraft(null);
    if (parsed !== value) {
      save({ kind: 'masterWarmHours', value: parsed }).catch(() => undefined);
    }
  }

  function handleKeyDown(event: KeyboardEvent<HTMLInputElement>): void {
    if (event.key === 'Enter') {
      commit();
    } else if (event.key === 'Escape') {
      setDraft(null);
      setDraftError(null);
    }
  }

  return (
    <SettingRow id="masterWarmHours">
      <span className="master-warm-row">
        <input
          type="text"
          inputMode="numeric"
          className="master-warm-row__input"
          aria-label="Master warmhalten bis … Stunden Ruhe"
          aria-invalid={draftError !== null}
          placeholder="Aus"
          value={draft ?? (value === null ? '' : String(value))}
          onChange={(event): void => {
            setDraft(event.target.value);
            setDraftError(null);
          }}
          onBlur={commit}
          onKeyDown={handleKeyDown}
        />
        {draftError !== null && (
          <span className="master-warm-row__error" role="alert">
            {draftError}
          </span>
        )}
      </span>
    </SettingRow>
  );
}
