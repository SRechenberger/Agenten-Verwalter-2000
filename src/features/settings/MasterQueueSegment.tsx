import type { ReactElement } from 'react';
import type { MasterQueue } from '@/lib/bindings/MasterQueue';

interface MasterQueueOption {
  readonly id: MasterQueue;
  readonly label: string;
  /** Der Erklärsatz zum Wert, wie ihn die Nachbarzeilen unter dem Bedienelement führen. */
  readonly explanation: string;
}

const MASTER_QUEUE_OPTIONS: readonly MasterQueueOption[] = [
  {
    id: 'first',
    label: 'Vorrang vor allen',
    explanation: 'Master bekommen den nächsten freien Platz vor allen anderen.',
  },
  {
    id: 'outside',
    label: 'Außerhalb der Warteschlange',
    explanation:
      'Master brauchen keinen Platz. Es laufen bis zu Grenze plus Zahl der Master Agenten.',
  },
] as const;

interface MasterQueueSegmentProps {
  value: MasterQueue;
  onChange: (value: MasterQueue) => void;
}

/** „Master-Sessions“ (ADR 068, Nachtrag): Auswahl mit dem Erklärsatz des gewählten Werts darunter. Stile stehen in
 *  `SettingsView.css` unter `settings-view__segment` und `settings-view__choice-note`. */
export function MasterQueueSegment({ value, onChange }: MasterQueueSegmentProps): ReactElement {
  const chosen: MasterQueueOption | undefined = MASTER_QUEUE_OPTIONS.find(
    (option: MasterQueueOption) => option.id === value,
  );
  return (
    <div className="settings-view__choice">
      <div className="settings-view__segment" role="group" aria-label="Master-Sessions">
        {MASTER_QUEUE_OPTIONS.map((option: MasterQueueOption) => {
          const isPressed: boolean = option.id === value;
          return (
            <button
              key={option.id}
              type="button"
              className={`settings-view__segment-button${isPressed ? ' settings-view__segment-button--pressed' : ''}`}
              aria-pressed={isPressed}
              onClick={(): void => {
                onChange(option.id);
              }}
            >
              {option.label}
            </button>
          );
        })}
      </div>
      {chosen !== undefined && <p className="settings-view__choice-note">{chosen.explanation}</p>}
    </div>
  );
}
