import type { ReactElement } from 'react';
import { ProviderMark } from '@/components/ProviderMark';
import {
  isOverLimit,
  isProviderFull,
  PROVIDER_SLOTS_TITLE,
  providerSlotsLabel,
  providerSlotsText,
  SLOTS_SETTINGS_LINK,
  SLOTS_TITLE,
  slotCells,
  slotsText,
  type SlotCell,
} from '@/features/queue/queueTexts';
import { useNow } from '@/features/background/useNow';
import { formatResetAt } from '@/features/usage/usageTexts';
import type { AgentQueue } from '@/lib/bindings/AgentQueue';
import type { ProviderSlots } from '@/lib/bindings/ProviderSlots';
import { useAgentQueueStore } from '@/stores/agentQueue';
import { useSessionsStore } from '@/stores/sessions';
import { useSettingsNavStore } from '@/stores/settingsNav';
import './SlotsMeter.css';

interface SlotsMeterProps {
  /** `null`, solange sie nicht gelesen ist: Dann steht nichts da. */
  queue: AgentQueue | null;
  /** Die Warteschlange eines Hosts: sein Name statt „App“ und kein Link, denn die Grenze stellt der Host ein. */
  hostName?: string | null;
  /** Läuft, wenn der Link die Einstellungen öffnet (die Liste im Fuß schließt sich dann). */
  onNavigate?: () => void;
}

/** „Plätze n von m (App)“ mit Füllstand und dem Weg zur Grenze in den Einstellungen (ADR 068); ersetzt
 *  den Zähler je Umsetzung. Bis die Warteschlange gelesen ist, steht nichts da. */
export function SlotsMeter({
  queue,
  hostName = null,
  onNavigate,
}: SlotsMeterProps): ReactElement | null {
  // Die Uhrzeit des Halts sagt „morgen“ oder den Wochentag relativ zu jetzt.
  const now: number = useNow(queue?.quotaUntil !== undefined);
  // Nur die Belegung dieses Geräts, und nur mit mindestens einem Endpunkt (A13): Der Core liefert sonst nichts.
  const providers: readonly ProviderSlots[] = useAgentQueueStore((state) => state.providerSlots);
  if (queue === null) {
    return null;
  }
  return (
    <>
      <span className="slots-meter" title={SLOTS_TITLE}>
        <span className="slots-meter__cells" aria-hidden="true">
          {slotCells(queue).map((cell: SlotCell, index: number) => (
            <i key={index} className={`slots-meter__cell slots-meter__cell--${cell}`} />
          ))}
        </span>
        <span className={isOverLimit(queue) ? 'slots-meter__text--over' : undefined}>
          {slotsText(
            queue,
            hostName,
            queue.quotaUntil === undefined ? null : formatResetAt(queue.quotaUntil, now),
          )}
        </span>
      </span>
      {hostName === null && providers.length > 0 && (
        <span
          className="slots-meter slots-meter__providers"
          title={PROVIDER_SLOTS_TITLE}
          aria-label={providerSlotsLabel(providers)}
        >
          {providers.map((row: ProviderSlots) => (
            <span
              key={row.id}
              className={`slots-meter__provider${isProviderFull(row) ? ' slots-meter__provider--full' : ''}`}
            >
              <ProviderMark provider={row.kind} isMini />
              {providerSlotsText(row)}
            </span>
          ))}
        </span>
      )}
      {hostName === null && (
        <button
          type="button"
          className="slots-meter__link"
          onClick={(): void => {
            useSettingsNavStore.getState().setCategory('agent');
            useSessionsStore.getState().openSettings();
            onNavigate?.();
          }}
        >
          {SLOTS_SETTINGS_LINK}
        </button>
      )}
    </>
  );
}
