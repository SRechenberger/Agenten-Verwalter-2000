import type { ReactElement, ReactNode } from 'react';
import { fileCountLabel } from '@/features/changes/changesScope';
import { ChangeMarks } from '@/features/files/ChangeMarks';
import { FilesSegment } from '@/features/files/FilesSegment';
import type { SegmentOption } from '@/features/files/FilesSegment';
import type { ChangeScope } from '@/lib/bindings/ChangeScope';
import './FilesToolbar.css';

const SCOPE_OPTIONS: readonly SegmentOption<ChangeScope>[] = [
  { value: 'all', label: 'Alle', title: 'Alles seit der Codebasis, committed und uncommitted' },
  {
    value: 'uncommitted',
    label: 'Uncommitted',
    title: 'Nur im Arbeitsverzeichnis, noch nicht committed',
  },
  {
    value: 'committed',
    label: 'Committed',
    title: 'Schon als Commit auf dem ausgecheckten Branch',
  },
];

interface FilesToolbarProps {
  /** Beschriftung der gewählten Reichweite. */
  reachLabel: string;
  /** Die Reichweite ist nicht der Standard dieses Ortes. */
  isReachChanged: boolean;
  isPickerOpen: boolean;
  /** Der Aufklapper, solange er offen ist. */
  picker: ReactNode;
  /** Knopf „Ordner“ samt Klappfenster, nur im Ort Session. */
  folders: ReactNode;
  /** Die Dateisuche am rechten Rand. */
  search: ReactNode;
  onTogglePicker: () => void;
  onResetReach: () => void;
  scope: ChangeScope;
  onScope: (scope: ChangeScope) => void;
  fileCount: number;
  added: number;
  deleted: number;
}

/** Leiste über der Ansicht „Dateien“: Reichweite, Blickwinkel, Summe, Dateisuche. */
export function FilesToolbar({
  reachLabel,
  isReachChanged,
  isPickerOpen,
  picker,
  folders,
  search,
  onTogglePicker,
  onResetReach,
  scope,
  onScope,
  fileCount,
  added,
  deleted,
}: FilesToolbarProps): ReactElement {
  return (
    <div className="files-toolbar">
      <button
        type="button"
        className={`files-button${isReachChanged ? ' files-button--on' : ''}`}
        aria-haspopup="listbox"
        aria-expanded={isPickerOpen}
        title="Wessen Änderungen gezeigt werden"
        onClick={onTogglePicker}
      >
        {reachLabel} ▾
      </button>
      {isReachChanged && (
        <button
          type="button"
          className="files-button files-button--small files-button--quiet"
          title="Wieder die Reichweite dieses Ortes zeigen"
          onClick={onResetReach}
        >
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
            <path
              d="M3 3l6 6M9 3l-6 6"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
            />
          </svg>
          Standard
        </button>
      )}
      {folders}
      <FilesSegment label="Blickwinkel" options={SCOPE_OPTIONS} value={scope} onChange={onScope} />
      <span className="files-toolbar__summary">
        {fileCountLabel(fileCount)} · <ChangeMarks added={added} deleted={deleted} />
      </span>
      {search}
      {picker}
    </div>
  );
}
