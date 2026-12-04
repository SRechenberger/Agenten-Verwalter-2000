// Offene ignorierte Ordner, deren Kinder noch nicht gelesen sind. Der Aufklapp-Zustand liegt im Store und überlebt
// Remount und Session-Wechsel, die Kinder nicht; ohne dieses Nachladen bliebe die Zeile auf „Wird gelesen …“.
// Keine Laufzeit-Importe, damit der Selbsttest unter Node läuft.
export interface IgnoredFolderRow {
  kind: string;
  entryKey?: string;
  path?: string;
  dir?: boolean;
  open?: boolean;
}

/** Je Eintrag `[entryKey, path]` eines offenen ignorierten Ordners ohne Eintrag in `known` (Schlüssel `<Anker>|<Pfad>`). */
export function unloadedIgnoredFolders(
  rows: readonly IgnoredFolderRow[],
  known: ReadonlySet<string>,
): [string, string][] {
  const found: [string, string][] = [];
  for (const row of rows) {
    if (
      row.kind === 'ignored' &&
      row.dir === true &&
      row.open === true &&
      row.entryKey !== undefined &&
      row.path !== undefined &&
      !known.has(`${row.entryKey}|${row.path}`)
    ) {
      found.push([row.entryKey, row.path]);
    }
  }
  return found;
}
