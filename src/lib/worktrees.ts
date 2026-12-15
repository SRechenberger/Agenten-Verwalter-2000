import { invoke } from '@tauri-apps/api/core';
import { listen, type Event, type UnlistenFn } from '@tauri-apps/api/event';
import type { DiskAnswer } from '@/lib/bindings/DiskAnswer';
import type { DiskCleanup } from '@/lib/bindings/DiskCleanup';
import type { ProjectWorktrees } from '@/lib/bindings/ProjectWorktrees';
import type { ReleaseAnswer } from '@/lib/bindings/ReleaseAnswer';
import type { ReleaseOutcome } from '@/lib/bindings/ReleaseOutcome';
import type { StockCleanup } from '@/lib/bindings/StockCleanup';
import type { WorktreeBases } from '@/lib/bindings/WorktreeBases';
import type { WorktreesChangedEvent } from '@/lib/bindings/WorktreesChangedEvent';
import type { WorktreeView } from '@/lib/bindings/WorktreeView';

const WORKTREES_CHANGED_EVENT = 'worktrees://changed';

/** Worktrees des Vorhabens (ADR 093): die aktiven mit Zustand aus Git, der Bestand, den der Verwalter nicht führt,
 *  und der freie Platz je Repository. Misst keine Größe neu; `sizeBytes` ist die letzte Messung des Takts.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `database` */
export function listWorktrees(projectId: string): Promise<ProjectWorktrees> {
  return invoke<ProjectWorktrees>('worktree_list', { projectId });
}

/** Die Basen für „Neuer Worktree“: die `origin/*`-Branches des Repositorys, sortiert, und die Vorwahl
 *  `origin/<Branch des Haupt-Checkouts>` (D5). Ruft `origin` nicht ab.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `worktree` (Repository gehört nicht zum Vorhaben, kein Git), `git` */
export function listWorktreeBases(projectId: string, repository: string): Promise<WorktreeBases> {
  return invoke<WorktreeBases>('worktree_bases', { projectId, repository });
}

/** Legt einen Worktree des Vorhabens an: Branch neu von `origin/<base>` ohne Upstream, ein vorhandener Branch wird
 *  ausgecheckt. Ohne `base` gilt der ausgecheckte Branch des Haupt-Checkouts. Derselbe Ordner liefert den vorhandenen
 *  Worktree. Scheitert nur der Einrichtungsbefehl, steht der Worktree trotzdem.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `worktree` mit dem Grund (kein Git, kein Remote
 *    `origin`, „Abgelehnt: Platz reicht nicht …“, Ordner belegt, Einrichten gescheitert), `git` */
export function createWorktree(
  projectId: string,
  repository: string,
  branch: string,
  base: string | null,
): Promise<WorktreeView> {
  return invoke<WorktreeView>('worktree_create', { projectId, repository, branch, base });
}

/** Gibt einen Worktree frei. Sicher (sauber, gepusht oder gemergt) wird er gelöscht; sonst kommt `notSafe` mit
 *  Dateien und Commits, und erst `force` löscht ihn (der Branch bleibt dann).
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `worktree` (unbekannt, eine Station arbeitet noch darin) */
export function releaseWorktree(
  projectId: string,
  worktreeId: number,
  force: boolean,
): Promise<ReleaseOutcome> {
  return invoke<ReleaseOutcome>('worktree_release', { projectId, worktreeId, force });
}

/** Übernimmt Bestand (Worktrees unter `.worktrees/` oder `-wt-`, die Git kennt) in die Buchführung des Vorhabens.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `worktree` (kein Bestand dieses Vorhabens) */
export function adoptWorktrees(projectId: string, paths: string[]): Promise<ProjectWorktrees> {
  return invoke<ProjectWorktrees>('worktree_adopt', { projectId, paths });
}

/** Trägt einen verwaisten Worktree aus, dessen Ordner fehlt.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `worktree` (der Ordner besteht noch) */
export function forgetWorktree(projectId: string, worktreeId: number): Promise<ProjectWorktrees> {
  return invoke<ProjectWorktrees>('worktree_forget', { projectId, worktreeId });
}

/** Antwortet auf die Karte „Worktree freigeben?“: `keep` behält den Ordner, `back` bittet die Session zu sichern
 *  (nur mit anfordernder Session), `delete` löscht ihn (der Branch bleibt). Die anfordernde Session bekommt eine
 *  Nachricht des Verwalters.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `worktree` (unbekannt, eine Station arbeitet noch darin) */
export async function answerWorktree(
  projectId: string,
  worktreeId: number,
  answer: ReleaseAnswer,
): Promise<void> {
  await invoke('worktree_answer', { projectId, worktreeId, answer });
}

/** Antwortet auf die Karte „Plattenplatz knapp“: `cleanup` löscht die genannten Einträge des Aufräumvorschlags
 *  (was nicht mehr vorgeschlagen würde, steht in `failed`), `later` blendet die Karte aus, bis der Platz um einen
 *  weiteren Mindestbedarf sinkt. Abgelehnte Sessions bekommen eine Nachricht, wartende Stationen versuchen es erneut.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `worktree`, `database` */
export function answerDisk(projectId: string, answer: DiskAnswer): Promise<DiskCleanup> {
  return invoke<DiskCleanup>('disk_answer', { projectId, answer });
}

/** „Bestand aufräumen“ öffnen: führt je Repository mit Git `git worktree prune` und `git fetch origin` aus und
 *  liefert den frischen Bestand mit Zustand und Größe. Scheitert ein Abruf, zählt er in `fetchFailed`.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `database` */
export function prepareStockCleanup(projectId: string): Promise<StockCleanup> {
  return invoke<StockCleanup>('worktree_stock_prepare', { projectId });
}

/** „Bestand aufräumen“ löschen: die Ordner mit `git worktree remove` ohne `--force`, der Branch bleibt. Was nicht
 *  mehr als Bestand vorgeschlagen würde oder sich nicht löschen lässt, steht in `failed` (`unmanaged:<Pfad>`).
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `database` */
export function deleteStock(projectId: string, paths: string[]): Promise<DiskCleanup> {
  return invoke<DiskCleanup>('worktree_stock_delete', { projectId, paths });
}

/** Meldet nach jedem Anlegen, Freigeben, Übernehmen, Austragen und jeder neuen Messung, welches Vorhaben sich
 *  geändert hat; die Ansicht lädt dann `listWorktrees` neu. */
export function onWorktreesChanged(
  callback: (event: WorktreesChangedEvent) => void,
): Promise<UnlistenFn> {
  return listen<WorktreesChangedEvent>(
    WORKTREES_CHANGED_EVENT,
    (event: Event<WorktreesChangedEvent>) => {
      callback(event.payload);
    },
  );
}
