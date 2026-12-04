import { useEffect, useRef } from 'react';
import type { ReactElement } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import {
  cardClock,
  cardCommand,
  cardKind,
  cardKindLabel,
  cardMeta,
  cardPurpose,
  cardResult,
  cardRun,
  cardTone,
  stepClock,
  tickerSteps,
} from '@/features/background/activityTexts';
import { mentionInChat } from '@/features/background/mention';
import { OutputPane } from '@/features/background/OutputPane';
import { useCopyFeedback } from '@/features/background/useCopyFeedback';
import { useItemOutput } from '@/features/background/useItemOutput';
import { useSessionLocked } from '@/features/remote/useProjectAccess';
import { RunMeter } from '@/features/runs/RunMeter';
import type { RunView } from '@/features/runs/runTexts';
import { stopBackgroundItem } from '@/lib/background';
import type { BackgroundItem } from '@/lib/bindings/BackgroundItem';
import type { SubagentStep } from '@/lib/bindings/SubagentStep';
import type { TextPreview } from '@/lib/bindings/TextPreview';
import { useActionError } from '@/lib/useActionError';
import type { ActivityHighlight } from '@/stores/background';
import './ActivityCard.css';

const TRUNCATED_NOTICE = 'Gekürzt — nur das Ende wird gezeigt.';
const MISSING_NOTICE = 'Ausgabe nicht mehr verfügbar.';
const MISSING_RUNNING_NOTICE =
  'Ausgabe noch nicht verfügbar — sie liegt erst vor, wenn der Befehl endet.';
const COPY_LABEL: Record<'idle' | 'copied' | 'failed', string> = {
  idle: 'Ausgabe kopieren',
  copied: 'Kopiert',
  failed: 'Fehlgeschlagen',
};
const MENTION_MAX_LENGTH = 80;

interface ActivityCardProps {
  sessionId: string;
  item: BackgroundItem;
  now: number;
  isOpen: boolean;
  /** Kurz hervorgehoben nach dem Sprung aus dem Chat; jeder Klick ist ein neues Objekt und startet den Rahmen neu. */
  highlight: ActivityHighlight | null;
  onToggle: () => void;
}

/** Karte eines Eintrags nach Entwurf A: Streifen in der Farbe des Zustands, zugeklappt eine Zusammenfassung,
 *  aufgeklappt Schritte bzw. Ausgabe und die Knöpfe. */
export function ActivityCard({
  sessionId,
  item,
  now,
  isOpen,
  highlight,
  onToggle,
}: ActivityCardProps): ReactElement {
  const tone = cardTone(item);
  const command: string | null = cardCommand(item);
  const meta: string = cardMeta(item);
  const run: RunView | null = cardRun(item, now);
  const isFailed: boolean = item.state === 'failed';
  const cardRef = useRef<HTMLDivElement>(null);

  // Klickt man dieselbe Zeile noch einmal, während der Rahmen noch steht, läuft er von vorn.
  useEffect(() => {
    cardRef.current?.getAnimations().forEach((animation: Animation) => {
      animation.currentTime = 0;
    });
  }, [highlight]);

  return (
    <div
      ref={cardRef}
      className={`activity-card activity-card--${tone}${isOpen ? ' activity-card--open' : ''}${highlight !== null ? ' activity-card--flash' : ''}`}
    >
      <button
        type="button"
        className="activity-card__head"
        aria-expanded={isOpen}
        title={isOpen ? 'Karte zuklappen' : 'Karte aufklappen'}
        aria-label={isOpen ? 'Karte zuklappen' : 'Karte aufklappen'}
        onClick={onToggle}
      >
        <span className="activity-card__line">
          <span className="activity-card__kind">{cardKindLabel(item)}</span>
          {meta !== '' && <span className="activity-card__meta">{meta}</span>}
          <span className={`activity-card__clock${isFailed ? ' activity-card__clock--error' : ''}`}>
            {cardClock(item, now)}
          </span>
        </span>
        <span className="activity-card__purpose">{cardPurpose(item)}</span>
        {command !== null && <span className="activity-card__command">{command}</span>}
        {item.url !== null && <span className="activity-card__url">→ {item.url}</span>}
        {run !== null && run.fraction !== null && run.kind !== 'none' && (
          <span className="activity-card__meter">
            <RunMeter kind={run.kind} fraction={run.fraction} valueLabel={run.valueLabel} />
          </span>
        )}
        {!isOpen && <Summary item={item} />}
      </button>
      {isOpen &&
        (cardKind(item) === 'agent' ? (
          <AgentBody sessionId={sessionId} item={item} />
        ) : (
          <ProcessBody sessionId={sessionId} item={item} />
        ))}
    </div>
  );
}

/** Zugeklappt unter dem Zweck: Ticker, Ergebnis bzw. letzte Ausgabezeile. */
function Summary({ item }: { item: BackgroundItem }): ReactElement | null {
  if (item.kind === 'subagent') {
    if (item.state === 'running') {
      return (
        <span className="activity-card__ticker">
          {tickerSteps(item).map((step: SubagentStep, index: number) => (
            <span key={index} className="activity-card__ticker-step">
              <span className="activity-card__tool">{step.tool}</span>
              <span className="activity-card__target">{step.target}</span>
            </span>
          ))}
        </span>
      );
    }
    const result: string | null = cardResult(item);
    return result === null ? null : <span className="activity-card__result-line">{result}</span>;
  }
  if (item.lastLine === undefined) {
    return null;
  }
  return (
    <span
      className={`activity-card__last${item.state === 'failed' ? ' activity-card__last--error' : ''}`}
    >
      {item.lastLine}
    </span>
  );
}

