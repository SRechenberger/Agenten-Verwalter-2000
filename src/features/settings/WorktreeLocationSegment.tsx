import type { ReactElement } from 'react';
import type { WorktreeLocation } from '@/lib/bindings/WorktreeLocation';

interface LocationOption {
  readonly id: WorktreeLocation;
  readonly label: string;
}

const LOCATION_OPTIONS: readonly LocationOption[] = [
  { id: 'in_repository', label: 'Im Repository (.worktrees/)' },
  { id: 'beside_repository', label: 'Neben dem Repository (-wt-)' },
] as const;

interface WorktreeLocationSegmentProps {
  value: WorktreeLocation;
  onChange: (location: WorktreeLocation) => void;
}

/** Stile stehen in `SettingsView.css` unter `settings-view__segment`. */
export function WorktreeLocationSegment({
  value,
  onChange,
}: WorktreeLocationSegmentProps): ReactElement {
  return (
    <div className="settings-view__segment" role="group" aria-label="Ablage der Worktrees">
      {LOCATION_OPTIONS.map((option: LocationOption) => {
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
  );
}
