import type { ReactElement } from 'react';
import { RunMeter } from '@/features/runs/RunMeter';
import { formatMinutes } from '@/features/runs/runTexts';
import type { RunView } from '@/features/runs/runTexts';
import './WorkingIndicator.css';

interface WorkingIndicatorProps {
  /** Hell: das aktive Todo, sonst der Text des Werkzeugs oder der Rückfall. */
  main: string;
  /** Gedämpft hinter dem Todo: was das Werkzeug gerade tut; `null` ohne. */
  detail: string | null;
  /** „· 3 Aufrufe“ bzw. „· 12 s“ beim Denken; `null` ohne. Mit Lauf steht er nicht in der Zeile. */
  count: string | null;
  /** Der Lauf eines Befehls ab 2 s; `null` ohne. */
  run: RunView | null;
  /** „· Esc unterbricht“; beim Warten auf ein Skript läuft nichts, das Esc unterbrechen könnte. */
  showsHint?: boolean;
}

function clockLabel(run: RunView): string {
  const clock: string = formatMinutes(run.elapsedSeconds);
  return run.kind === 'none' ? `· läuft ${clock}` : `· ${clock}`;
}

function renderRun(view: RunView): ReactElement {
  return (
    <>
      <span className="working-indicator__count">{clockLabel(view)}</span>
      {view.kind !== 'none' && view.fraction !== null && (
        <RunMeter kind={view.kind} fraction={view.fraction} valueLabel={view.valueLabel} />
      )}
      {view.kind === 'overdue' && view.expectedLabel !== null && (
        <span className="working-indicator__late">länger als üblich ({view.expectedLabel})</span>
      )}
      {view.restLabel !== null && (
        <span className="working-indicator__count">· noch {view.restLabel}</span>
      )}
      {view.kind === 'none' && view.lastLine === null && (
        <span className="working-indicator__hint">· noch keine Ausgabe</span>
      )}
    </>
  );
}

export function WorkingIndicator({
  main,
  detail,
  count,
  run,
  showsHint = true,
}: WorkingIndicatorProps): ReactElement {
  const lastLine: string | null = run?.lastLine ?? null;
  return (
    <div className="working-indicator">
      <div
        className={`working-indicator__main${run === null ? '' : ' working-indicator__main--run'}`}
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
          <path d="M7 1.5v11M1.5 7h11M3 3l8 8M11 3 3 11" />
        </svg>
        <span key={main} className="working-indicator__label" title={main}>
          {main}
        </span>
        {detail !== null && (
          <span className="working-indicator__detail" title={detail}>
            {detail}
          </span>
        )}
        {run !== null && renderRun(run)}
        {run === null && count !== null && (
          <span className="working-indicator__count">{count}</span>
        )}
        {showsHint && <span className="working-indicator__hint">· Esc unterbricht</span>}
      </div>
      {lastLine !== null && (
        <div className="working-indicator__last">
          <span aria-hidden="true">⎿</span>
          <span className="working-indicator__last-text" title={lastLine}>
            {lastLine}
          </span>
        </div>
      )}
    </div>
  );
}
