import { useEffect, useRef, useState } from 'react';
import type { CSSProperties, ReactElement } from 'react';
import { ClockIcon } from '@/components/ClockIcon';
import { SessionRefsContext } from '@/components/SessionRefsContext';
import { COMPACT_WAIT_MARK, compactPhaseOf } from '@/features/chat/compactTexts';
import { SessionMessage } from '@/features/chat/SessionMessage';
import { useSessionRefs } from '@/features/chat/useSessionRefs';
import { UserMessage } from '@/features/chat/UserMessage';
import {
  foreignWaitingNoticeText,
  queuedHintText,
  RAIL_CLOSE_LABEL,
  RAIL_FOREIGN_GROUP,
  RAIL_HEAD,
  RAIL_LABEL,
  RAIL_OWN_GROUP,
  railMarkLabel,
  SEND_NOW_LABEL,
  SEND_NOW_TITLE,
  waitsForText,
} from '@/features/queue/queueTexts';
import type { QueuedEntry } from '@/features/queue/queueTexts';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { WaitingMessage } from '@/lib/bindings/WaitingMessage';
import { sendQueuedNow } from '@/lib/chat';
import { commandErrorText } from '@/lib/errors';
import { useMessageWait } from '@/stores/agentQueue';
import './QueueRail.css';

const ICON_SIZE = 14;

interface QueueRailProps {
  session: SessionSummary;
  /** Alle Sessions; der Absender einer fremden Nachricht kann fehlen (dann ohne Sprung). */
  sessions: readonly SessionSummary[];
  /** Eigene Nachrichten, die auf einen Platz warten (`queued`, Taiga-Story 190). */
  own: readonly QueuedEntry[];
  /** Nachrichten anderer Sessions an diese Session (Taiga-Story 218). */
  foreign: readonly WaitingMessage[];
  /** Höhe der Überlagerung oben und unten; im schmalen Fenster liegt die Leiste dazwischen. */
  topInset: number;
  bottomInset: number;
}

/** Die rechte Spalte der Chat-Ansicht (Taiga-Story 458): wartende Nachrichten statt im Verlauf. Wartet nichts, steht
 *  nichts da. Im schmalen Fenster (Container `main` bis 900 px) bleibt eine Marke mit Anzahl, die die Leiste als
 *  Überlagerung auf- und zuklappt; der Zustand wird nicht gespeichert. */