function AgentBody({ sessionId, item }: { sessionId: string; item: BackgroundItem }): ReactElement {
  const isLocked: boolean = useSessionLocked(sessionId);
  const { error, run } = useActionError(item.id);
  const result: string | null = item.state === 'running' ? null : item.result;

  return (
    <div className="activity-card__body">
      <div className="activity-card__steps">
        {item.steps.map((step: SubagentStep, index: number) =>
          step.text === undefined ? (
            <div key={index} className="activity-card__step">
              <span className="activity-card__at">{stepClock(step, item.startedAt)}</span>
              <span className="activity-card__tool">{step.tool}</span>
              <span className="activity-card__target">{step.target}</span>
            </div>
          ) : (
            <p key={index} className="activity-card__text-step">
              {step.text}
            </p>
          ),
        )}
      </div>
      {result !== null && (
        <div className="activity-card__result">
          <b>Ergebnis</b>
          {result}
        </div>
      )}
      <div className="activity-card__actions">
        {item.state === 'running' ? (
          <button
            type="button"
            className="activity-card__action activity-card__action--danger"
            title="Hält den Subagenten an. Der Agent erfährt davon."
            aria-label="Anhalten"
            disabled={isLocked}
            onClick={(): void => {
              run(() => stopBackgroundItem(sessionId, item.id));
            }}
          >
            Anhalten
          </button>
        ) : (
          <button
            type="button"
            className="activity-card__action"
            title="Setzt einen Verweis in das Eingabefeld."
            aria-label="Ergebnis im Chat besprechen"
            onClick={(): void => {
              mentionInChat(sessionId, `Subagent „${item.title}“`);
            }}
          >
            Ergebnis im Chat besprechen
          </button>
        )}
      </div>
      {error !== null && (
        <p className="activity-card__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

function ProcessBody({
  sessionId,
  item,
}: {
  sessionId: string;
  item: BackgroundItem;
}): ReactElement {
  const isLocked: boolean = useSessionLocked(sessionId);
  const { preview: output, error: outputError } = useItemOutput(sessionId, item);
  const { error, run } = useActionError(item.id);
  const copyFeedback = useCopyFeedback();
  const address: string | null = item.url;

  return (
    <div className="activity-card__body">
      <div className="activity-card__output">
        <OutputPane
          text={output === null ? '' : output.text}
          notice={outputError ?? outputNotice(output, item.state)}
          followsEnd={item.state === 'running'}
        />
      </div>
      {item.state === 'running' && (
        <span className="activity-card__follow">folgt dem Ende · lädt nach, solange es läuft</span>
      )}
      <div className="activity-card__actions">
        {item.state === 'running' && address !== null && (
          <button
            type="button"
            className="activity-card__action"
            title="Öffnet die Adresse im Standardbrowser."
            aria-label="Im Browser öffnen"
            onClick={(): void => {
              run(() => openUrl(address));
            }}
          >
            Im Browser öffnen
          </button>
        )}
        {item.state === 'running' ? (
          <button
            type="button"
            className="activity-card__action activity-card__action--danger"
            title="Hält den Prozess an. Der Agent erfährt davon."
            aria-label="Beenden"
            disabled={isLocked}
            onClick={(): void => {
              run(() => stopBackgroundItem(sessionId, item.id));
            }}
          >
            Beenden
          </button>
        ) : (
          <>
            <button
              type="button"
              className="activity-card__action"
              title="Setzt einen Verweis in das Eingabefeld."
              aria-label="Im Chat besprechen"
              onClick={(): void => {
                mentionInChat(sessionId, mentionLabel(item.title));
              }}
            >
              Im Chat besprechen
            </button>
            <button
              type="button"
              className="activity-card__action"
              title="Kopiert die Ausgabe in die Zwischenablage."
              aria-label={COPY_LABEL[copyFeedback.state]}
              disabled={output === null || output.missing}
              onClick={(): void => {
                copyFeedback.copy(output?.text ?? '');
              }}
            >
              {COPY_LABEL[copyFeedback.state]}
            </button>
          </>
        )}
      </div>
      {error !== null && (
        <p className="activity-card__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

function outputNotice(output: TextPreview | null, state: BackgroundItem['state']): string | null {
  if (output === null) {
    return null;
  }
  if (output.missing) {
    return state === 'running' ? MISSING_RUNNING_NOTICE : MISSING_NOTICE;
  }
  return output.truncated ? TRUNCATED_NOTICE : null;
}

/** Ein Befehl über mehrere Zeilen würde den Entwurf fluten: nur die erste Zeile, gekürzt. */
function mentionLabel(command: string): string {
  const firstLine: string = command.split('\n')[0]?.trim() ?? '';
  const isCut: boolean = firstLine.length > MENTION_MAX_LENGTH || firstLine !== command.trim();
  const shortened: string = firstLine.slice(0, MENTION_MAX_LENGTH);
  return isCut ? `${shortened} …` : shortened;
}
