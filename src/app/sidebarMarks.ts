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
    projectId: string;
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
export function headerImplementationsText(status: string | null, running: number): string | null {
  const isDone: boolean = status === null || status === 'completed' || status === 'cancelled';
  return isDone ? runningImplementationsText(running) : null;
}

/** Zeile des Vorhabens in der Leiste (Taiga 336): „n Sessions“ der sichtbaren Sessions, der übrige Text
 *  (`base`: Meta- oder Fernsteuerungstext), dann die laufenden Umsetzungen. Beginnt `base` schon mit der
 *  Zahl der Sessions, steht sie nicht doppelt. `null`, wenn nichts zu sagen ist. */
export function projectRowText(
  visibleCount: number,
  base: string | null,
  running: number,
): string | null {
  const count: string = visibleCount === 1 ? '1 Session' : `${String(visibleCount)} Sessions`;
  const parts: (string | null)[] = [
    visibleCount > 0 && !(base ?? '').startsWith(count) ? count : null,
    base,
    runningImplementationsText(running),
  ];
  const text: string[] = parts.filter((part): part is string => part !== null);
  return text.length === 0 ? null : text.join(' · ');
}
