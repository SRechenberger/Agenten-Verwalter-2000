// Texte der Worktrees (ADR 093): Größen, Zustandsmarken, Ordnernamen, Summe des Aufräumvorschlags. Importiert
// nichts: `pnpm selftest` fährt `worktreeTexts.selftest.ts` direkt mit Node.

/** 1 GB = 10⁹ Byte (D1). */
const GB = 1_000_000_000;

/** Bytes als „12,3 GB“ mit einer Nachkommastelle. */
export function gbText(bytes: number): string {
  return `${(bytes / GB).toFixed(1).replace('.', ',')} GB`;
}

/** Größe oder „—“, solange nichts gemessen ist. */
export function sizeText(bytes: number | undefined): string {
  return bytes === undefined ? '—' : gbText(bytes);
}

/** Ordner im Repository, in dem seine Worktrees liegen (Gegenstück zu `IN_REPOSITORY_DIR` im Core). */
const IN_REPOSITORY_DIR = '.worktrees';

/** Der Teil des Ordnernamens bis `-wt-` wird zu „…“: `Repo-wt-feat-x` → `…-wt-feat-x`; ein Worktree im Repository
 *  bleibt mit dem Repository davor stehen: `Repo/.worktrees/feat-x`. Liegt ein Unterordner darin
 *  (`…/src-tauri/target`), bleibt er dahinter stehen. Ohne beides gilt der letzte Ordnername. */
export function shortFolder(path: string): string {
  const parts: string[] = path.split(/[\\/]/).filter((part: string) => part !== '');
  const inside: number = parts.indexOf(IN_REPOSITORY_DIR);
  if (inside > 0 && parts[inside + 1] !== undefined) {
    return parts.slice(inside - 1).join('/');
  }
  const at: number = parts.findIndex((part: string) => part.includes('-wt-'));
  const first: string | undefined = parts[at];
  if (first === undefined) {
    return parts[parts.length - 1] ?? path;
  }
  return [`…${first.slice(first.indexOf('-wt-'))}`, ...parts.slice(at + 1)].join('/');
}

export interface StateFacts {
  missing: boolean;
  dirtyFiles: number;
  unpushedCommits: number;
  pushed: boolean;
  merged: boolean;
}

export interface StateMark {
  text: string;
  /** `warn`: ungesicherte Arbeit; `merged`: gemergt; sonst neutral. */
  tone: 'warn' | 'merged' | 'plain';
}

/** Die Marken einer Zeile wie im Mock: Dateien, Commits, sauber, gemergt oder gepusht; ein fehlender Ordner steht allein. */
export function stateMarks(state: StateFacts): StateMark[] {
  if (state.missing) {
    return [{ text: 'fehlt', tone: 'warn' }];
  }
  const marks: StateMark[] = [];
  if (state.dirtyFiles > 0) {
    const text: string =
      state.dirtyFiles === 1 ? '1 Datei geändert' : `${String(state.dirtyFiles)} Dateien geändert`;
    marks.push({ text, tone: 'warn' });
  }
  if (state.unpushedCommits > 0) {
    const noun: string = state.unpushedCommits === 1 ? 'Commit' : 'Commits';
    marks.push({ text: `${String(state.unpushedCommits)} ${noun} nicht gepusht`, tone: 'warn' });
  }
  if (state.dirtyFiles === 0 && state.unpushedCommits === 0) {
    marks.push({ text: 'sauber', tone: 'plain' });
  }
  if (state.merged) {
    marks.push({ text: 'gemergt', tone: 'merged' });
  } else if (state.pushed && state.unpushedCommits === 0) {
    marks.push({ text: 'gepusht', tone: 'plain' });
  }
  return marks;
}

/** „Zustand“ als ein Satz für Listen ohne Marken (Bestand, Dialog). */
export function stateSentence(state: StateFacts): string {
  return stateMarks(state)
    .map((mark: StateMark) => mark.text)
    .join(' · ');
}

/** „Bestand aufräumen“: Ein Eintrag mit ungesicherten Dateien lässt sich nicht wählen, Git entfernt ihn ohne `--force` nicht. */
export function isStockLocked(state: StateFacts): boolean {
  return state.dirtyFiles > 0;
}

/** „Bestand aufräumen“: Sauberer und gemergter Bestand ist vorgewählt, alles andere nicht. */
export function isStockPreselected(state: StateFacts): boolean {
  return !state.missing && state.dirtyFiles === 0 && state.merged;
}

