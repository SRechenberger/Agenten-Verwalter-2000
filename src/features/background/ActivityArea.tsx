import type { ReactElement } from 'react';
import { splitActivity } from '@/features/background/backgroundItems';
import type { ActivityGroups } from '@/features/background/backgroundItems';
import { ActivityTab } from '@/features/background/ActivityTab';
import { ScratchpadTab } from '@/features/background/ScratchpadTab';
import { useNow } from '@/features/background/useNow';
import { SideTab } from '@/features/side/SideTab';
import { useSideQuestions } from '@/features/side/useSideQuestions';
import type { BackgroundItem } from '@/lib/bindings/BackgroundItem';
import type { SessionBackground } from '@/lib/bindings/SessionBackground';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { setActivityOpen } from '@/lib/activityArea';
import type { ReaderPlacement } from '@/lib/bindings/ReaderPlacement';
import { BACKGROUND_TABS, useBackgroundStore } from '@/stores/background';
import type { BackgroundTab } from '@/stores/background';
import './ActivityArea.css';

const TAB_LABEL: Record<BackgroundTab, string> = {
  activity: 'Aktivität',
  scratchpad: 'Scratchpad',
  side: 'Nebenfragen',
};

const NO_ITEMS: readonly BackgroundItem[] = [];

interface ActivityAreaProps {
  /** Rechts neben dem Chat (Breite) oder darunter (Höhe). */
  placement: ReaderPlacement;
  /** Gezogene Breite bzw. Höhe in Pixeln. */
  size: number;
  session: SessionSummary;
  background: SessionBackground | null;
  /** Fehler beim Laden der Einträge; `null` ohne. */
  error: string | null;
}

export function ActivityArea({
  placement,
  size,
  session,
  background,
  error,
}: ActivityAreaProps): ReactElement {
  const tab: BackgroundTab = useBackgroundStore((state) => state.tab);
  const showTab = useBackgroundStore((state) => state.showTab);
  const sideQuestions = useSideQuestions(session.id);

  const items: readonly BackgroundItem[] = background === null ? NO_ITEMS : background.items;
  const now: number = useNow(items.some((item: BackgroundItem) => item.state === 'running'));

  function countFor(target: BackgroundTab): number | null {
    if (target === 'activity') {
      const groups: ActivityGroups = splitActivity(items);
      return groups.running.length + groups.finished.length;
    }
    if (target === 'side') {
      return sideQuestions.questions.length;
    }
    // Die Zahl der Dateien kennt nur der geöffnete Reiter.
    return null;
  }

  function renderTab(): ReactElement {
    switch (tab) {
      case 'activity':
        return <ActivityTab sessionId={session.id} items={items} now={now} />;
      case 'scratchpad':
        return <ScratchpadTab session={session} />;
      case 'side':
        return <SideTab session={session} />;
    }
  }

  return (
    <aside
      className={`activity-area activity-area--${placement}`}
      aria-label="Aktivität der Session"
      style={placement === 'bottom' ? { height: size } : { width: size }}
    >
      <div className="activity-area__head">
        <div className="activity-area__tabs" role="tablist" aria-label="Aktivität">
          {BACKGROUND_TABS.map((target: BackgroundTab) => {
            const count: number | null = countFor(target);
            return (
              <button
                key={target}
                type="button"
                className={`activity-area__tab${target === tab ? ' activity-area__tab--active' : ''}`}
                role="tab"
                aria-selected={target === tab}
                onClick={(): void => {
                  showTab(target);
                }}
              >
                {TAB_LABEL[target]}
                {count !== null && count > 0 && (
                  <span className="activity-area__tab-count">{String(count)}</span>
                )}
              </button>
            );
          })}
        </div>
        <button
          type="button"
          className="activity-area__close"
          aria-label="Aktivität ausblenden"
          title="Aktivität ausblenden"
          onClick={(): void => {
            setActivityOpen(false);
          }}
        >
          <svg
            width="13"
            height="13"
            viewBox="0 0 14 14"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
            aria-hidden="true"
          >
            <path d="M3.5 3.5l7 7M10.5 3.5l-7 7" />
          </svg>
        </button>
      </div>
      {error !== null && (
        <p className="activity-area__error" role="alert">
          {error}
        </p>
      )}
      {renderTab()}
    </aside>
  );
}
