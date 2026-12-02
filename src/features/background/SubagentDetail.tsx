import type { ReactElement } from 'react';
import { formatDuration, stateLabel } from '@/features/background/backgroundLabels';
import { DetailHead } from '@/features/background/DetailHead';
import type { DetailAction } from '@/features/background/DetailHead';
import { mentionInChat } from '@/features/background/mention';
import { OutputPane } from '@/features/background/OutputPane';
import { useActionError } from '@/lib/useActionError';
import type { BackgroundItem } from '@/lib/bindings/BackgroundItem';
import type { SubagentStep } from '@/lib/bindings/SubagentStep';
import { useSessionLocked } from '@/features/remote/useProjectAccess';
import { stopBackgroundItem } from '@/lib/background';

const UNKNOWN = 'unbekannt';

interface SubagentDetailProps {
  sessionId: string;
  item: BackgroundItem;
  now: number;
}

/** Detail eines Subagenten: Kopf mit Knöpfen und Ergebnis, darunter die Werkzeugschritte. */
export function SubagentDetail({ sessionId, item, now }: SubagentDetailProps): ReactElement {
  const isLocked: boolean = useSessionLocked(sessionId);
  const { error, run } = useActionError(item.id);

  function buildActions(): DetailAction[] {
    if (item.state === 'running') {
      return [
        {
          label: 'Anhalten',
          hint: 'Hält den Subagenten an. Der Agent erfährt davon.',
          isDanger: true,
          isDisabled: isLocked,
          onClick: (): void => {
            run(() => stopBackgroundItem(sessionId, item.id));
          },
        },
      ];
    }
    return [
      {
        label: 'Ergebnis im Chat besprechen',
        hint: 'Setzt einen Verweis in das Eingabefeld.',
        isDanger: false,
        isDisabled: false,
        onClick: (): void => {
          mentionInChat(sessionId, `Subagent „${item.title}“`);
        },
      },
    ];
  }

  return (
    <>
      <DetailHead
        title={item.title}
        isMono={false}
        meta={detailMeta(item, now)}
        result={item.result}
        actions={buildActions()}
        error={error}
      />
      <OutputPane text={stepLines(item.steps)} notice={null} followsEnd={false} />
    </>
  );
}

function typeAndModel(item: BackgroundItem): string {
  return `${item.subagentType ?? UNKNOWN} · ${item.model ?? UNKNOWN}`;
}

/** Meta-Zeile: `<Typ> · <Modell> · läuft seit / fertig nach <Dauer> · n Werkzeugaufrufe`. */
function detailMeta(item: BackgroundItem, now: number): string {
  const duration: string = formatDuration((item.endedAt ?? now) - item.startedAt);
  const timing: string =
    item.state === 'running'
      ? `läuft seit ${duration}`
      : `${stateLabel(item.state)} nach ${duration}`;
  return `${typeAndModel(item)} · ${timing} · ${String(item.toolUses)} Werkzeugaufrufe`;
}

function stepLines(steps: readonly SubagentStep[]): string {
  return steps
    .map((step: SubagentStep) =>
      step.text === undefined ? `⎿ ${step.tool}  ${step.target}` : step.text,
    )
    .join('\n');
}
