import { useEffect, useId, useState } from 'react';
import type { ReactElement, ReactNode } from 'react';
import { Dialog } from '@/components/Dialog';
import { systemPromptPreview } from '@/lib/behavior';
import type { PromptPart } from '@/lib/bindings/PromptPart';
import { commandErrorText } from '@/lib/errors';
import './SystemPromptDialog.css';

/** Wie viele Teile aufgeklappt beginnen. */
const OPEN_PARTS = 2;
const NUMBER_FORMAT: Intl.NumberFormat = new Intl.NumberFormat('de-DE');

interface SystemPromptDialogProps {
  title: string;
  /** Satz unter der Überschrift. */
  intro: string;
  /** `null` = lädt noch. */
  parts: readonly PromptPart[] | null;
  /** Statt der Teile, etwa wenn es keine Aufzeichnung gibt oder das Laden scheiterte. */
  notice?: string | undefined;
  /** Unter den Teilen, etwa „Seit dem Start“ der Session. */
  extra?: ReactNode;
  onClose: () => void;
}

/** Der Systemprompt in Teilen (ADR 092): Nummer, Titel, Herkunft, Zeichenzahl und Text, die ersten zwei offen.
 *  Die Vorschau der Einstellungen (`SystemPromptPreview`) und die Ansicht der Session benutzen diese Hülle. */
export function SystemPromptDialog({
  title,
  intro,
  parts,
  notice,
  extra,
  onClose,
}: SystemPromptDialogProps): ReactElement {
  const titleId: string = useId();
  const [copyNote, setCopyNote] = useState<string | null>(null);

  function copy(): void {
    if (parts === null) {
      return;
    }
    navigator.clipboard
      .writeText(parts.map((part: PromptPart) => part.text).join('\n\n'))
      .then(() => {
        setCopyNote('Kopiert.');
      })
      .catch((reason: unknown) => {
        setCopyNote(`Nicht kopiert: ${commandErrorText(reason)}`);
      });
  }

  function renderParts(): ReactNode {
    if (notice !== undefined) {
      return <p className="system-prompt-dialog__notice">{notice}</p>;
    }
    if (parts === null) {
      return <p className="system-prompt-dialog__notice">Lädt …</p>;
    }
    return parts.map((part: PromptPart, index: number) => (
      <details
        key={`${String(index)}:${part.title}`}
        className="system-prompt-dialog__part"
        open={index < OPEN_PARTS}
      >
        <summary className="system-prompt-dialog__summary">
          <b>{`${String(index + 1)}. ${part.title}`}</b>
          <span className="system-prompt-dialog__origin">{part.origin}</span>
          <span className="system-prompt-dialog__count">
            {`${NUMBER_FORMAT.format(part.text.length)} Zeichen`}
          </span>
        </summary>
        <pre className="system-prompt-dialog__text">{part.text}</pre>
      </details>
    ));
  }

  return (
    <Dialog labelledBy={titleId} className="system-prompt-dialog" onClose={onClose}>
      <div className="system-prompt-dialog__body">
        <h3 id={titleId} className="system-prompt-dialog__title">
          {title}
        </h3>
        <p className="system-prompt-dialog__intro">{intro}</p>
        {renderParts()}
        {extra}
      </div>
      <div className="system-prompt-dialog__footer">
        {copyNote !== null && (
          <span className="system-prompt-dialog__copy-note" role="status">
            {copyNote}
          </span>
        )}
        <button
          type="button"
          className="settings-view__button"
          title="Den Systemprompt in die Zwischenablage kopieren"
          aria-label="Systemprompt kopieren"
          disabled={parts === null || notice !== undefined}
          onClick={copy}
        >
          Kopieren
        </button>
        <button
          type="button"
          className="settings-view__button"
          title="Schließen"
          aria-label="Systemprompt schließen"
          onClick={onClose}
        >
          Schließen
        </button>
      </div>
    </Dialog>
  );
}

interface SystemPromptPreviewProps {
  onClose: () => void;
}

/** Vorschau: was eine neue Session mit den globalen Einstellungen bekommt (`system_prompt_preview`). */
export function SystemPromptPreview({ onClose }: SystemPromptPreviewProps): ReactElement {
  const [parts, setParts] = useState<PromptPart[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let isCurrent = true;
    systemPromptPreview()
      .then((loaded: PromptPart[]) => {
        if (isCurrent) {
          setParts(loaded);
        }
      })
      .catch((reason: unknown) => {
        console.error('Systemprompt-Vorschau nicht ladbar', reason);
        if (isCurrent) {
          setError(commandErrorText(reason));
        }
      });
    return (): void => {
      isCurrent = false;
    };
  }, []);

  return (
    <SystemPromptDialog
      title="Systemprompt einer neuen Session"
      intro="Vorschau mit den globalen Einstellungen. Vorhaben, Typ und Session kommen beim Start dazu."
      parts={parts}
      notice={error ?? undefined}
      onClose={onClose}
    />
  );
}
