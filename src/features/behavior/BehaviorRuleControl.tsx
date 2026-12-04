import type { ReactElement } from 'react';
import { Switch } from '@/components/Switch';
import { INHERIT_LABEL } from '@/features/behavior/behaviorTexts';
import type { RuleDef, RuleOption } from '@/features/behavior/behaviorTexts';
import './BehaviorRuleControl.css';

interface BehaviorRuleControlProps {
  rule: RuleDef;
  /** Der Wert als Text; `''` = erbt (nur mit `canInherit`). */
  selection: string;
  /** Eine Auswahl mit „erben“ statt Schalter und Segment (Typ, Vorhaben, Session). */
  canInherit?: boolean;
  onChange: (selection: string) => void;
}

/** Bedienelement einer Regel: Schalter, Segment (Stil) oder Auswahl; mit `canInherit` immer eine Auswahl „erben“ oder Wert.
 *  Die Stile des Segments stehen in `SettingsView.css` unter `settings-view__segment`. */
export function BehaviorRuleControl({
  rule,
  selection,
  canInherit = false,
  onChange,
}: BehaviorRuleControlProps): ReactElement {
  if (!canInherit && rule.isSwitch) {
    return (
      <Switch
        checked={selection === 'true'}
        label={rule.label}
        onChange={(checked: boolean): void => {
          onChange(String(checked));
        }}
      />
    );
  }
  if (!canInherit && rule.key === 'style') {
    return (
      <div className="settings-view__segment" role="group" aria-label={rule.label}>
        {rule.options.map((option: RuleOption) => {
          const isPressed: boolean = option.value === selection;
          return (
            <button
              key={option.value}
              type="button"
              className={`settings-view__segment-button${isPressed ? ' settings-view__segment-button--pressed' : ''}`}
              aria-pressed={isPressed}
              title={`${rule.label}: ${option.label}`}
              aria-label={`${rule.label}: ${option.label}`}
              onClick={(): void => {
                onChange(option.value);
              }}
            >
              {option.label}
            </button>
          );
        })}
      </div>
    );
  }
  return (
    <select
      className="behavior-rule-control__select"
      value={selection}
      aria-label={rule.label}
      onChange={(event): void => {
        onChange(event.target.value);
      }}
    >
      {canInherit && <option value="">{INHERIT_LABEL}</option>}
      {rule.options.map((option: RuleOption) => (
        <option key={option.value} value={option.value}>
          {option.label}
        </option>
      ))}
    </select>
  );
}
