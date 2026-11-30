/** Die Absenderzeile einer Nachricht von einer anderen Session (Taiga 351). */

interface SenderLineInput {
  number: number;
  title: string;
  /** Vorhaben des Empfängers und des Absenders; `undefined`, wenn die Liste die Session nicht kennt. */
  ownProjectId: string | undefined;
  senderProjectId: string | undefined;
  /** Vorhaben-ID → Name. */
  names: Readonly<Record<string, string>>;
}

/** „Von Session 3 „Titel““, aus einem anderen Vorhaben mit „ · Vorhaben „Name““; ohne Eintrag in den Listen wie im
 *  selben Vorhaben. */
export function senderLine({
  number,
  title,
  ownProjectId,
  senderProjectId,
  names,
}: SenderLineInput): string {
  const base = `Von Session ${String(number)} „${title}“`;
  if (ownProjectId === undefined || senderProjectId === undefined) return base;
  if (ownProjectId === senderProjectId) return base;
  const name = names[senderProjectId];
  return name === undefined ? base : `${base} · Vorhaben „${name}“`;
}
