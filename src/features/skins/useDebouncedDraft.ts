import { useEffect, useRef, useState } from 'react';

/** Wie lange nach der letzten Bewegung im Farbwähler oder am Regler gespeichert wird. */
const COMMIT_DELAY_MS = 300;

interface DebouncedDraft<T> {
  draft: T;
  /** Setzt den Entwurf und speichert nach 300 ms Ruhe. */
  change: (next: T) => void;
  /** Speichert den Entwurf sofort (Loslassen, Verlassen). */
  flush: () => void;
}

interface Latest<T> {
  draft: T;
  value: T;
  onCommit: (next: T) => void;
}

/**
 * Ein Entwurf neben einem gespeicherten Wert: Ziehen speichert entprellt, ein neuer Wert von außen
 * ersetzt den Entwurf.
 */
export function useDebouncedDraft<T>(value: T, onCommit: (next: T) => void): DebouncedDraft<T> {
  const [draft, setDraft] = useState<T>(value);
  const [seenValue, setSeenValue] = useState<T>(value);
  const timerRef = useRef<number | undefined>(undefined);
  const latestRef = useRef<Latest<T>>({ draft: value, value, onCommit });

  if (seenValue !== value) {
    setSeenValue(value);
    setDraft(value);
  }

  // Der Zeitgeber und das Verlassen sehen so den Stand des letzten Renderns, nicht den des Aufrufs.
  useEffect(() => {
    latestRef.current = { draft, value, onCommit };
  });

  useEffect(
    () => (): void => {
      window.clearTimeout(timerRef.current);
    },
    [],
  );

  function flush(): void {
    window.clearTimeout(timerRef.current);
    timerRef.current = undefined;
    const latest: Latest<T> = latestRef.current;
    if (latest.draft !== latest.value) {
      latest.onCommit(latest.draft);
    }
  }

  function change(next: T): void {
    setDraft(next);
    window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(flush, COMMIT_DELAY_MS);
  }

  return { draft, change, flush };
}
