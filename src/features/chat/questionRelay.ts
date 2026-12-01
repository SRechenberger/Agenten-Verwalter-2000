import type { QuestionRelay } from '@/lib/bindings/QuestionRelay';
import type { RelayHop } from '@/lib/bindings/RelayHop';

/** Die Kette einer Rückfrage, die im Sprint hochreicht (ADR 084, F4): wer fragt, über wen, bis zu dir. */
export function relayChain(relay: QuestionRelay): string {
  const steps: string[] = [relay.asker, ...relay.hops.map((hop: RelayHop) => hop.label)];
  if (relay.holder === null) {
    steps.push('dich');
  }
  return steps.join(' → ');
}

/** Kopf der Karte beim Nutzer, oder der Hinweis, bei wem sie gerade liegt. */
export function relayHead(relay: QuestionRelay): string {
  if (relay.holder === null) {
    return `Frage aus Sprint „${relay.sprint}“`;
  }
  return `Liegt bei Session #${String(relay.holder.number)} „${relay.holder.title}“ (Sprint „${relay.sprint}“)`;
}

/** „Notizen der Kette: „…“ · „…““, oder `null` ohne Notiz. */
export function relayNotes(relay: QuestionRelay): string | null {
  const notes: string[] = relay.hops
    .map((hop: RelayHop) => hop.note)
    .filter((note: string | null): note is string => note !== null && note !== '')
    .map((note: string) => `„${note}“`);
  return notes.length === 0 ? null : `Notizen der Kette: ${notes.join(' · ')}`;
}

/** Erklärt, warum die Frage (noch) nicht beim Nutzer liegt; `null`, wenn sie bei ihm liegt. */
export function relayHeldHint(relay: QuestionRelay): string | null {
  if (relay.holder === null) {
    return null;
  }
  return 'Im laufenden Sprint entscheidet zuerst der Master; nur was er nicht lösen kann, reicht er an dich weiter. Du kannst trotzdem antworten.';
}
