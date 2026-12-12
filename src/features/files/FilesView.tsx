import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { CSSProperties, KeyboardEvent, ReactElement } from 'react';
import { ResizeHandle } from '@/components/ResizeHandle';
import { REACH_TEXT, formatCount, trackedSinceText } from '@/features/changes/changesScope';
import { useSessionChanges } from '@/features/changes/useSessionChanges';
import {
  buildSessionRows,
  defaultSessionExpanded,
  sessionRevealKeys,
} from '@/features/files/buildSessionRows';
import type { SessionRow } from '@/features/files/buildSessionRows';
import {
  ancestorKeys,
  buildTreeRows,
  collapseAllKeys,
  defaultExpanded,
  expandAllKeys,
  expandKey,
} from '@/features/files/buildTreeRows';
import type { TreeRow } from '@/features/files/buildTreeRows';
import { FileSearch } from '@/features/files/FileSearch';
import { FileViewer } from '@/features/files/FileViewer';
import { fileSteps, latestStepOfSession } from '@/features/files/fileSteps';
import { FilesOverview } from '@/features/files/FilesOverview';
import { FilesSegment } from '@/features/files/FilesSegment';
import type { SegmentOption } from '@/features/files/FilesSegment';
import { FilesToolbar } from '@/features/files/FilesToolbar';
import { FoldersButton } from '@/features/files/FoldersButton';
import { folderReachNote } from '@/features/files/folderTexts';
import { useSessionFolders } from '@/features/files/useSessionFolders';
import { GitPage } from '@/features/files/GitPage';
import { HistoryList } from '@/features/files/HistoryList';
import { mergeGroups } from '@/features/files/mergeGroups';
import type { RepoGroup } from '@/features/files/mergeGroups';
import { findSessionFile, resolvePendingLink } from '@/features/files/resolveLink';
import type { LinkOutcome, SessionFileMatch } from '@/features/files/resolveLink';
import { RepoTree } from '@/features/files/RepoTree';
import { SessionFileViewer } from '@/features/files/SessionFileViewer';
import {
  choiceLabel,
  defaultChoice,
  effectiveChoice,
  reachKey,
  reachOptions,
  resolveReach,
  sameChoice,
} from '@/features/files/filesReach';
import type {
  FilesPlace,
  ReachChoice,
  ReachContext,
  ReachImplementation,
  ReachSession,
  ReachTarget,
} from '@/features/files/filesReach';
import { ReachPicker } from '@/features/files/ReachPicker';
import type { SearchHit } from '@/features/files/searchFiles';
import { useHistory } from '@/features/files/useHistory';
import { useSessionFiles } from '@/features/files/useSessionFiles';
import { unloadedIgnoredFolders } from '@/features/files/unloadedIgnored';
import { useRepoTrees } from '@/features/files/useRepoTrees';
import { implementationAnchor } from '@/features/implementation/implementationArtifacts';
import type { ChangeScope } from '@/lib/bindings/ChangeScope';
import type { GitEntryStatus } from '@/lib/bindings/GitEntryStatus';
import type { GitSessionStatus } from '@/lib/bindings/GitSessionStatus';
import type { HistoryCommit } from '@/lib/bindings/HistoryCommit';
import type { HistoryFile } from '@/lib/bindings/HistoryFile';
import type { ImplementationView } from '@/lib/bindings/ImplementationView';
import type { ProjectHistory } from '@/lib/bindings/ProjectHistory';
import type { RepositoryChanges } from '@/lib/bindings/RepositoryChanges';
import type { SessionChanges } from '@/lib/bindings/SessionChanges';
import type { SessionFile } from '@/lib/bindings/SessionFile';
import type { SessionFileGroup } from '@/lib/bindings/SessionFileGroup';
import type { SessionFilesListing } from '@/lib/bindings/SessionFilesListing';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { usePanelWidth } from '@/lib/usePanelWidth';
import { DEFAULT_FILES_SELECTION, SESSION_FILES_GROUP, useFilesStore } from '@/stores/files';
import type { FilesMode, FilesPage, FilesSelection, OpenTarget, PendingLink } from '@/stores/files';
import { useSessionErrorsStore } from '@/stores/sessionErrors';
import { useSessionsStore } from '@/stores/sessions';
import './FilesView.css';

type FileRow = Extract<TreeRow, { kind: 'file' }>;
type IgnoredRow = Extract<TreeRow, { kind: 'ignored' }>;

