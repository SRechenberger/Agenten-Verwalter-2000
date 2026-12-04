import { readNote, writeNote } from '@/lib/notes';
import type { NoteText } from '@/lib/bindings/NoteText';

interface Slot {
  /** Der neueste Text, der noch nicht geschrieben ist. */
  latest: string | null;
  /** Läuft, solange für das Vorhaben ein Schreiben unterwegs ist. */
  running: Promise<void> | null;
}

// Je Vorhaben höchstens ein `note_write` zur Zeit, über alle Ansichten hinweg: Beim Wechsel zwischen
// Session und Umsetzung hängt die Ansicht neu ein, und das Speichern der alten läuft noch.
const slots = new Map<string, Slot>();

async function drain(projectId: string, slot: Slot): Promise<void> {
  let failure: unknown = null;
  let hasFailed = false;
  try {
    while (slot.latest !== null) {
      const text: string = slot.latest;
      slot.latest = null;
      try {
        await writeNote(projectId, text);
        hasFailed = false;
      } catch (reason: unknown) {
        failure = reason;
        hasFailed = true;
      }
    }
  } finally {
    slot.running = null;
  }
  // Nur der Zustand nach dem letzten Schreiben zählt: ein späterer Erfolg heilt einen früheren Fehler.
  if (hasFailed) {
    throw failure;
  }
}

/** Schreibt den Text nach allem, was für das Vorhaben schon unterwegs ist. Kommt währenddessen ein neuerer
 *  Text, geht nur der neueste hinterher. Das Versprechen endet, wenn der Text oder ein neuerer geschrieben ist. */
export function saveNote(projectId: string, text: string): Promise<void> {
  const slot: Slot = slots.get(projectId) ?? { latest: null, running: null };
  slots.set(projectId, slot);
  slot.latest = text;
  if (pending.get(projectId) === text) {
    pending.delete(projectId);
  }
  slot.running ??= drain(projectId, slot);
  return slot.running;
}

// Texte, die der Nutzer getippt hat und die noch nicht geschrieben sind, auch solche, die noch auf die
// Verzögerung des Feldes warten: `flushAllNotes` schreibt sie beim Schließen des Fensters.
const pending = new Map<string, string>();

/** Merkt den Text als ausstehend; das Schreiben (`saveNote`) streicht ihn wieder. */
export function markPending(projectId: string, text: string): void {
  pending.set(projectId, text);
}

/** Obergrenze für `flushAllNotes`: Das Fenster schließt danach trotzdem. */
export const FLUSH_LIMIT_MS = 2000;

/** Schreibt alle ausstehenden Texte und wartet auf laufende Schreibvorgänge, höchstens `FLUSH_LIMIT_MS`.
 *  Wirft nie: Ein Fehler wird protokolliert, das Fenster schließt trotzdem. */
export async function flushAllNotes(): Promise<void> {
  const writes: Promise<void>[] = [];
  for (const [projectId, text] of pending) {
    writes.push(saveNote(projectId, text));
  }
  for (const [projectId, slot] of slots) {
    if (slot.running !== null && !pending.has(projectId)) {
      writes.push(slot.running);
    }
  }
  const all: Promise<void> = Promise.allSettled(writes).then((results) => {
    for (const result of results) {
      if (result.status === 'rejected') {
        console.error('Notiz beim Schließen nicht gespeichert', result.reason);
      }
    }
  });
  let timer: number | undefined;
  const limit = new Promise<void>((resolve) => {
    timer = window.setTimeout(resolve, FLUSH_LIMIT_MS);
  });
  await Promise.race([all, limit]);
  window.clearTimeout(timer);
}

/** Liest die Notiz erst, wenn alle Schreibvorgänge des Vorhabens durch sind; sonst läse ein frisch
 *  eingehängtes Feld den Stand vor dem letzten Tastendruck. */
export async function loadNote(projectId: string): Promise<NoteText> {
  let running: Promise<void> | null | undefined = slots.get(projectId)?.running;
  while (running !== null && running !== undefined) {
    await running.catch(() => undefined);
    running = slots.get(projectId)?.running;
  }
  return readNote(projectId);
}
