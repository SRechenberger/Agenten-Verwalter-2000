import { useEffect, useState } from 'react';
import type { ReactElement } from 'react';
import { BehaviorRuleControl } from '@/features/behavior/BehaviorRuleControl';
import { SystemPromptPreview } from '@/features/behavior/SystemPromptDialog';
import {
  guideSummary,
  ruleOf,
  selectionOf,
  withGlobalSelection,
} from '@/features/behavior/behaviorTexts';
import type { RuleKey } from '@/features/behavior/behaviorTexts';
import { GuideDialog } from '@/features/guide/GuideDialog';
import { SettingRow } from '@/features/settings/SettingRow';
import type { SettingId } from '@/features/settings/settingsCatalog';
import { guideTopics } from '@/lib/guide';
import type { GuideTopicView } from '@/lib/bindings/GuideTopicView';
import type { Settings } from '@/lib/bindings/Settings';
import type { SettingsChange } from '@/lib/bindings/SettingsChange';
import { useAppUpdateStore } from '@/stores/appUpdate';

type Save = (change: SettingsChange) => Promise<boolean>;

/** Die Zeilen der Regeln in den Einstellungen und der Regel, die sie setzen. */
export const BEHAVIOR_RULE_ROWS = {
  behaviorStyle: 'style',
  behaviorVault: 'vault',
  behaviorTicket: 'ticket',
  behaviorCommit: 'commit',
  behaviorPush: 'push',
  behaviorLanguage: 'language',
} as const satisfies Partial<Record<SettingId, RuleKey>>;

export type BehaviorRuleRowId = keyof typeof BEHAVIOR_RULE_ROWS;

interface BehaviorRuleRowProps {
  id: BehaviorRuleRowId;
  settings: Settings;
  save: Save;
}

/** Eine Regel auf der globalen Ebene; schreibt `SettingsChange::Behavior` mit allen Regeln. */
export function BehaviorRuleRow({ id, settings, save }: BehaviorRuleRowProps): ReactElement {
  const key: RuleKey = BEHAVIOR_RULE_ROWS[id];
  return (
    <SettingRow id={id}>
      <BehaviorRuleControl
        rule={ruleOf(key)}
        selection={selectionOf(settings.behavior, key)}
        onChange={(selection: string): void => {
          save({
            kind: 'behavior',
            value: withGlobalSelection(settings.behavior, key, selection),
          }).catch(() => undefined);
        }}
      />
    </SettingRow>
  );
}

interface GuideRowProps {
  settings: Settings;
}

/** Zeile „Anleitung“: Version, Zahl der Themen und der Ergänzungen; „Themen ansehen …“ öffnet die Ansicht. */
export function GuideRow({ settings }: GuideRowProps): ReactElement {
  const [topics, setTopics] = useState<GuideTopicView[] | null>(null);
  const [isOpen, setIsOpen] = useState<boolean>(false);
  const version: string = useAppUpdateStore((state) => state.status?.installed) ?? '…';
  const addendumCount: number = Object.values(settings.guideAddenda).filter(
    (text: string) => text.trim() !== '',
  ).length;

  useEffect(() => {
    let isCurrent = true;
    guideTopics()
      .then((loaded: GuideTopicView[]) => {
        if (isCurrent) {
          setTopics(loaded);
        }
      })
      .catch((reason: unknown) => {
        console.error('Anleitung nicht ladbar', reason);
      });
    return (): void => {
      isCurrent = false;
    };
  }, []);

  return (
    <SettingRow id="guide">
      <span className="settings-view__plain">
        {topics === null
          ? '…'
          : guideSummary(version, Math.max(topics.length - 1, 0), addendumCount)}
      </span>
      <button
        type="button"
        className="settings-view__button"
        title="Kern und Themen der Anleitung ansehen und ergänzen"
        aria-label="Themen der Anleitung ansehen"
        onClick={(): void => {
          setIsOpen(true);
        }}
      >
        Themen ansehen …
      </button>
      {isOpen && (
        <GuideDialog
          onClose={(): void => {
            setIsOpen(false);
          }}
        />
      )}
    </SettingRow>
  );
}

/** Zeile „Vorschau“: der Systemprompt einer neuen Session mit den globalen Einstellungen. */
export function SystemPromptPreviewRow(): ReactElement {
  const [isOpen, setIsOpen] = useState<boolean>(false);
  return (
    <SettingRow id="systemPromptPreview">
      <span className="settings-view__plain">
        Was eine neue Session mit diesen Einstellungen bekommt
      </span>
      <button
        type="button"
        className="settings-view__button"
        title="Systemprompt einer neuen Session ansehen"
        aria-label="Systemprompt einer neuen Session ansehen"
        onClick={(): void => {
          setIsOpen(true);
        }}
      >
        Systemprompt ansehen …
      </button>
      {isOpen && (
        <SystemPromptPreview
          onClose={(): void => {
            setIsOpen(false);
          }}
        />
      )}
    </SettingRow>
  );
}

interface BehaviorLevelsRowsProps {
  /** Wechselt zur Kategorie „Agent“, wo die Typen stehen. */
  onOpenAgentTypes: () => void;
}

export function BehaviorAgentTypesRow({ onOpenAgentTypes }: BehaviorLevelsRowsProps): ReactElement {
  return (
    <SettingRow id="behaviorAgentTypes">
      <span className="settings-view__plain">
        Im Typ unter Agent › Typen, Abschnitt „Verhalten“
      </span>
      <button
        type="button"
        className="settings-view__button"
        title="Zu den Agententypen"
        aria-label="Zu den Agententypen"
        onClick={onOpenAgentTypes}
      >
        Typen …
      </button>
    </SettingRow>
  );
}

export function BehaviorProjectSessionRow(): ReactElement {
  return (
    <SettingRow id="behaviorProjectSession">
      <span className="settings-view__plain">
        In der Übersicht des Vorhabens und im Chip „Verhalten“ im Kopf einer Session
      </span>
    </SettingRow>
  );
}