interface FilesViewProps {
  /** Schlüssel der Auswahl im Zustand: je Session, Übersicht des Vorhabens oder Umsetzung. */
  viewKey: string;
  place: FilesPlace;
  /** Session, über die die Ansicht ohne Wahl liest: die Session, die neueste der Übersicht, der Anker der
   *  Umsetzung. */
  base: SessionSummary;
  /** Die Umsetzung des Ortes `implementation`, sonst `null`. */
  implementationId: string | null;
  /** Alle Sessions des Vorhabens, aufsteigend nach Nummer. */
  sessions: readonly SessionSummary[];
  /** Die Umsetzungen des Vorhabens. */
  implementations: readonly ImplementationView[];
  /** Changes der Standard-Reichweite des Ortes; App lädt sie, weil Zähler am Reiter und Übersicht sie teilen. */
  defaultChanges: SessionChanges | null;
  defaultError: string | null;
  /** Git-Zustand der Session; `null` in den Übersichten. */
  git: GitSessionStatus | null;
  /** Changes der Reichweite `session` für die Git-Seite; `null` in den Übersichten und solange sie laden. */
  sessionChanges: SessionChanges | null;
  /** Lädt nach einer Git-Aktion Git-Zustand und Changes neu. */
  onChanged: () => void;
  /** Ohne Repository ist die Ansicht schlank: keine Leiste, Übersicht, Git-Teile, nur Session-Dateien und
   *  Datei-Ansicht. */
  hasRepositories: boolean;
}

const NO_GROUPS: readonly RepoGroup[] = [];
const NO_FOLDERS: readonly string[] = [];

/** Die Stempel der Changes: ändert sich eine Datei, ein Pfad oder ein Eintrag, laden offene Bäume neu. */
function changesStamp(changes: SessionChanges | null): string {
  if (changes === null) {
    return '';
  }
  const parts: string[] = [];
  for (const entry of changes.repositories) {
    parts.push(`${entry.key}#${String(entry.files.length)}`);
    for (const file of entry.files) {
      parts.push(`${file.path}@${String(file.changedAt)}`);
    }
  }
  return parts.join('\n');
}

function commitStampOf(changes: SessionChanges | null): number | null {
  if (changes === null) {
    return null;
  }
  let count = 0;
  for (const entry of changes.repositories) {
    count += entry.commitCount;
  }
  return count;
}

/** Commits je Repository-Gruppe aus den gezeigten Changes: auch ein Commit von Hand im Ordner zählt. */
function commitsByGroupOf(changes: SessionChanges | null): ReadonlyMap<string, number> | null {
  if (changes === null) {
    return null;
  }
  const counts = new Map<string, number>();
  for (const entry of changes.repositories) {
    counts.set(entry.group, (counts.get(entry.group) ?? 0) + entry.commitCount);
  }
  return counts;
}

/** Lose Commits des Verlaufs (in der gewählten Session); ein verworfener ist nicht darunter. */
function looseCountOf(history: ProjectHistory | null, sessionFilter: string | null): number {
  const loose = new Set<string>();
  for (const session of history?.sessions ?? []) {
    if (sessionFilter === null || session.sessionId === sessionFilter) {
      for (const commit of session.commits) {
        if (commit.loose) {
          loose.add(commit.id);
        }
      }
    }
  }
  return loose.size;
}

/** Eingehende Commits je Gruppe; die Einträge des Git-Zustands tragen die Schlüssel der Changes. */
function behindByGroupOf(
  git: GitSessionStatus | null,
  changes: SessionChanges | null,
): ReadonlyMap<string, number> | null {
  if (git === null || changes === null) {
    return null;
  }
  const groupOf = new Map<string, string>(
    changes.repositories.map((entry: RepositoryChanges) => [entry.key, entry.group]),
  );
  const behind = new Map<string, number>();
  for (const entry of git.entries) {
    const group: string | undefined = groupOf.get(entry.key);
    if (group !== undefined) {
      behind.set(group, Math.max(behind.get(group) ?? 0, behindOf(entry)));
    }
  }
  return behind;
}

function behindOf(entry: GitEntryStatus): number {
  return entry.error === null ? entry.behind : 0;
}

/** Öffnet eine Datei und klappt ihre Ordner im Baum auf. Eine unveränderte Datei steht nicht in „Geändert“: der
 *  Baum wechselt dann auf „Alle Dateien“. */
function revealUpdate(
  selection: FilesSelection,
  groups: readonly RepoGroup[],
  isChanged: boolean,
  target: OpenTarget,
): Partial<FilesSelection> {
  const nextMode: FilesMode = !isChanged && selection.mode === 'changed' ? 'all' : selection.mode;
  const current: readonly string[] =
    selection.expanded[nextMode] ?? defaultExpanded(groups, nextMode);
  const revealed: string[] = [
    expandKey(target.group, ''),
    ...ancestorKeys(target.group, target.path, Number.POSITIVE_INFINITY),
  ];
  return {
    mode: nextMode,
    expanded: { ...selection.expanded, [nextMode]: [...new Set([...current, ...revealed])] },
    open: target,
    pane: 'detail',
    query: '',
  };
}

