// Spiegel der Grenzen aus `src-tauri/src/skins/model.rs`: die Oberfläche prüft vor dem Speichern
// mit demselben Satz wie der Kern, der Kern bleibt die letzte Instanz.

export const MAX_NAME_CHARS = 40;
export const MAX_OPACITY = 60;

/** Zeichenzahl wie im Kern: Unicode-Zeichen, nicht UTF-16-Einheiten. */
function charCount(text: string): number {
  return Array.from(text).length;
}

/** Fehlersatz zu einem Namen; `what` ist das Subjekt des Satzes („Der Name eines Themes“). */
export function nameError(name: string, what: string): string | null {
  const trimmed: string = name.trim();
  if (trimmed === '') {
    return `${what} darf nicht leer sein.`;
  }
  if (charCount(trimmed) > MAX_NAME_CHARS) {
    return `${what} darf höchstens ${String(MAX_NAME_CHARS)} Zeichen lang sein.`;
  }
  return null;
}
