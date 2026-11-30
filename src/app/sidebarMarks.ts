import type { SessionStatus } from '../lib/bindings/SessionStatus.ts';

/** Marke an einer Session, die als Rückfrage zu einer Umsetzung angelegt wurde (ADR 076, Taiga 254). */
export const INQUIRY_MARK = 'Rückfrage';
export const INQUIRY_MARK_TITLE =
  'Rückfrage zu einer Umsetzung: eine frische Session mit dem Lagebericht';

/** Zeile des Vorhabens in der Leiste: „1 Umsetzung läuft“, „2 Umsetzungen laufen“; ohne unfertige `null`. */
export function runningImplementationsText(count: number): string | null {
  if (count <= 0) {
    return null;
  }
  return count === 1 ? '1 Umsetzung läuft' : `${String(count)} Umsetzungen laufen`;
}

/** Anzahl der unfertigen Umsetzungen eines Vorhabens: weder fertig noch abgebrochen (Taiga 326, 336). */
export function countRunningImplementations(
  projectId: string,
  implementations: readonly {
    projectId: string | null;
    finishedAt: number | null;
    cancelledAt: number | null;
  }[],
): number {
  return implementations.filter(
    (implementation) =>
      implementation.projectId === projectId &&
      implementation.finishedAt === null &&
      implementation.cancelledAt === null,
  ).length;
}

/** Text des Kopfs, wenn laufende Umsetzungen den „Abgeschlossen“ der Sessions ablösen (Taiga 326).
 *  `status` ist der Status, den der Kopf zeigt (`headerStatus` der dringendsten Session), `null` ohne Session; jeder andere als
 *  `completed` und `cancelled` bleibt, wie er ist. `null`: Der Kopf zeigt den Status der Sessions. */
export function headerImplementationsText(
  status: SessionStatus | 'script' | null,
  running: number,
): string | null {
  const isDone: boolean = status === null || status === 'completed' || status === 'cancelled';
  return isDone ? runningImplementationsText(running) : null;
}

/** Meta-Text des Vorhabens mit der Zahl der sichtbaren Sessions davor (Taiga 336): „4 Sessions · #4 läuft“.
 *  Beginnt `base` (der Text von `projectMetaLine`) schon mit der Zahl, steht sie nicht doppelt. Ohne sichtbare
 *  Session bleibt `base`. Dieser Text geht als `base` an `remoteMeta`, damit der Host davor steht. */
export function sessionsMetaText(visibleCount: number, base: string | null): string | null {
  const count: string = visibleCount === 1 ? '1 Session' : `${String(visibleCount)} Sessions`;
  if (visibleCount <= 0 || (base ?? '').startsWith(count)) {
    return base;
  }
  return base === null ? count : `${count} · ${base}`;
}

/** Zeile des Vorhabens in der Leiste: der Text von `remoteMeta`, dann die laufenden Umsetzungen.
 *  `null`, wenn nichts zu sagen ist. */
export function projectRowText(text: string | null, running: number): string | null {
  const implementations: string | null = runningImplementationsText(running);
  if (implementations === null) {
    return text;
  }
  return text === null ? implementations : `${text} · ${implementations}`;
}