function sessionFileTarget(ownerId: string, path: string, line: number | null): OpenTarget {
  return {
    source: 'session',
    group: SESSION_FILES_GROUP,
    entryKey: '',
    path,
    view: 'file',
    step: 'all',
    line,
    ownerId,
  };
}

function treeWidthStyle(width: number): CSSProperties {
  return { '--files-tree-width': `${String(width)}px` } as CSSProperties;
}

/** Der Reiter „Dateien“: Leiste, links Übersicht-Eintrag und Baum, rechts Übersicht oder offene Datei. */
export function FilesView({
  viewKey,
  place,
  base,
  implementationId,
  sessions,
  implementations,
  defaultChanges,
  defaultError,
  git,
  sessionChanges,
  onChanged,
  hasRepositories,
}: FilesViewProps): ReactElement {
  const treeWidth = usePanelWidth('filesTree');
  const selection: FilesSelection = useFilesStore(
    (state) => state.selections[viewKey] ?? DEFAULT_FILES_SELECTION,
  );
  const updateSelection = useFilesStore((state) => state.update);
  const [isPickerOpen, setPickerOpen] = useState<boolean>(false);

  const update = useCallback(
    (change: Partial<FilesSelection>): void => {
      updateSelection(viewKey, change);
    },
    [updateSelection, viewKey],
  );

  // Nur Sessions mit Repository haben Änderungen; eine Wahl, die es nicht mehr gibt, fällt auf den Standard zurück.
  const context: ReachContext = useMemo(
    () => ({
      place,
      baseId: base.id,
      implementationId,
      sessions: sessions
        .filter((session: SessionSummary) => session.repositoryCount > 0)
        .map((session: SessionSummary): ReachSession => ({
          id: session.id,
          number: session.number,
          name: session.name,
        })),
      implementations: implementations.map(
        (implementation: ImplementationView): ReachImplementation => ({
          id: implementation.id,
          name: implementation.name,
          anchorId: implementationAnchor(implementation, sessions)?.id ?? null,
        }),
      ),
    }),
    [place, base.id, implementationId, sessions, implementations],
  );
  const choice: ReachChoice = effectiveChoice(selection.reach, context);
  const isDefaultReach: boolean = sameChoice(choice, defaultChoice(context));
  const target: ReachTarget = resolveReach(choice, context);
  const anchor: SessionSummary =
    sessions.find((session: SessionSummary) => session.id === target.anchorId) ?? base;
  // Die Standard-Reichweite kommt von App; jede andere liest die Ansicht selbst.
  const own = useSessionChanges(isDefaultReach ? null : anchor, target.reach, !isDefaultReach);
  const shownChanges: SessionChanges | null = isDefaultReach ? defaultChanges : own.changes;
  const shownError: string | null = isDefaultReach ? defaultError : own.error;
  // Schlüssel der Einträge gelten je Session; Bäume und Diffs lesen über die Session der gezeigten Changes.
  const dataSessionId: string = target.anchorId;
  const sessionFilter: string | null = choice.kind === 'session' ? choice.id : null;
  // Kommentare gehen an die Session, deren Chat neben dem Reiter steht; sonst an die gewählte Session, sonst nirgends hin.
  const commentSessionId: string | null = place === 'session' ? base.id : sessionFilter;
  const { mode, scope } = selection;
  // Ordner der Session (ADR 094): nur im Ort Session; nach jeder Änderung laden die Changes der Reichweite neu.
  const folderSessionId: string | null = place === 'session' && hasRepositories ? base.id : null;
  const reloadOwn = own.reload;
  const folders = useSessionFolders(
    folderSessionId,
    useCallback((): void => {
      reloadOwn();
      onChanged();
    }, [reloadOwn, onChanged]),
  );

  const groups: readonly RepoGroup[] = useMemo(
    () => (shownChanges === null ? NO_GROUPS : mergeGroups(shownChanges, scope)),
    [shownChanges, scope],
  );
  const expanded: ReadonlySet<string> = useMemo(
    () => new Set(selection.expanded[mode] ?? defaultExpanded(groups, mode)),
    [selection.expanded, mode, groups],
  );
  const openAnchors: string[] =
    mode === 'all'
      ? groups
          .filter((group: RepoGroup) => expanded.has(expandKey(group.group, '')))
          .map((group: RepoGroup) => group.anchorKey)
          .filter((key: string) => key !== '')
      : [];
  const stamp: string = useMemo(() => changesStamp(shownChanges), [shownChanges]);
  const everyAnchors: string[] = groups
    .map((group: RepoGroup) => group.anchorKey)
    .filter((key: string) => key !== '');
  const { trees, ignoredChildren, loadIgnored, loadAll } = useRepoTrees(
    dataSessionId,
    openAnchors,
    everyAnchors,
    stamp,
    selection.pendingLink?.kind === 'name',
  );
  const { history, error: historyError } = useHistory(
    dataSessionId,
    target.reach,
    commitStampOf(shownChanges),
  );

  // Der Knoten „Session-Dateien“ hängt an keiner Reichweite: Er zeigt alle Sessions des Vorhabens, gelesen über
  // die anfragende Session. In der Ansicht einer Umsetzung gibt es ihn nicht.
  const hasSessionNode: boolean = place !== 'implementation';
  const ownSessionId: string | null = place === 'session' ? base.id : null;
  // Ohne Repository wechselt der Stempel der Changes nie: der Status der Session löst das Nachladen aus.
  const {
    listing: sessionListing,
    error: sessionListError,
    isLoading: isSessionListLoading,
    reload: reloadSessionFiles,
  } = useSessionFiles(base.id, `${stamp}|${base.status}`, hasSessionNode);
  const sessionExpanded: ReadonlySet<string> = useMemo(
    () => new Set(selection.sessionExpanded ?? defaultSessionExpanded(ownSessionId)),
    [selection.sessionExpanded, ownSessionId],
  );
  const repoRows: TreeRow[] = useMemo(
    () => buildTreeRows({ groups, mode, scope, expanded, trees, ignoredChildren }),
    [groups, mode, scope, expanded, trees, ignoredChildren],
  );
  const sessionRows: SessionRow[] = useMemo(
    () =>
      hasSessionNode
        ? buildSessionRows({
            listing: sessionListing,
            error: sessionListError,
            isLoading: isSessionListLoading,
            expanded: sessionExpanded,
            ownSessionId,
          })
        : [],
    [
      hasSessionNode,
      sessionListing,
      sessionListError,
      isSessionListLoading,
      sessionExpanded,
      ownSessionId,
    ],
  );
  const rows: TreeRow[] = useMemo(
    () => [
      ...repoRows,
      ...sessionRows.map((row: SessionRow): TreeRow => ({ kind: 'session', key: row.key, row })),
    ],
    [repoRows, sessionRows],
  );
  // Offene ignorierte Ordner laden ihre Kinder auf jedem Weg, auch nach Remount und Session-Wechsel.
  useEffect(() => {
    for (const [entryKey, path] of unloadedIgnoredFolders(
      repoRows,
      new Set(ignoredChildren.keys()),
    )) {
      loadIgnored(entryKey, path);
    }
  }, [repoRows, ignoredChildren, loadIgnored]);
  const commitsByGroup = useMemo(() => commitsByGroupOf(shownChanges), [shownChanges]);
  const looseCount: number = looseCountOf(history, sessionFilter);
  const behindByGroup = useMemo(() => behindByGroupOf(git, shownChanges), [git, shownChanges]);

  let fileCount = 0;
  let added = 0;
  let deleted = 0;
  for (const group of groups) {
    fileCount += group.files.length;
    added += group.added;
    deleted += group.deleted;
  }
  let commitTotal: number | null = scope === 'uncommitted' ? 0 : null;
  if (commitTotal === null && commitsByGroup !== null) {
    commitTotal = 0;
    for (const count of commitsByGroup.values()) {
      commitTotal += count;
    }
  }
  let treeFileCount: number | null = null;
  for (const group of groups) {
    const tree = trees.get(group.anchorKey);
    if (tree?.status === 'ready') {
      treeFileCount = (treeFileCount ?? 0) + tree.value.files.length;
    }
  }

  function setExpanded(next: readonly string[]): void {
    update({ expanded: { ...selection.expanded, [mode]: next } });
  }

  function toggleExpanded(key: string): void {
    const next = new Set(expanded);
    if (next.has(key)) {
      next.delete(key);
    } else {
      next.add(key);
    }
    setExpanded([...next]);
  }

  function setReach(next: ReachChoice | null): void {
    setPickerOpen(false);
    update({ reach: next, open: null, expanded: { changed: null, all: null } });
  }

  function openTarget(target: OpenTarget): void {
    update({ open: target, pane: 'detail' });
  }

  function toggleSession(key: string): void {
    const next = new Set(sessionExpanded);
    if (next.has(key)) {
      next.delete(key);
    } else {
      next.add(key);
    }
    update({ sessionExpanded: [...next] });
  }

  // Beim Lesen und Öffnen gilt die Session der Gruppe, nicht die der Ansicht: nur für sie ist die Grenze geprüft.
  function openSessionFile(file: SessionFile, group: SessionFileGroup): void {
    openTarget(sessionFileTarget(group.sessionId, file.path, null));
  }

  /** Mit gesetztem Session-Filter öffnet „Änderung“ mit dem jüngsten Schritt dieser Session. */
  function initialStep(group: string, path: string): string {
    if (sessionFilter === null) {
      return 'all';
    }
    return latestStepOfSession(fileSteps(history, group, path), sessionFilter) ?? 'all';
  }

  function openTreeFile(row: FileRow): void {
    const group: RepoGroup | undefined = groups.find(
      (candidate: RepoGroup) => candidate.group === row.group,
    );
    openTarget({
      source: 'repo',
      ownerId: null,
      group: row.group,
      entryKey: row.file?.shown.entryKey ?? group?.anchorKey ?? '',
      path: row.path,
      view: null,
      step: initialStep(row.group, row.path),
      line: null,
    });
  }

  /** Öffnet einen Treffer der Suche, klappt seine Ordner im Baum auf und zeigt dort die Zeile. Eine unveränderte
   *  Datei steht nicht in „Geändert“: der Baum wechselt auf „Alle Dateien“. */
  function openSearchHit(hit: SearchHit): void {
    update(
      revealUpdate(selection, groups, hit.change !== null, {
        source: 'repo',
        ownerId: null,
        group: hit.group,
        entryKey: hit.entryKey,
        path: hit.path,
        view: null,
        step: initialStep(hit.group, hit.path),
        line: null,
      }),
    );
  }

  // Ein Dateilink aus dem Chat wartet, bis Changes (und für einen Namen alle Bäume) geladen sind.
  const pendingLink: PendingLink | null = selection.pendingLink;
  useEffect(() => {
    // Session-Dateien brauchen keine Changes; sie löst der Effekt darunter auf.
    if (pendingLink === null || pendingLink.kind === 'session') {
      return;
    }
    if (shownChanges === null && shownError === null) {
      return;
    }
    let outcome: LinkOutcome<RepoGroup>;
    if (shownChanges === null) {
      outcome = { kind: 'missing', message: shownError ?? '' };
    } else {
      outcome = resolvePendingLink(pendingLink, groups, trees, choice.kind === 'project');
    }
    if (outcome.kind === 'wait') {
      return;
    }
    if (outcome.kind === 'widen') {
      // Die gezeigte Reichweite führt die Datei nicht: auf „Ganzes Vorhaben“, `pendingLink` bleibt stehen.
      updateSelection(viewKey, {
        reach: { kind: 'project' },
        open: null,
        expanded: { changed: null, all: null },
      });
      return;
    }
    if (outcome.kind === 'missing') {
      updateSelection(viewKey, { pendingLink: null });
      useSessionErrorsStore.getState().report(base.id, `Datei nicht geöffnet: ${outcome.message}`);
      useSessionsStore.getState().showView('chat');
      return;
    }
    if (outcome.kind === 'search') {
      updateSelection(viewKey, {
        pendingLink: null,
        query: outcome.name,
        pane: 'tree',
        focusSearch: selection.focusSearch + 1,
      });
      return;
    }
    updateSelection(viewKey, {
      ...revealUpdate(selection, groups, outcome.group.byPath.has(outcome.path), {
        source: 'repo',
        ownerId: null,
        group: outcome.group.group,
        entryKey: outcome.entryKey,
        path: outcome.path,
        view: outcome.line === null ? null : 'file',
        step: 'all',
        line: outcome.line,
      }),
      pendingLink: null,
    });
  }, [
    pendingLink,
    choice.kind,
    shownChanges,
    shownError,
    groups,
    trees,
    selection,
    base.id,
    updateSelection,
    viewKey,
  ]);

  // Ein Link auf eine Session-Datei wartet auf die Liste. Fehlt die Datei darin (die Liste ist älter als der Klick),
  // wird sie einmal neu gelesen; fehlt sie dann noch, öffnet die Datei-Ansicht sie mit der Session des Links als
  // Besitzer, und der Core entscheidet über die Grenze.
  const retriedLinkRef = useRef<PendingLink | null>(null);
  const isMountedRef = useRef<boolean>(true);
  useEffect(() => {
    isMountedRef.current = true;
    return (): void => {
      isMountedRef.current = false;
    };
  }, []);
  useEffect(() => {
    if (pendingLink?.kind !== 'session' || isSessionListLoading) {
      return;
    }
    const link: PendingLink & { kind: 'session' } = pendingLink;
    function openLinked(ownerId: string, path: string, revealKeys: readonly string[]): void {
      const current: FilesSelection =
        useFilesStore.getState().selections[viewKey] ?? DEFAULT_FILES_SELECTION;
      const open: readonly string[] =
        current.sessionExpanded ?? defaultSessionExpanded(ownSessionId);
      updateSelection(viewKey, {
        sessionExpanded: [...new Set([...open, ...revealKeys])],
        open: sessionFileTarget(ownerId, path, link.line),
        pane: 'detail',
        query: '',
        pendingLink: null,
      });
    }
    function openMatch(match: SessionFileMatch): void {
      openLinked(
        match.group.sessionId,
        match.file.path,
        sessionRevealKeys(match.group.sessionId, match.file),
      );
    }
    const match: SessionFileMatch | null =
      sessionListing === null ? null : findSessionFile(sessionListing, link.path);
    if (match !== null) {
      openMatch(match);
      return;
    }
    if (retriedLinkRef.current === link) {
      return;
    }
    retriedLinkRef.current = link;
    void reloadSessionFiles().then((fresh: SessionFilesListing | null) => {
      // Nach dem Verlassen der Ansicht bleibt der Link liegen und wird beim nächsten Öffnen aufgelöst.
      if (
        !isMountedRef.current ||
        useFilesStore.getState().selections[viewKey]?.pendingLink !== link
      ) {
        return;
      }
      const found: SessionFileMatch | null =
        fresh === null ? null : findSessionFile(fresh, link.path);
      if (found === null) {
        openLinked(base.id, link.path, []);
      } else {
        openMatch(found);
      }
    });
  }, [
    pendingLink,
    sessionListing,
    isSessionListLoading,
    reloadSessionFiles,
    ownSessionId,
    base.id,
    updateSelection,
    viewKey,
  ]);

  const markSearchFocusHandled = useCallback((): void => {
    updateSelection(viewKey, { focusDone: selection.focusSearch });
  }, [updateSelection, viewKey, selection.focusSearch]);

  function toggleIgnored(row: IgnoredRow): void {
    const key: string = expandKey(row.group, row.path);
    if (!expanded.has(key)) {
      loadIgnored(row.entryKey, row.path);
    }
    toggleExpanded(key);
  }

  function openHistoryFile(commit: HistoryCommit, file: HistoryFile): void {
    openTarget({
      source: 'repo',
      ownerId: null,
      group: commit.group,
      entryKey: commit.key,
      path: file.path,
      view: 'diff',
      step: commit.id,
      line: null,
    });
  }

  function toggleCommit(key: string): void {
    const isOpen: boolean = selection.openCommits.includes(key);
    update({
      openCommits: isOpen
        ? selection.openCommits.filter((candidate: string) => candidate !== key)
        : [...selection.openCommits, key],
    });
  }

  function showOverview(): void {
    update({ open: null, page: 'overview', pane: 'detail' });
  }

  function showGitPage(group: string): void {
    update({ open: null, page: { git: group }, pane: 'detail' });
  }

  /** Eine Datei aus der Git-Seite; der Betrachter wählt Änderung oder ganze Datei selbst. */
  function openGitPageFile(group: string, entryKey: string, path: string): void {
    openTarget({
      source: 'repo',
      ownerId: null,
      group,
      entryKey,
      path,
      view: null,
      step: 'all',
      line: null,
    });
  }

  const openGit: ((group: string) => void) | null = git === null ? null : showGitPage;

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>): void {
    if (event.key === 'Escape' && !event.defaultPrevented && selection.open !== null) {
      event.preventDefault();
      update({ open: null });
    }
  }

  const modeOptions: readonly SegmentOption<FilesMode>[] = [
    {
      value: 'changed',
      label: (
        <>
          Geändert <span className="files-segment__count">{formatCount(fileCount)}</span>
        </>
      ),
      title: 'Nur geänderte Dateien',
    },
    {
      value: 'all',
      label: (
        <>
          Alle Dateien
          {treeFileCount !== null && (
            <span className="files-segment__count">
              {formatCount(Math.max(treeFileCount, fileCount))}
            </span>
          )}
        </>
      ),
      title: 'Alle Dateien des Repositorys, ignorierte grau',
    },
  ];
  const expandTitle: string =
    mode === 'all' ? 'Ordner mit Änderungen aufklappen' : 'Alle Ordner aufklappen';

  function renderTree(): ReactElement {
    if (hasRepositories && shownChanges === null) {
      return (
        <p className={shownError === null ? 'files-view__notice' : 'files-view__error'}>
          {shownError ?? 'Dateien werden gelesen …'}
        </p>
      );
    }
    return (
      <RepoTree
        rows={rows}
        mode={mode}
        selected={selection.open}
        onToggle={(group: string, path: string): void => {
          toggleExpanded(expandKey(group, path));
        }}
        onToggleIgnored={toggleIgnored}
        onOpenFile={openTreeFile}
        onToggleSession={toggleSession}
        onOpenSessionFile={openSessionFile}
        onOpenGit={openGit}
      />
    );
  }

  function revealFolder(group: string, folder: string): void {
    const keys: string[] = [expandKey(group, '')];
    const parts: string[] = folder === '' ? [] : folder.split('/');
    for (let depth = 1; depth <= parts.length; depth += 1) {
      keys.push(expandKey(group, parts.slice(0, depth).join('/')));
    }
    update({
      expanded: { ...selection.expanded, [mode]: [...new Set([...expanded, ...keys])] },
      pane: 'tree',
    });
  }

  function renderViewer(open: OpenTarget): ReactElement {
    if (open.source === 'session') {
      const ownerId: string = open.ownerId ?? base.id;
      const owner: SessionFileGroup | undefined = sessionListing?.groups.find(
        (candidate: SessionFileGroup) => candidate.sessionId === ownerId,
      );
      return (
        <SessionFileViewer
          key={`${ownerId}|${open.path}`}
          sessionId={ownerId}
          path={open.path}
          line={open.line}
          group={owner}
          file={owner?.files.find((candidate: SessionFile) => candidate.path === open.path)}
          hasOverview={hasRepositories}
          onOverview={showOverview}
        />
      );
    }
    const group: RepoGroup | undefined = groups.find(
      (candidate: RepoGroup) => candidate.group === open.group,
    );
    if (group === undefined) {
      return (
        <div className="files-view__hint">
          <b>Repository nicht mehr in dieser Reichweite</b>
          <span className="files-view__path">{open.path}</span>
        </div>
      );
    }
    return (
      <FileViewer
        key={`${open.group}|${open.path}`}
        sessionId={dataSessionId}
        reach={target.reach}
        group={group}
        open={open}
        history={history}
        scope={scope}
        commentSessionId={commentSessionId}
        onOpen={openTarget}
        onRevealFolder={revealFolder}
        onOverview={showOverview}
      />
    );
  }

  function renderOpenFile(open: OpenTarget): ReactElement {
    return (
      <>
        {renderBackToTree()}
        {renderViewer(open)}
      </>
    );
  }

  function renderBackToTree(): ReactElement {
    return (
      <div className="files-view__narrow-only files-view__bar files-view__bar--plain">
        <button
          type="button"
          className="files-button files-button--small"
          onClick={(): void => {
            update({ pane: 'tree' });
          }}
        >
          ← Baum
        </button>
      </div>
    );
  }

  function renderDetail(): ReactElement {
    if (selection.open !== null) {
      return renderOpenFile(selection.open);
    }
    if (!hasRepositories) {
      return (
        <>
          {renderBackToTree()}
          <div className="files-view__hint">
            <b>Keine Datei geöffnet</b>
            <span>Links eine Datei der Sessions wählen.</span>
          </div>
        </>
      );
    }
    if (shownChanges === null) {
      return (
        <p className={shownError === null ? 'files-view__notice' : 'files-view__error'}>
          {shownError ?? 'Dateien werden gelesen …'}
        </p>
      );
    }
    const page: FilesPage = selection.page;
    return (
      <>
        {renderBackToTree()}
        {page !== 'overview' && git !== null ? renderGitPage(page.git, git) : renderOverview()}
      </>
    );
  }

  function renderGitPage(groupKey: string, gitStatus: GitSessionStatus): ReactElement {
    if (sessionChanges === null) {
      return <p className="files-view__notice">Git-Zustand wird gelesen …</p>;
    }
    const group: RepoGroup | undefined = groups.find(
      (candidate: RepoGroup) => candidate.group === groupKey,
    );
    return (
      <GitPage
        sessionId={base.id}
        groupName={group?.name ?? groupKey}
        group={groupKey}
        changes={sessionChanges}
        git={gitStatus}
        onBack={showOverview}
        onOpenFile={(entryKey: string, path: string): void => {
          openGitPageFile(groupKey, entryKey, path);
        }}
        onChanged={onChanged}
      />
    );
  }

  function renderOverview(): ReactElement {
    return (
      <>
        <FilesOverview
          key={reachKey(target)}
          groups={groups}
          scope={scope}
          heading={reachHeading}
          notes={reachNotes}
          commitsByGroup={commitsByGroup}
          looseCount={looseCount}
          behindByGroup={behindByGroup}
          untrackedBefore={shownChanges?.untrackedBefore ?? null}
          plainFolders={shownChanges?.plainFolders ?? NO_FOLDERS}
          onOpenGit={openGit}
          initialTop={selection.overviewTop}
          onScrollTop={(top: number): void => {
            update({ overviewTop: top });
          }}
          history={
            <HistoryList
              history={history}
              error={historyError}
              sessionFilter={sessionFilter}
              scope={scope}
              isMultiGroup={groups.length > 1}
              openCommits={selection.openCommits}
              onToggleCommit={toggleCommit}
              onFilterSession={(sessionId: string): void => {
                setReach({ kind: 'session', id: sessionId });
              }}
              onOpenFile={openHistoryFile}
            />
          }
        />
      </>
    );
  }

  const isHome: boolean = selection.open === null;
  const reachLabel: string = choiceLabel(choice, context);
  const reachHeading: string =
    choice.kind === 'session' ? reachLabel.replace('Diese Session · ', 'Session ') : reachLabel;
  const reachNotes: string[] = [
    folderSessionId !== null && isDefaultReach
      ? folderReachNote(folders.length)
      : REACH_TEXT[target.reach],
  ];
  const untrackedBefore: number | null = shownChanges?.untrackedBefore ?? null;
  if (untrackedBefore !== null) {
    reachNotes.push(trackedSinceText(untrackedBefore));
  }
  return (
    <div className="files-view" onKeyDown={handleKeyDown}>
      {hasRepositories && (
        <FilesToolbar
          reachLabel={reachLabel}
          isReachChanged={!isDefaultReach}
          isPickerOpen={isPickerOpen}
          picker={
            isPickerOpen && (
              <ReachPicker
                options={reachOptions(context)}
                selected={choice}
                onSelect={setReach}
                onClose={(): void => {
                  setPickerOpen(false);
                }}
              />
            )
          }
          folders={
            folderSessionId !== null && (
              <FoldersButton sessionId={folderSessionId} folders={folders} />
            )
          }
          search={
            <FileSearch
              groups={groups}
              trees={trees}
              query={selection.query}
              onQuery={(query: string): void => {
                update({ query });
              }}
              onActivate={loadAll}
              focusRequest={selection.focusSearch}
              focusDone={selection.focusDone}
              onFocusHandled={markSearchFocusHandled}
              onSelect={openSearchHit}
            />
          }
          onTogglePicker={(): void => {
            setPickerOpen(!isPickerOpen);
          }}
          onResetReach={(): void => {
            setReach(null);
          }}
          scope={scope}
          onScope={(next: ChangeScope): void => {
            update({ scope: next });
          }}
          fileCount={fileCount}
          added={added}
          deleted={deleted}
        />
      )}
      <div className="files-view__body" data-pane={selection.pane}>
        <div className="files-view__left" style={treeWidthStyle(treeWidth.width)}>
          {hasRepositories && (
            <>
              <button
                type="button"
                className={`files-view__home${isHome ? ' files-view__home--on' : ''}`}
                aria-current={isHome ? 'page' : undefined}
                onClick={showOverview}
              >
                <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true">
                  <circle
                    cx="7"
                    cy="7"
                    r="5.5"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.3"
                  />
                  <path
                    d="M7 4v3.2l2 1.3"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.3"
                    strokeLinecap="round"
                  />
                </svg>
                <span className="files-view__home-label">Übersicht · Verlauf</span>
                <span className="files-view__home-count">
                  {commitTotal === null ? '… Commits' : `${formatCount(commitTotal)} Commits`}
                </span>
              </button>
              <div className="files-view__left-head">
                <FilesSegment
                  label="Umfang des Baums"
                  options={modeOptions}
                  value={mode}
                  onChange={(next: FilesMode): void => {
                    update({ mode: next });
                  }}
                />
                <span className="files-view__spacer" />
                <button
                  type="button"
                  className="files-button files-button--small files-button--quiet"
                  title={expandTitle}
                  aria-label={expandTitle}
                  onClick={(): void => {
                    setExpanded(expandAllKeys(groups));
                  }}
                >
                  <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true">
                    <path
                      d="M4 5.5l3-3 3 3M4 8.5l3 3 3-3"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="1.4"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                </button>
                <button
                  type="button"
                  className="files-button files-button--small files-button--quiet"
                  title="Alle Ordner einklappen"
                  aria-label="Alle Ordner einklappen"
                  onClick={(): void => {
                    setExpanded(collapseAllKeys(groups));
                  }}
                >
                  <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true">
                    <path
                      d="M4 2.5l3 3 3-3M4 11.5l3-3 3 3"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="1.4"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                </button>
              </div>
            </>
          )}
          {renderTree()}
        </div>
        <ResizeHandle edge="end" label="Breite der Dateiliste" {...treeWidth.handleProps} />
        <div className="files-view__detail" data-resize-fill>
          {renderDetail()}
        </div>
      </div>
    </div>
  );
}
