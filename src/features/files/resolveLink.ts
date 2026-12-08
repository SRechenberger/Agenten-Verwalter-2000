// Reine Entscheidung für einen Dateilink aus dem Chat; Selbsttest: `resolveLink.selftest.ts`. Nur Typ-Importe.
import type { LoadState } from './buildTreeRows.ts';
import type { RepoTree } from '../../lib/bindings/RepoTree.ts';
import type { SessionFile } from '../../lib/bindings/SessionFile.ts';
import type { SessionFileGroup } from '../../lib/bindings/SessionFileGroup.ts';
import type { SessionFilesListing } from '../../lib/bindings/SessionFilesListing.ts';
import type { PendingLink } from '../../stores/files.ts';

/** Ein Link, den „Dateien“ in den Bäumen der Repositories auflöst; Session-Dateien suchen in der Liste
 *  (`findSessionFile`). */
export type RepoPendingLink = Exclude<PendingLink, { kind: 'session' }>;

/** Eine Datei der Liste samt der Gruppe, unter der sie steht. */
export interface SessionFileMatch {
  group: SessionFileGroup;
  file: SessionFile;
}

const WINDOWS_PATH = /^(?:[a-z]:[\\/]|\\\\)/i;

/** Unter Windows zählen weder Groß-/Kleinschreibung noch die Richtung der Trennzeichen. */
export function comparablePath(path: string): string {
  return WINDOWS_PATH.test(path) ? path.replace(/\//g, '\\').toLowerCase() : path;
}

/** Die Datei in der Liste: erst mit dem genauen Pfad, dann in der Schreibweise des Systems. Führen mehrere
 *  Sessions sie, gewinnt die erste Gruppe (der Kern stellt die anfragende nach vorn). */
export function findSessionFile(
  listing: SessionFilesListing,
  path: string,
): SessionFileMatch | null {
  const files: SessionFileMatch[] = listing.groups.flatMap((group: SessionFileGroup) =>
    group.files.map((file: SessionFile) => ({ group, file })),
  );
  const wanted: string = comparablePath(path);
  return (
    files.find((match: SessionFileMatch) => match.file.path === path) ??
    files.find((match: SessionFileMatch) => comparablePath(match.file.path) === wanted) ??
    null
  );
}

/** Was von einem Repository-Knoten für die Auflösung gebraucht wird (`RepoGroup` erfüllt es). */
export interface LinkFile {
  variants: readonly { entryKey: string }[];
  shown: { entryKey: string };
}

export interface LinkGroup {
  entries: readonly { key: string }[];
  files: readonly { path: string }[];
  byPath: ReadonlyMap<string, LinkFile>;
  anchorKey: string;
}

/** Was „Dateien“ mit einem Dateilink aus dem Chat jetzt tun kann. `widen`: in der gezeigten Reichweite nicht zu
 *  finden, auf „Ganzes Vorhaben“ umschalten und erneut auflösen. */
export type LinkOutcome<G extends LinkGroup> =
  | { kind: 'wait' }
  | { kind: 'widen' }
  | { kind: 'open'; group: G; entryKey: string; path: string; line: number | null }
  | { kind: 'search'; name: string }
  | { kind: 'missing'; message: string };

function baseName(path: string): string {
  return path.slice(path.lastIndexOf('/') + 1);
}

function groupOfEntry<G extends LinkGroup>(groups: readonly G[], key: string): G | undefined {
  return groups.find((group: G) => group.entries.some((entry) => entry.key === key));
}

/** Der Eintrag, aus dem die Datei geöffnet wird: der genannte, wenn er die Datei geändert hat; sonst die gezeigte
 *  Fassung; ohne Änderung der genannte Eintrag. */
function entryKeyFor(group: LinkGroup, path: string, linkedKey: string): string {
  const file = group.byPath.get(path);
  if (file === undefined) {
    return linkedKey;
  }
  const own = file.variants.find((variant) => variant.entryKey === linkedKey);
  return own?.entryKey ?? file.shown.entryKey;
}

interface NameMatch<G extends LinkGroup> {
  group: G;
  path: string;
}

/** Alle Pfade im Vorhaben, die auf `name` enden; geändert und im Baum Bekanntes zählt einmal. */
function matchesByName<G extends LinkGroup>(
  name: string,
  groups: readonly G[],
  trees: ReadonlyMap<string, LoadState<RepoTree>>,
): NameMatch<G>[] {
  const matches: NameMatch<G>[] = [];
  for (const group of groups) {
    const paths = new Set<string>();
    const state: LoadState<RepoTree> | undefined = trees.get(group.anchorKey);
    if (state?.status === 'ready') {
      for (const file of state.value.files) {
        paths.add(file.path);
      }
    }
    for (const file of group.files) {
      paths.add(file.path);
    }
    for (const path of paths) {
      if (baseName(path) === name) {
        matches.push({ group, path });
      }
    }
  }
  return matches;
}

function isSettled(group: LinkGroup, trees: ReadonlyMap<string, LoadState<RepoTree>>): boolean {
  if (group.anchorKey === '') {
    return true;
  }
  const state: LoadState<RepoTree> | undefined = trees.get(group.anchorKey);
  return state !== undefined && state.status !== 'loading';
}

/** Entscheidet für einen gemerkten Dateilink; bei `wait` später mit neuem Stand erneut aufrufen. `isWholeProject`:
 *  die gezeigten Gruppen sind schon die des ganzen Vorhabens; sonst führt ein Fehlschlag zu `widen`, nicht zu
 *  `missing` (Schlüssel und Namen gelten vorhabenweit, die gezeigte Reichweite kann enger sein). */
export function resolvePendingLink<G extends LinkGroup>(
  pending: RepoPendingLink,
  groups: readonly G[],
  trees: ReadonlyMap<string, LoadState<RepoTree>>,
  isWholeProject: boolean,
): LinkOutcome<G> {
  if (pending.kind === 'view') {
    const group: G | undefined = groupOfEntry(groups, pending.key);
    if (group === undefined) {
      if (!isWholeProject) {
        return { kind: 'widen' };
      }
      return { kind: 'missing', message: `Datei nicht gefunden: ${pending.path}` };
    }
    return {
      kind: 'open',
      group,
      entryKey: entryKeyFor(group, pending.path, pending.key),
      path: pending.path,
      line: pending.line,
    };
  }
  if (!groups.every((group: G) => isSettled(group, trees))) {
    return { kind: 'wait' };
  }
  const matches: NameMatch<G>[] = matchesByName(pending.name, groups, trees);
  const [only] = matches;
  if (only === undefined) {
    if (!isWholeProject) {
      return { kind: 'widen' };
    }
    return { kind: 'missing', message: `Datei nicht gefunden: ${pending.name}` };
  }
  if (matches.length > 1) {
    return { kind: 'search', name: pending.name };
  }
  return {
    kind: 'open',
    group: only.group,
    entryKey: entryKeyFor(only.group, only.path, only.group.anchorKey),
    path: only.path,
    line: null,
  };
}
