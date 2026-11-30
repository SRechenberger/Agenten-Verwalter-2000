import { Fragment, useState } from 'react';
import type { ReactElement } from 'react';
import { useNow } from '@/features/background/useNow';
import { SlotsMeter } from '@/features/queue/SlotsMeter';
import {
  entryRank,
  entrySinceText,
  entryStage,
  FORCE_LABEL,
  FORCE_TITLE,
  HELD_DIVIDER,
  entryWhat,
  ALREADY_SENT_TEXT,
  DISCARD_LABEL,
  DISCARD_TITLE,
  inboxRouteText,
  MESSAGES_NOTHING_WAITING,
  messagesSectionHead,
  tabMessagesLabel,
  TAB_SLOTS_LABEL,
  waitsForText,
  waitingSinceText,
  QUEUE_NOTHING_WAITING,
  QUEUE_ORDER_NOTE,
  WAITING_CHIP_TITLE,
  waitingChipText,
  waitingCount,
  type QueueSection,
} from '@/features/queue/queueTexts';
import { commandErrorText } from '@/lib/errors';
import { forceSession } from '@/lib/agentQueue';
import { discardQueued } from '@/lib/inbox';
import { startStation } from '@/lib/implementation';
import type { ProjectSummary } from '@/lib/bindings/ProjectSummary';
import type { QueueEntry } from '@/lib/bindings/QueueEntry';
import type { WaitingMessage } from '@/lib/bindings/WaitingMessage';
import { useInboxStore } from '@/stores/inbox';
import { useRemoteStore } from '@/stores/remote';
import './QueueChip.css';

/** Ein Wartender eines Sprints (ADR 084) hat kein Vorhaben; die Spalte nennt dann den Sprint. */
const SPRINT_LABEL = 'Sprint';

interface QueueChipProps {
  count: number;
  isOpen: boolean;
  onToggle: () => void;
}

/** Marke „n warten“ im Fuß der Sidebar; der Klick schaltet die Liste um (ADR 068). */
export function QueueChip({ count, isOpen, onToggle }: QueueChipProps): ReactElement {
  return (
    <button
      type="button"
      className="queue-chip__button"
      aria-expanded={isOpen}
      title={WAITING_CHIP_TITLE}
      onClick={onToggle}
    >
      {waitingChipText(count)}
    </button>
  );
}

interface QueueListProps {
  /** Ein Abschnitt je Warteschlange, in dieser Reihenfolge (`queueSections`). */
  sections: readonly QueueSection[];
  /** Für die Spalte „Vorhaben“. */
  projects: readonly ProjectSummary[];
  /** Der Weg zur Grenze verlässt die Liste. */
  onClose: () => void;
  /** Der Reiter beim Öffnen: „Nachrichten“, wenn kein Platz wartet. */
  initialTab?: 'slots' | 'messages';
  /** Meldet den gewählten Reiter, damit das Fenster für „Nachrichten“ breiter werden kann. */
  onTabChange?: (tab: 'slots' | 'messages') => void;
}

/** Inhalt der Liste: je Warteschlange oben die Belegung, darunter die Wartenden in der Reihenfolge ihres Cores
 *  oder der Hinweis. Die Ränge eines Hosts sind seine; die Listen werden nie zusammengeführt. */
export function QueueList({
  sections,
  projects,
  onClose,
  initialTab = 'slots',
  onTabChange,
}: QueueListProps): ReactElement {
  const [tab, setTab] = useState<'slots' | 'messages'>(initialTab);
  const messageCount: number = useInboxStore(
    (state) =>
      state.messages.length +
      Object.values(state.hostMessages).reduce((sum: number, list) => sum + list.length, 0),
  );
  return (
    <>
      <div className="queue-chip__tabs" role="tablist">
        {(['slots', 'messages'] as const).map((id) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={tab === id}
            className="queue-chip__tab"
            onClick={(): void => {
              setTab(id);
              onTabChange?.(id);
            }}
          >
            {id === 'slots' ? TAB_SLOTS_LABEL : tabMessagesLabel(messageCount)}
          </button>
        ))}
      </div>
      {tab === 'slots' ? (
        <SlotsTab sections={sections} projects={projects} onClose={onClose} />
      ) : (
        <MessagesTab sections={sections} projects={projects} />
      )}
    </>
  );
}

/** Reiter „Nachrichten“ (Taiga-Story 218): je Abschnitt (dieses Gerät, je Host) die wartenden Nachrichten mit
 *  Von → An, Betreff, Grund und seit wann. */