/** Die Zeile eines Eintrags in „Bestand aufräumen“ hinter dem Branch. */
export function stockNote(state: StateFacts): string {
  if (state.dirtyFiles > 0) {
    const files: string =
      state.dirtyFiles === 1
        ? '1 ungesicherte Datei'
        : `${String(state.dirtyFiles)} ungesicherte Dateien`;
    return `${files}: erst sichern, Git entfernt ihn sonst nicht`;
  }
  return state.merged ? 'sauber und gemergt' : 'sauber, nicht gemergt';
}

/** Die Statuszeile von „Bestand aufräumen“: Abruf von `origin` und die ausgetragenen Einträge ohne Ordner.
 *  Scheitert ein Abruf, ist der Stand der vom letzten Abruf. */
export function stockStatusLine(fetched: number, fetchFailed: number, pruned: number): string {
  const fetch: string =
    fetchFailed === 0
      ? 'Eben abgerufen: origin je Repository'
      : `Abruf von origin gescheitert (${String(fetchFailed)} von ${String(fetched + fetchFailed)} Repositories): Stand vom letzten Abruf`;
  const prune: string =
    pruned === 0
      ? 'kein Eintrag ohne Ordner'
      : `${String(pruned)} ${pruned === 1 ? 'Eintrag' : 'Einträge'} ohne Ordner bereinigt (git worktree prune)`;
  return `${fetch} · ${prune}`;
}

/** Der Knopf „Löschen (2 · 2,2 GB)“. */
export function stockDeleteLabel(count: number, bytes: number): string {
  return `Löschen (${String(count)} · ${gbText(bytes)})`;
}

const STOCK_ID_PREFIX = 'unmanaged:';

/** Die Pfade der Kennungen `unmanaged:<Pfad>`, die `DiskCleanup.failed` nennt. */
export function stockFailedPaths(failed: readonly string[]): string[] {
  return failed.map((id: string) =>
    id.startsWith(STOCK_ID_PREFIX) ? id.slice(STOCK_ID_PREFIX.length) : id,
  );
}

/** Die Summe der gewählten Einträge des Aufräumvorschlags; Einträge ohne Größe zählen 0. */
export function selectedBytes(
  items: readonly { id: string; sizeBytes?: number }[],
  selected: ReadonlySet<string>,
): number {
  return items.reduce(
    (sum: number, item) => (selected.has(item.id) ? sum + (item.sizeBytes ?? 0) : sum),
    0,
  );
}

/** „Frei x GB von y GB“ je Dateisystem. */
export function freeText(freeBytes: number, totalBytes: number): string {
  return `frei ${gbText(freeBytes)} von ${gbText(totalBytes)}`;
}

/** Die Zeile unter der Platzanzeige. */
export function thresholdText(warnBelowBytes: number, needBytes: number): string {
  return `Warnung unter ${gbText(warnBelowBytes)} · Bedarf je Worktree ≈ ${gbText(needBytes)}`;
}

/** Die Meldung nach einem gelöschten Worktree: frei gewordene GB, Branch gelöscht oder bleibt. */
export function deletedText(
  branch: string,
  branchDeleted: boolean,
  freedBytes: number | undefined,
): string {
  const freed: string = freedBytes === undefined ? '' : ` · ${gbText(freedBytes)} frei`;
  return `Gelöscht${freed} · Branch ${branch} ${branchDeleted ? 'gelöscht (gemergt)' : 'bleibt (nur gepusht)'}`;
}

/** Was das Löschen verwirft: „2 nicht committete Dateien und 1 nicht gepushten Commit“; leer, wenn nichts. */
export function lossText(files: number, commits: number): string {
  const parts: string[] = [];
  if (files > 0) {
    parts.push(`${String(files)} nicht committete ${files === 1 ? 'Datei' : 'Dateien'}`);
  }
  if (commits > 0) {
    parts.push(`${String(commits)} nicht gepushte${commits === 1 ? 'n Commit' : ' Commits'}`);
  }
  return parts.join(' und ');
}

/** Die Zeile der Station: „Worktree: …-wt-feat-x · schreibt“; `access` fehlt im Plan = schreibt (E5). */
export function stationWorktreeText(path: string, access: 'write' | 'read' | undefined): string {
  return `Worktree: ${shortFolder(path)} · ${access === 'read' ? 'liest' : 'schreibt'}`;
}

/** Ohne Vorwahl (`defaultBase` fehlt) und mit Basen zur Auswahl muss der Nutzer eine wählen: keine stille Wahl der ersten. */
export function needsBasePick(defaultBase: string | undefined, bases: readonly string[]): boolean {
  return defaultBase === undefined && bases.length > 0;
}
