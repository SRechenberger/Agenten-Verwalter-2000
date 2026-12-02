import { useRef } from 'react';
import type { ReactElement } from 'react';
import { buildPanelRows } from '@/features/background/buildPanelRows';
import type { PanelRow } from '@/features/background/buildPanelRows';
import { pickSelected, splitActivity } from '@/features/background/backgroundItems';
import type { ActivityGroups } from '@/features/background/backgroundItems';
import {
  formatDuration,
  formatTime,
  stateIcon,
  stateLabel,
  stateRightTone,
  stateTone,
} from '@/features/background/backgroundLabels';
import { BackgroundRow } from '@/features/background/BackgroundRow';
import { PanelLayout } from '@/features/background/PanelLayout';
import { ProcessDetail } from '@/features/background/ProcessDetail';
import { SubagentDetail } from '@/features/background/SubagentDetail';
import { VirtualPanelList } from '@/features/background/VirtualPanelList';
import type { BackgroundItem } from '@/lib/bindings/BackgroundItem';
import { useBackgroundStore } from '@/stores/background';

const ESTIMATED_ROW_HEIGHT = 42;
const RUNNING_LABEL = 'läuft';
const EXIT_LABEL_PREFIX = 'Exit ';

interface ActivityTabProps {
  sessionId: string;
  items: readonly BackgroundItem[];
  now: number;
}

/** Reiter „Aktivität“: laufende Einträge oben, fertige darunter, zum gewählten das Detail. */
export function ActivityTab({ sessionId, items, now }: ActivityTabProps): ReactElement {
  const listRef = useRef<HTMLDivElement>(null);
  const groups: ActivityGroups = splitActivity(items);
  const selectedId: string | null = useBackgroundStore(
    (state) => state.selections[sessionId]?.activity ?? null,
  );
  const highlightedId: string | null = useBackgroundStore((state) =>
    state.highlight?.sessionId === sessionId ? state.highlight.id : null,
  );
  const select = useBackgroundStore((state) => state.select);
  const selected: BackgroundItem | null = pickSelected(
    [...groups.running, ...groups.finished],
    selectedId,
  );

  function renderRow(item: BackgroundItem): ReactElement {
    const isSubagent: boolean = item.kind === 'subagent';
    return (
      <BackgroundRow
        icon={stateIcon(item.state)}
        iconTone={stateTone(item.state)}
        title={item.title}
        isMono={!isSubagent}
        subtitle={rowSubtitle(item, now)}
        right={rowRight(item)}
        rightTone={stateRightTone(item.state)}
        indent={8}
        isCurrent={selected !== null && selected.id === item.id}
        isHighlighted={highlightedId === item.id}
        onPick={(): void => {
          select(sessionId, 'activity', item.id);
        }}
      />
    );
  }

  const rows: PanelRow<BackgroundItem>[] = buildPanelRows<BackgroundItem>([
    {
      title: 'LÄUFT',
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

  const list: ReactElement = (
    <VirtualPanelList
      rows={rows}
      listRef={listRef}
      renderItem={renderRow}
      estimateItem={(): number => ESTIMATED_ROW_HEIGHT}
      selectedKey={selected === null ? null : selected.id}
    />
  );

  function renderDetail(): ReactElement | null {
    if (selected === null) {
      return null;
    }
    return selected.kind === 'subagent' ? (
      <SubagentDetail key={selected.id} sessionId={sessionId} item={selected} now={now} />
    ) : (
      <ProcessDetail key={selected.id} sessionId={sessionId} item={selected} now={now} />
    );
  }

  return <PanelLayout listRef={listRef} list={list} detail={renderDetail()} />;
}

/** Unterzeile: Subagent `<Typ> · n Aufrufe · <Dauer>`; laufender Prozess `<Adresse> · seit <Laufzeit>`, sonst `<Uhrzeit> · <Dauer>`. */
function rowSubtitle(item: BackgroundItem, now: number): string {
  const duration: string = formatDuration((item.endedAt ?? now) - item.startedAt);
  if (item.kind === 'subagent') {
    return `${item.subagentType ?? 'Agent'} · ${String(item.toolUses)} Aufrufe · ${duration}`;
  }
  if (item.state === 'running') {
    const since = `seit ${duration}`;
    return item.url === null ? since : `${item.url} · ${since}`;
  }
  return item.endedAt === null
    ? formatTime(item.startedAt)
    : `${formatTime(item.startedAt)} · ${duration}`;
}

function rowRight(item: BackgroundItem): string {
  if (item.state === 'running') {
    return RUNNING_LABEL;
  }
  if (item.kind !== 'subagent' && item.exitCode !== null && item.exitCode !== 0) {
    return `${EXIT_LABEL_PREFIX}${String(item.exitCode)}`;
  }
  return item.state === 'completed' ? '' : stateLabel(item.state);
}
