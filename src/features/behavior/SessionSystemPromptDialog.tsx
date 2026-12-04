import { useEffect, useState } from 'react';
import type { ReactElement } from 'react';
import { SystemPromptDialog } from '@/features/behavior/SystemPromptDialog';
import { sessionSystemPrompt } from '@/lib/behavior';
import type { LoadedTopic } from '@/lib/bindings/LoadedTopic';
import type { PromptHint } from '@/lib/bindings/PromptHint';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { SessionSystemPrompt } from '@/lib/bindings/SessionSystemPrompt';
import { commandErrorText } from '@/lib/errors';

const NO_RECORD =
  'Für diese Session gibt es keine Aufzeichnung: Der Agent lief seit dem Update nicht. Beim nächsten Start entsteht sie.';

function clock(rfc3339: string): string {
  const date: Date = new Date(rfc3339);
  return Number.isNaN(date.getTime())
    ? rfc3339
    : date.toLocaleTimeString('de-DE', { hour: '2-digit', minute: '2-digit' });
}

/** Der Systemprompt, mit dem der Agent der Session zuletzt gestartet ist (`session_system_prompt`), samt „Seit dem Start“. */
export function SessionSystemPromptDialog({
  session,
  onClose,
}: {
  session: SessionSummary;
  onClose: () => void;
}): ReactElement {
  // `undefined` = lädt, `null` = keine Aufzeichnung.
  const [loaded, setLoaded] = useState<SessionSystemPrompt | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let isCurrent = true;
    sessionSystemPrompt(session.id)
      .then((value: SessionSystemPrompt | null) => {
        if (isCurrent) {
          setLoaded(value);
        }
      })
      .catch((reason: unknown) => {
        console.error('Systemprompt der Session nicht ladbar', reason);
        if (isCurrent) {
          setError(commandErrorText(reason));
        }
      });
    return (): void => {
      isCurrent = false;
    };
  }, [session.id]);

  const record = loaded?.record;
  const intro: string =
    record === undefined
      ? 'Stand beim Start des Agenten.'
      : `Stand beim Start des Agenten, ${clock(record.startedAt)}. Danach ändert er sich nicht mehr.`;
  return (
    <SystemPromptDialog
      title={`Systemprompt von #${String(session.number)} ${session.name}`}
      intro={intro}
      parts={record?.parts ?? null}
      notice={error ?? (loaded === null ? NO_RECORD : undefined)}
      extra={loaded === undefined || loaded === null ? undefined : <SinceStart prompt={loaded} />}
      onClose={onClose}
    />
  );
}

function SinceStart({ prompt }: { prompt: SessionSystemPrompt }): ReactElement {
  const { topicsLoaded, record } = prompt;
  return (
    <div className="system-prompt-dialog__since">
      <b>Seit dem Start</b>
      {topicsLoaded.length === 0 && record.hints.length === 0 && (
        <p className="system-prompt-dialog__notice">Kein Thema geladen, keine Hinweise.</p>
      )}
      {topicsLoaded.map((topic: LoadedTopic, index: number) => (
        <div key={`${String(index)}:${topic.at}`} className="system-prompt-dialog__notice">
          {`${clock(topic.at)} Thema `}
          <code>{topic.topic}</code>
          {' geladen'}
        </div>
      ))}
      {record.hints.map((hint: PromptHint, index: number) => (
        <div key={`${String(index)}:${hint.at}`} className="system-prompt-dialog__notice">
          {`${clock(hint.at)} Hinweis mit Nachricht: `}
          {hint.text.split('\n').slice(1).join(' ')}
        </div>
      ))}
    </div>
  );
}
