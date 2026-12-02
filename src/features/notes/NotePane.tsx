import { useEffect, useState } from 'react';
import type { KeyboardEvent, ReactElement, SyntheticEvent } from 'react';
import { lineToSend } from '@/features/notes/lineToSend';
import type { LineToSend } from '@/features/notes/lineToSend';
import { useProjectNote } from '@/features/notes/useProjectNote';
import type { NoteState } from '@/features/notes/useProjectNote';
import { useSendTarget } from '@/features/notes/useSendTarget';
import { useProjectLocked } from '@/features/remote/useProjectAccess';
import { focusTerminal } from '@/features/terminal/terminalInstances';
import type { TerminalInfo } from '@/lib/bindings/TerminalInfo';
import { setActivityOpen } from '@/lib/activityArea';
import { commandErrorText } from '@/lib/errors';
import { writeTerminal } from '@/lib/terminal';
import { useSettingsStore } from '@/stores/settings';
import { useTerminalStore } from '@/stores/terminal';
import './NotePane.css';

const PLACEHOLDER =
  'Befehle zusammenbauen, Token ergänzen … — wird automatisch gespeichert, Agenten sehen diese Notiz nicht.';

interface NotePaneProps {
  projectId: string;
  /** Meldet den Fehlersatz der Notiz an die Fehlerzeile des Anzeigeorts. */
  onError?: (message: string | null) => void;
}

function statusText(state: NoteState): string {
  if (state === 'saving') {
    return 'Speichert …';
  }
  if (state === 'saved') {
    return 'Gespeichert';
  }
  return '';
}

interface SendState {
  isDisabled: boolean;
  title: string;
}

function sendState(target: TerminalInfo | null, choice: LineToSend, isLocked: boolean): SendState {
  if (target === null) {
    return { isDisabled: true, title: 'Kein laufendes Terminal — im Dock mit + eines starten' };
  }
  if (isLocked) {
    return { isDisabled: true, title: 'Ein Gast steuert das Terminal — Eingabe gesperrt' };
  }
  if (choice.kind === 'multiline') {
    return {
      isDisabled: true,
      title: 'Nur eine Zeile — mehrere Zeilen würden einzeln ausgeführt',
    };
  }
  if (choice.kind === 'empty') {
    return { isDisabled: true, title: 'Leere Zeile' };
  }
  return {
    isDisabled: false,
    title: `Markierte Zeile bzw. Zeile unter dem Cursor ins Terminal schreiben, ohne Enter (Strg+Enter) — in ${target.label} ${String(target.number)}`,
  };
}

/** Die Notiz eines Vorhabens: Leiste mit „Ins Terminal“ und Speicherstand, darunter das Textfeld. */
export function NotePane({ projectId, onError }: NotePaneProps): ReactElement {
  const { text, state, error, setText, flush } = useProjectNote(projectId);

  const [selection, setSelection] = useState<{ start: number; end: number }>({ start: 0, end: 0 });
  const [sendError, setSendError] = useState<string | null>(null);
  const target: TerminalInfo | null = useSendTarget(projectId);
  const isLocked: boolean = useProjectLocked(projectId);
  const isDockOpen: boolean = useTerminalStore((store) => store.isOpen);
  const toggleDock = useTerminalStore((store) => store.toggle);
  const select = useTerminalStore((store) => store.select);
  const choice: LineToSend = lineToSend(
    text,
    Math.min(selection.start, text.length),
    Math.min(selection.end, text.length),
  );
  const send: SendState = sendState(target, choice, isLocked);
  const shownError: string | null = sendError ?? error;

  function rememberSelection(event: SyntheticEvent<HTMLTextAreaElement>): void {
    const { selectionStart, selectionEnd } = event.currentTarget;
    setSelection({ start: selectionStart, end: selectionEnd });
  }

  function sendToTerminal(toSend: LineToSend): void {
    if (target === null || isLocked || toSend.kind !== 'ok') {
      return;
    }
    const terminalId: string = target.id;
    flush();
    writeTerminal(terminalId, toSend.line)
      .then(() => {
        setSendError(null);
        select(projectId, terminalId);
        if (!isDockOpen) {
          // In derselben Lage teilen sich Dock und Bereich „Aktivität“ den Platz (wie beim Knopf >_).
          const settings = useSettingsStore.getState().settings;
          if (
            settings?.activityOpen === true &&
            settings.terminalPlacement === settings.activityPlacement
          ) {
            setActivityOpen(false);
          }
          toggleDock();
        }
        // Zeigt das Dock das Ziel schon, hängt `show` es nicht neu ein und setzt den Fokus nicht.
        window.requestAnimationFrame(() => {
          focusTerminal(terminalId);
        });
      })
      .catch((reason: unknown) => {
        console.error('Zeile nicht ins Terminal geschrieben', reason);
        setSendError(commandErrorText(reason));
      });
  }

  function handleKeyDown(event: KeyboardEvent<HTMLTextAreaElement>): void {
    if (event.key === 'Enter' && event.ctrlKey && !event.altKey && !event.shiftKey) {
      // Kein Umbruch im Text, und kein globaler Handler sieht die Taste.
      event.preventDefault();
      event.stopPropagation();
      // Die Auswahl liest die Taste selbst: `selection` hinkt dem letzten Tastendruck nach.
      const field: HTMLTextAreaElement = event.currentTarget;
      sendToTerminal(lineToSend(field.value, field.selectionStart, field.selectionEnd));
    }
  }

  useEffect(() => {
    onError?.(shownError);
    return (): void => {
      onError?.(null);
    };
  }, [shownError, onError]);

  return (
    <div className="note-pane">
      <div className="note-pane__bar">
        <button
          type="button"
          className="note-pane__send"
          disabled={send.isDisabled}
          title={send.title}
          aria-label="Ins Terminal"
          onClick={(): void => {
            sendToTerminal(choice);
          }}
        >
          Ins Terminal
          <kbd className="note-pane__key">Strg+Enter</kbd>
        </button>
        <span className="note-pane__status" role="status">
          {statusText(state)}
        </span>
      </div>
      <textarea
        className="note-pane__text"
        value={text}
        placeholder={PLACEHOLDER}
        wrap="off"
        spellCheck={false}
        autoCorrect="off"
        autoCapitalize="off"
        disabled={state === 'loading' || state === 'unreadable'}
        aria-label="Notiz"
        onChange={(event): void => {
          setText(event.target.value);
        }}
        onSelect={rememberSelection}
        onKeyDown={handleKeyDown}
        onBlur={flush}
      />
    </div>
  );
}
