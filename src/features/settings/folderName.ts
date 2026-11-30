// Ohne Importe: der Selbsttest `folderName.selftest.ts` lädt diese Datei ohne Bundler.

/** Wie die Zeile „Ordner für Artefakte“ einen Ordner zeigt: `name` ist der letzte Bestandteil des Pfads (`/` und `\`),
 *  `path` der ganze Pfad darunter. Eine Wurzel (`/`, `C:\`, `C:/`) hat keinen letzten Bestandteil: Sie steht nur
 *  einmal als `name`, `path` ist `null`. */
export function folderLabel(folder: string): { name: string; path: string | null } {
  const last: string | undefined = folder
    .split(/[\\/]/)
    .filter((part: string) => part !== '')
    .pop();
  if (last === undefined || /^[A-Za-z]:$/.test(last)) {
    return { name: folder, path: null };
  }
  return { name: last, path: folder };
}