function MessagesTab({
  sections,
  projects,
}: {
  sections: readonly QueueSection[];
  projects: readonly ProjectSummary[];
}): ReactElement {
  const now: number = useNow(true);
  // Eine Statuszeile unter den Tabellen: Die Zeile selbst ist nach „Schon gesendet“ schon aus der Liste.
  const [note, setNote] = useState<string>('');
  const own = useInboxStore((state) => state.messages);
  const hostMessages = useInboxStore((state) => state.hostMessages);
  const hosts = useRemoteStore((state) => state.hosts);
  const parts: { key: string; name: string | null; messages: readonly WaitingMessage[] }[] = [
    { key: '', name: null, messages: own },
    ...hosts
      .filter((host) => hostMessages[host.hostId] !== undefined)
      .map((host) => ({
        key: host.hostId,
        name: host.hostName,
        messages: hostMessages[host.hostId] ?? [],
      })),
  ];
  function discard(message: WaitingMessage): void {
    if (message.entrySeq === null) {
      return;
    }
    discardQueued(message.sessionId, message.entrySeq)
      .then((outcome) => {
        setNote(outcome === 'alreadySent' ? ALREADY_SENT_TEXT : '');
      })
      .catch((reason: unknown) => {
        setNote(commandErrorText(reason));
      });
  }

  function force(action: Promise<void>): void {
    action
      .then(() => {
        setNote('');
      })
      .catch((reason: unknown) => {
        setNote(commandErrorText(reason));
      });
  }

  const shown = parts.filter((part) => part.messages.length > 0);
  if (shown.length === 0 || (sections.length === 0 && own.length === 0)) {
    return (
      <>
        <p className="queue-chip__note">{MESSAGES_NOTHING_WAITING}</p>
        {note !== '' && (
          <p className="queue-chip__note" role="status">
            {note}
          </p>
        )}
      </>
    );
  }
  return (
    <>
      {shown.map((part) => (
        <div key={part.key}>
          <div className="queue-chip__head">
            {messagesSectionHead(part.name, part.messages.length)}
          </div>
          <table className="queue-chip__table">
            <thead>
              <tr>
                <th>Von → An</th>
                <th>Betreff</th>
                <th>Grund</th>
                <th>seit</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {part.messages.map((message: WaitingMessage) => (
                <tr key={message.id} title={projects.find((p) => p.id === message.projectId)?.name}>
                  <td>
                    {inboxRouteText(message)}
                    <span className="queue-chip__project">
                      {projects.find((p) => p.id === message.projectId)?.name ?? '–'}
                    </span>
                  </td>
                  <td>{message.subject ?? '–'}</td>
                  <td>
                    <span className="user-message__queued">{waitsForText(message)}</span>
                  </td>
                  <td className="queue-chip__since">{waitingSinceText(message.createdAt, now)}</td>
                  <td>
                    {message.waitsFor === 'projectPaused' && (
                      <button
                        type="button"
                        className="queue-chip__discard"
                        title={FORCE_TITLE}
                        aria-label={FORCE_LABEL}
                        onClick={(): void => {
                          force(forceSession(message.sessionId));
                        }}
                      >
                        {FORCE_LABEL}
                      </button>
                    )}
                    {message.fromUser && message.entrySeq !== null && (
                      <button
                        type="button"
                        className="queue-chip__discard"
                        title={DISCARD_TITLE}
                        onClick={(): void => {
                          discard(message);
                        }}
                      >
                        {DISCARD_LABEL}
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ))}
      {note !== '' && (
        <p className="queue-chip__note" role="status">
          {note}
        </p>
      )}
    </>
  );
}

function SlotsTab({ sections, projects, onClose }: QueueListProps): ReactElement {
  const now: number = useNow(true);
  const [note, setNote] = useState<string>('');

  /** „Jetzt einspielen“ (Taiga 288): eine Station startet wie mit „Jetzt starten“, eine Session spielt ihre
   *  wartenden Nachrichten ein oder setzt fort. */
  function force(entry: QueueEntry): void {
    const action: Promise<void> | null =
      entry.kind === 'station'
        ? entry.implementationId !== null && entry.stationId !== null
          ? startStation(entry.implementationId, entry.stationId)
          : null
        : entry.sessionId === null
          ? null
          : forceSession(entry.sessionId);
    action
      ?.then(() => {
        setNote('');
      })
      .catch((reason: unknown) => {
        setNote(commandErrorText(reason));
      });
  }

  function projectName(projectId: string): string {
    return projects.find((project: ProjectSummary) => project.id === projectId)?.name ?? '–';
  }

  return (
    <>
      {sections.map((section: QueueSection) => (
        <div key={section.hostId ?? ''}>
          <div className="queue-chip__head">
            <SlotsMeter queue={section.queue} hostName={section.hostName} onNavigate={onClose} />
          </div>
          {section.queue.entries.length === 0 ? (
            <p className="queue-chip__note">{QUEUE_NOTHING_WAITING}</p>
          ) : (
            <table className="queue-chip__table">
              <thead>
                <tr>
                  <th>Rang</th>
                  <th>Was</th>
                  <th>Vorhaben</th>
                  <th>Stufe</th>
                  <th>wartet</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {section.queue.entries.map((entry: QueueEntry, index: number) => (
                  <Fragment
                    key={`${entry.kind}:${entry.stationId ?? entry.sessionId ?? entry.title}`}
                  >
                    {entry.priority === 'paused' &&
                      section.queue.entries[index - 1]?.priority !== 'paused' && (
                        <tr className="queue-chip__held-head">
                          <td colSpan={6}>{HELD_DIVIDER}</td>
                        </tr>
                      )}
                    <tr>
                      <td className="queue-chip__rank">{entryRank(entry)}</td>
                      <td>{entryWhat(entry)}</td>
                      <td>
                        {entry.projectId === null ? SPRINT_LABEL : projectName(entry.projectId)}
                      </td>
                      <td>{entryStage(entry)}</td>
                      <td className="queue-chip__since">{entrySinceText(entry, now)}</td>
                      <td>
                        {entry.priority === 'paused' && (
                          <button
                            type="button"
                            className="queue-chip__discard"
                            title={FORCE_TITLE}
                            aria-label={FORCE_LABEL}
                            onClick={(): void => {
                              force(entry);
                            }}
                          >
                            {FORCE_LABEL}
                          </button>
                        )}
                      </td>
                    </tr>
                  </Fragment>
                ))}
              </tbody>
            </table>
          )}
        </div>
      ))}
      {waitingCount(sections) > 0 && <p className="queue-chip__note">{QUEUE_ORDER_NOTE}</p>}
      {note !== '' && (
        <p className="queue-chip__note" role="status">
          {note}
        </p>
      )}
    </>
  );
}
