import type { FolderOrigin } from '../../lib/bindings/FolderOrigin.ts';

/** Hinweis der Reichweite im Ort Session (ADR 094): ohne Ordner der Text von `REACH_TEXT.session`. */
export function folderReachNote(count: number): string {
  if (count <= 0) {
    return 'Nur, was diese Session geändert hat.';
  }
  return count === 1
    ? 'Was diese Session geändert hat, dazu alles in ihrem Ordner.'
    : `Was diese Session geändert hat, dazu alles in ihren ${String(count)} Ordnern.`;
}

/** Zahl am Knopf „Ordner“; bei 0 keine. */
export function folderCountText(count: number): string {
  return count > 0 ? String(count) : '';
}

const ORIGIN_TEXT: Record<FolderOrigin, string> = {
  user: 'du',
  tool: 'Agent',
  plan: 'Plan',
  stationWorktree: 'Worktree der Station',
  projectWorktree: 'Worktree des Vorhabens',
};

export function folderOriginText(origin: FolderOrigin): string {
  return ORIGIN_TEXT[origin];
}

/** Zugewiesene Ordner (Nutzer, Werkzeug, Plan) lassen sich entfernen; Worktrees gehören automatisch dazu. */
export function isFolderRemovable(origin: FolderOrigin): boolean {
  return origin === 'user' || origin === 'tool' || origin === 'plan';
}

/** Pfad für eine Zeile des Klappfensters: Das Ende bleibt sichtbar, gekürzt wird am Anfang („…enten-Repo-wt-x/src“),
 *  auch mitten in einem Namen, damit sich Worktrees mit gleichem Anfang unterscheiden. Die Trenner bleiben, wie sie sind. */
export function shortFolderPath(path: string, maxLength = 40): string {
  // Nach Codepoints, damit ein Emoji am Schnitt ganz bleibt oder ganz wegfällt.
  const chars: string[] = Array.from(path);
  return chars.length <= maxLength ? path : `…${chars.slice(1 - maxLength).join('')}`;
}
