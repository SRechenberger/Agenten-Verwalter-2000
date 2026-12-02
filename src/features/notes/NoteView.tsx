import { useState } from 'react';
import type { ReactElement } from 'react';
import { NotePane } from '@/features/notes/NotePane';
import { useNotePlacement } from '@/features/notes/useNotePlacement';
import './NoteView.css';

interface NoteViewProps {
  projectId: string;
}

/** Hauptfläche des Reiters „Notiz“ (Einstellung „Als Reiter oben“): die Notiz mit eigener Fehlerzeile.
 *  Bei einem Vorhaben eines anderen Rechners bleibt sie leer und ruft nichts auf. */
export function NoteView({ projectId }: NoteViewProps): ReactElement | null {
  const [error, setError] = useState<string | null>(null);
  const placement = useNotePlacement(projectId);
  if (placement === null) {
    return null;
  }
  return (
    <div className="note-view">
      {error !== null && (
        <p className="note-view__error" role="alert">
          {error}
        </p>
      )}
      <NotePane key={projectId} projectId={projectId} onError={setError} />
    </div>
  );
}
