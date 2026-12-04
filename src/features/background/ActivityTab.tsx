import { useRef } from 'react';
import type { ReactElement } from 'react';
import { ActivityCard } from '@/features/background/ActivityCard';
import { buildPanelRows } from '@/features/background/buildPanelRows';
import type { PanelRow } from '@/features/background/buildPanelRows';
import { splitActivity } from '@/features/background/backgroundItems';
import type { ActivityGroups } from '@/features/background/backgroundItems';
import { VirtualPanelList } from '@/features/background/VirtualPanelList';
import type { BackgroundItem } from '@/lib/bindings/BackgroundItem';
import { useBackgroundStore } from '@/stores/background';
import type { ActivityHighlight } from '@/stores/background';

const ESTIMATED_CARD_HEIGHT = 72;
const NONE_OPEN: readonly string[] = [];

interface ActivityTabProps {
  sessionId: string;
  items: readonly BackgroundItem[];
  now: number;
}

/** Reiter „Aktivität“: Karten, laufende oben, fertige darunter. Die Karten haben verschiedene Höhen (zu- und
 *  aufgeklappt) und werden darum gemessen; nur die sichtbaren stehen im DOM. */
export function ActivityTab({ sessionId, items, now }: ActivityTabProps): ReactElement {
  const listRef = useRef<HTMLDivElement>(null);
  // Im Speicher des Stores, nicht der Komponente: ein Wechsel des Reiters oder der Session lässt die Karten stehen.
  const openIds: readonly string[] = useBackgroundStore(
    (state) => state.open[sessionId] ?? NONE_OPEN,
  );
  const toggleOpen = useBackgroundStore((state) => state.toggleOpen);
  const groups: ActivityGroups = splitActivity(items);
  // Die Wahl ist das Ziel des Sprungs aus dem Chat: die Liste scrollt die Karte ins Bild.
  const targetId: string | null = useBackgroundStore(
    (state) => state.selections[sessionId]?.activity ?? null,
  );
  const highlight: ActivityHighlight | null = useBackgroundStore((state) =>
    state.highlight?.sessionId === sessionId ? state.highlight : null,
  );

  const rows: PanelRow<BackgroundItem>[] = buildPanelRows<BackgroundItem>([
    {
      title: `LÄUFT · ${String(groups.running.length)}`,
      items: groups.running,
      emptyText: groups.running.length === 0 ? 'Nichts läuft.' : null,
      itemKey: (item: BackgroundItem): string => item.id,
    },
    {
      title: 'FERTIG',
      items: groups.finished,
      emptyText: groups.finished.length === 0 ? 'Noch nichts beendet.' : null,
      itemKey: (item: BackgroundItem): string => item.id,
    },
  ]);

  return (
    <div ref={listRef} className="activity-tab">
      <VirtualPanelList
        rows={rows}
        listRef={listRef}
        renderItem={(item: BackgroundItem): ReactElement => (
          <ActivityCard
            sessionId={sessionId}
            item={item}
            now={now}
            isOpen={openIds.includes(item.id)}
            highlight={highlight?.id === item.id ? highlight : null}
            onToggle={(): void => {
              toggleOpen(sessionId, item.id);
            }}
          />
        )}
        estimateItem={(): number => ESTIMATED_CARD_HEIGHT}
        selectedKey={targetId}
        jump={highlight}
      />
    </div>
  );
}
