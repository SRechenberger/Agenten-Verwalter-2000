import type { ReactElement } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { formatDuration, formatTime } from '@/features/background/backgroundLabels';
import { DetailHead } from '@/features/background/DetailHead';
import type { DetailAction } from '@/features/background/DetailHead';
import { mentionInChat } from '@/features/background/mention';
import { OutputPane } from '@/features/background/OutputPane';
import { useActionError } from '@/lib/useActionError';
import { useCopyFeedback } from '@/features/background/useCopyFeedback';
import { useItemOutput } from '@/features/background/useItemOutput';
import type { BackgroundItem } from '@/lib/bindings/BackgroundItem';
import type { TextPreview } from '@/lib/bindings/TextPreview';
import { useSessionLocked } from '@/features/remote/useProjectAccess';
import { stopBackgroundItem } from '@/lib/background';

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

interface ProcessDetailProps {
  sessionId: string;
  item: BackgroundItem;
  now: number;
}

/** Detail eines Befehls oder Prozesses: Kopf mit Knöpfen, darunter die Ausgabe. */
export function ProcessDetail({ sessionId, item, now }: ProcessDetailProps): ReactElement {
  const isLocked: boolean = useSessionLocked(sessionId);
  const { preview: output, error: outputError } = useItemOutput(sessionId, item);
  const { error, run } = useActionError(item.id);
  const copyFeedback = useCopyFeedback();

  function buildActions(): DetailAction[] {
    if (item.state === 'running') {
      const actions: DetailAction[] = [];
      const address: string | null = item.url;
      if (address !== null) {
        actions.push({
          label: 'Im Browser öffnen',
          hint: 'Öffnet die Adresse im Standardbrowser.',
          isDanger: false,
          isDisabled: false,
          onClick: (): void => {
            run(() => openUrl(address));
          },
        });
      }
      actions.push({
        label: 'Beenden',
        hint: 'Hält den Prozess an. Der Agent erfährt davon.',
        isDanger: true,
        isDisabled: isLocked,
        onClick: (): void => {
          run(() => stopBackgroundItem(sessionId, item.id));
        },
      });
      return actions;
    }
    return [
      {
        label: 'Im Chat besprechen',
        hint: 'Setzt einen Verweis in das Eingabefeld.',
        isDanger: false,
        isDisabled: false,
        onClick: (): void => {
          mentionInChat(sessionId, mentionLabel(item.title));
        },
      },
      {
        label: COPY_LABEL[copyFeedback.state],
        hint: 'Kopiert die Ausgabe in die Zwischenablage.',
        isDanger: false,
        isDisabled: output === null || output.missing,
        onClick: (): void => {
          copyFeedback.copy(output?.text ?? '');
        },
      },
    ];
  }

  return (
    <>
      <DetailHead
        title={item.title}
        isMono
        meta={detailMeta(item, now)}
        result={null}
        actions={buildActions()}
        error={error}
      />
      <OutputPane
        text={output === null ? '' : output.text}
        notice={outputError ?? outputNotice(output, item.state)}
        followsEnd={item.state === 'running'}
      />
    </>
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

/** Meta-Zeile: läuft → `läuft seit <Laufzeit> · <Adresse>`, sonst `<Uhrzeit> · <Dauer> · Exit-Code n`. */
function detailMeta(item: BackgroundItem, now: number): string {
  if (item.state === 'running') {
    const since = `läuft seit ${formatDuration(now - item.startedAt)}`;
    return item.url === null ? since : `${since} · ${item.url}`;
  }
  const parts: string[] = [formatTime(item.startedAt)];
  if (item.endedAt !== null) {
    parts.push(formatDuration(item.endedAt - item.startedAt));
  }
  parts.push(item.exitCode === null ? 'Exit-Code unbekannt' : `Exit-Code ${String(item.exitCode)}`);
  return parts.join(' · ');
}

/** Ein Befehl über mehrere Zeilen würde den Entwurf fluten: nur die erste Zeile, gekürzt. */
function mentionLabel(command: string): string {
  const firstLine: string = command.split('\n')[0]?.trim() ?? '';
  const isCut: boolean = firstLine.length > MENTION_MAX_LENGTH || firstLine !== command.trim();
  const shortened: string = firstLine.slice(0, MENTION_MAX_LENGTH);
  return isCut ? `${shortened} …` : shortened;
}