export function QueueRail({
  session,
  sessions,
  own,
  foreign,
  topInset,
  bottomInset,
}: QueueRailProps): ReactElement | null {
  const [isOpen, setIsOpen] = useState<boolean>(false);
  const markRef = useRef<HTMLButtonElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const asideRef = useRef<HTMLElement>(null);
  const wasOpenRef = useRef<boolean>(false);
  const refs = useSessionRefs(session, sessions);
  const total: number = own.length + foreign.length;
  const isCompacting: boolean = compactPhaseOf(session) !== null;

  // Kein Eintrag mehr: Die nächste wartende Nachricht beginnt wieder eingeklappt.
  if (total === 0 && isOpen) {
    setIsOpen(false);
  }

  // Aufgeklappt liegt der Fokus auf ×, nach dem Einklappen wieder auf der Marke (fehlt sie, weil nichts mehr wartet,
  // bleibt er, wo er ist). `focusVisible`, weil WebKitGTK nach einem Mausklick sonst keinen Fokusring zeigt.
  useEffect(() => {
    if (isOpen) {
      closeRef.current?.focus({ focusVisible: true });
    } else if (wasOpenRef.current) {
      markRef.current?.focus({ focusVisible: true });
    }
    wasOpenRef.current = isOpen;
  }, [isOpen]);

  // × ist nur im schmalen Fenster gerendert; breit gilt die Überlagerung nicht (`checkVisibility` fehlt WKWebView 13).
  function isCloseRendered(): boolean {
    return (closeRef.current?.getClientRects().length ?? 0) > 0;
  }

  // Capture, damit Esc die Leiste einklappt, bevor die Ansicht die Session pausiert; breit fängt sie nichts ab.
  useEffect(() => {
    if (!isOpen) {
      return undefined;
    }
    function handleKeyDown(event: KeyboardEvent): void {
      if (event.key === 'Escape' && !event.defaultPrevented && isCloseRendered()) {
        event.preventDefault();
        setIsOpen(false);
      }
    }
    window.addEventListener('keydown', handleKeyDown, true);
    return (): void => {
      window.removeEventListener('keydown', handleKeyDown, true);
    };
  }, [isOpen]);

  // Wird die Ansicht breit, während die Überlagerung offen ist, beginnt sie beim nächsten Schmalwerden eingeklappt.
  useEffect(() => {
    const view: HTMLElement | null | undefined = asideRef.current?.parentElement;
    if (!isOpen || view === null || view === undefined) {
      return undefined;
    }
    const observer = new ResizeObserver((): void => {
      if (!isCloseRendered()) {
        setIsOpen(false);
      }
    });
    observer.observe(view);
    return (): void => {
      observer.disconnect();
    };
  }, [isOpen]);

  if (total === 0) {
    return null;
  }
  const insets = {
    '--rail-top': `${String(topInset)}px`,
    '--rail-bottom': `${String(bottomInset)}px`,
  } as CSSProperties;

  return (
    <>
      <button
        ref={markRef}
        type="button"
        className={`queue-rail__mark${isOpen ? ' queue-rail__mark--open' : ''}`}
        style={insets}
        title={railMarkLabel(total)}
        aria-label={railMarkLabel(total)}
        aria-expanded={isOpen}
        onClick={(): void => {
          setIsOpen(!isOpen);
        }}
      >
        <ClockIcon size={ICON_SIZE} />
        {total}
      </button>
      <aside
        ref={asideRef}
        className={`queue-rail${isOpen ? ' queue-rail--open' : ''}`}
        style={insets}
        aria-label={RAIL_LABEL}
      >
        <div className="queue-rail__head">
          <ClockIcon size={ICON_SIZE} />
          <span>{RAIL_HEAD}</span>
          <span className="queue-rail__count">{total}</span>
          <button
            ref={closeRef}
            type="button"
            className="queue-rail__close"
            title={RAIL_CLOSE_LABEL}
            aria-label={RAIL_CLOSE_LABEL}
            onClick={(): void => {
              setIsOpen(false);
            }}
          >
            ×
          </button>
        </div>
        <SessionRefsContext.Provider value={refs}>
          <div className="queue-rail__body">
            {own.length > 0 && (
              <section className="queue-rail__group">
                <h3 className="queue-rail__group-head">{RAIL_OWN_GROUP}</h3>
                {!isCompacting && <OwnHint sessionId={session.id} count={own.length} />}
                {own.map((entry: QueuedEntry) => (
                  <UserMessage
                    key={entry.seq}
                    sessionId={session.id}
                    text={entry.text}
                    attachments={entry.attachments}
                    skill={entry.skill}
                    comments={entry.comments}
                    origin={entry.origin}
                    queued
                    entrySeq={entry.seq}
                    {...(isCompacting ? { waitMark: COMPACT_WAIT_MARK } : {})}
                  />
                ))}
              </section>
            )}
            {foreign.length > 0 && (
              <section className="queue-rail__group">
                <h3 className="queue-rail__group-head">{RAIL_FOREIGN_GROUP}</h3>
                <p className="queue-rail__notice">{foreignWaitingNoticeText(foreign.length)}</p>
                {foreign.map((message: WaitingMessage) => (
                  <SessionMessage
                    key={message.id}
                    sessionId={session.id}
                    text={message.text}
                    sender={{
                      id: message.senderId,
                      number: message.senderNumber,
                      title: message.senderTitle,
                    }}
                    subject={message.subject}
                    canJump={sessions.some(
                      (other: SessionSummary) => other.id === message.senderId,
                    )}
                    waitMark={waitsForText(message)}
                  />
                ))}
              </section>
            )}
          </div>
        </SessionRefsContext.Provider>
      </aside>
    </>
  );
}

interface OwnHintProps {
  sessionId: string;
  count: number;
}

/** Platz aus der Warteschlange und „Jetzt senden“ für die eigenen wartenden Nachrichten (früher `QueuedHint` über
 *  der Eingabe, Taiga-Story 190, Hinweis A). */
function OwnHint({ sessionId, count }: OwnHintProps): ReactElement {
  const [isSending, setIsSending] = useState<boolean>(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const position: number | null = useMessageWait(sessionId);
  const [lead, rest] = splitLead(queuedHintText(count, position));

  function sendNow(): void {
    setIsSending(true);
    setErrorMessage(null);
    sendQueuedNow(sessionId)
      .catch((reason: unknown) => {
        setErrorMessage(commandErrorText(reason));
      })
      .finally(() => {
        setIsSending(false);
      });
  }

  return (
    <div className="queue-rail__hint" role="status">
      <p className="queue-rail__hint-text">
        <strong>{lead}</strong>
        {rest}
      </p>
      <button
        type="button"
        className="queue-rail__send"
        title={SEND_NOW_TITLE}
        disabled={isSending}
        onClick={sendNow}
      >
        {SEND_NOW_LABEL}
      </button>
      {errorMessage !== null && (
        <p className="queue-rail__error" role="alert">
          {errorMessage}
        </p>
      )}
    </div>
  );
}

/** „Deine Nachricht wartet“ fett, der Rest normal, wie im Mockup. */
function splitLead(text: string): [string, string] {
  const cut: number = text.indexOf(' auf ');
  return cut < 0 ? [text, ''] : [text.slice(0, cut), text.slice(cut)];
}
