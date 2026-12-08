import { useState } from 'react';
import type { KeyboardEvent, ReactElement } from 'react';
import { SettingRow } from '@/features/settings/SettingRow';
import type { SettingId } from '@/features/settings/settingsCatalog';
import {
  parseWorktreeNumber,
  worktreeNumberInvalidText,
  type WorktreeNumberField,
} from '@/features/settings/worktreeNumberText';
import type { SettingsChange } from '@/lib/bindings/SettingsChange';
import './MasterWarmRow.css';

const ROWS: Record<WorktreeNumberField, { id: SettingId; label: string; unit: string }> = {
  worktreeMinNeedGb: { id: 'worktreeMinNeed', label: 'Mindestbedarf in GB', unit: 'GB' },
  worktreeWarnBelowGb: { id: 'worktreeWarnBelow', label: 'Warnschwelle in GB', unit: 'GB' },
  worktreeCheckMinutes: { id: 'worktreeCheckMinutes', label: 'Prüftakt in Minuten', unit: 'min' },
};

interface WorktreeNumberRowProps {
  field: WorktreeNumberField;
  /** Gespeicherter Wert. */
  value: number;
  save: (change: SettingsChange) => Promise<boolean>;
}

/** Eine der drei Zahlen unter „Worktrees“ (ADR 093): ganze Zahl in den Grenzen des Vertrags; gespeichert bei Enter und
 *  beim Verlassen des Felds, Esc nimmt die Eingabe zurück. */
export function WorktreeNumberRow({ field, value, save }: WorktreeNumberRowProps): ReactElement {
  const { id, label, unit } = ROWS[field];
  const [draft, setDraft] = useState<string | null>(null);
  const [draftError, setDraftError] = useState<string | null>(null);

  function commit(): void {
    if (draft === null) {
      return;
    }
    const parsed: number | undefined = parseWorktreeNumber(field, draft);
    if (parsed === undefined) {
      setDraftError(worktreeNumberInvalidText(field));
      return;
    }
    setDraftError(null);
    setDraft(null);
    if (parsed !== value) {
      save({ kind: field, value: parsed }).catch(() => undefined);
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
    <SettingRow id={id}>
      <span className="master-warm-row">
        <span>
          <input
            type="text"
            inputMode="numeric"
            className="master-warm-row__input"
            aria-label={label}
            aria-invalid={draftError !== null}
            value={draft ?? String(value)}
            onChange={(event): void => {
              setDraft(event.target.value);
              setDraftError(null);
            }}
            onBlur={commit}
            onKeyDown={handleKeyDown}
          />{' '}
          {unit}
        </span>
        {draftError !== null && (
          <span className="master-warm-row__error" role="alert">
            {draftError}
          </span>
        )}
      </span>
    </SettingRow>
  );
}
