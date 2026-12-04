// Selbsttest der Zeilen des Knotens „Session-Dateien“: `node src/features/files/buildSessionRows.selftest.ts`
// (`pnpm selftest`, ADR 091 Nachtrag Stufe 2). Je Fall `PASS`/`FAIL`, Fehler bei einem Fehlschlag. Node streicht
// die Typen; die geprüfte Datei hat nur einen Laufzeit-Import.
import type { SessionFile } from '../../lib/bindings/SessionFile.ts';
import type { SessionFileGroup } from '../../lib/bindings/SessionFileGroup.ts';
import type { SessionFilesListing } from '../../lib/bindings/SessionFilesListing.ts';
import {
  buildSessionRows,
  defaultSessionExpanded,
  isLinkedOnly,
  sessionRevealKeys,
} from './buildSessionRows.ts';
import type { SessionRow } from './buildSessionRows.ts';
import { findSessionFile } from './resolveLink.ts';

let failed = 0;
function check(name: string, ok: boolean): void {
  if (!ok) {
    failed += 1;
  }
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}`);
}

function file(over: Partial<SessionFile> & Pick<SessionFile, 'name' | 'origin'>): SessionFile {
  const folder: string = over.folder ?? '';
  return {
    path: `/w/${over.origin}/${folder}/${over.name}`,
    folder,
    written: true,
    linked: false,
    bytes: 10,
    kind: 'text',
    viewer: false,
    executable: false,
    ...over,
  };
}

function group(
  sessionId: string,
  number: number,
  files: SessionFile[],
  over: Partial<SessionFileGroup> = {},
): SessionFileGroup {
  return {
    sessionId,
    number,
    name: `Session ${String(number)}`,
    files,
    truncated: false,
    errors: [],
    ...over,
  };
}

const FAR = '/home/x/notizen';
const own: SessionFileGroup = group('s7', 7, [
  file({ name: 'bericht.pdf', origin: 'scratchpad' }),
  file({ name: 'a.txt', origin: 'scratchpad', folder: 'logs/tief' }),
  file({ name: 'ausgabe.txt', origin: 'cliScratchpad' }),
  file({ name: 'plan.md', origin: 'elsewhere', folder: FAR, written: false, linked: true }),
  file({ name: 'stand.md', origin: 'elsewhere', folder: FAR }),
]);
const other: SessionFileGroup = group('s6', 6, [file({ name: 'x.txt', origin: 'scratchpad' })], {
  truncated: true,
  errors: ['Scratchpad Kommandozeile: nicht lesbar', 'Der Ordner der Session fehlt'],
});
const listing: SessionFilesListing = { groups: [own, other] };

/** Alles aufgeklappt: Knoten, beide Gruppen, ihre Orte und jeder Ordner bis zu den Dateien. */
function allOpen(groups: readonly SessionFileGroup[]): Set<string> {
  const keys = new Set<string>(defaultSessionExpanded(null));
  for (const entry of groups) {
    for (const item of entry.files) {
      sessionRevealKeys(entry.sessionId, item).forEach((key: string) => keys.add(key));
    }
    // Ein Ort ohne Dateien, nur mit Fehler, ist durch keine Datei erreichbar.
    for (const origin of ['scratchpad', 'cliScratchpad', 'elsewhere']) {
      keys.add(`sf|${entry.sessionId}|${origin}`);
    }
    keys.add(`sf|${entry.sessionId}`);
  }
  return keys;
}

function build(
  expanded: ReadonlySet<string>,
  ownSessionId: string | null,
  over: Partial<Parameters<typeof buildSessionRows>[0]> = {},
): SessionRow[] {
  return buildSessionRows({
    listing,
    error: null,
    isLoading: false,
    expanded,
    ownSessionId,
    ...over,
  });
}

function labels(rows: readonly SessionRow[], kind: SessionRow['kind']): string[] {
  return rows.flatMap((row: SessionRow): string[] => {
    if (row.kind !== kind) {
      return [];
    }
    if (row.kind === 'sfPlace' || row.kind === 'sfFolder') {
      return [row.label];
    }
    return row.kind === 'sfFile' ? [row.file.name] : [];
  });
}

const full: SessionRow[] = build(allOpen(listing.groups), 's7');

check(
  'Die Orte einer Gruppe stehen als Scratchpad, Scratchpad Kommandozeile, Weitere Orte',
  JSON.stringify(labels(full, 'sfPlace').slice(0, 3)) ===
    JSON.stringify(['Scratchpad', 'Scratchpad Kommandozeile', 'Weitere Orte']),
);
{
  const places: SessionRow[] = full.filter(
    (row: SessionRow) => row.kind === 'sfPlace' || row.kind === 'sfFolder' || row.kind === 'sfFile',
  );
  const scratchpad: SessionRow[] = places.slice(1, 3);
  check(
    'Im Scratchpad steht ein Ordner vor den Dateien',
    scratchpad[0]?.kind === 'sfFolder' && scratchpad[1]?.kind === 'sfFile',
  );
}
check(
  'Eine Kette aus Ordnern mit je einem Unterordner ist eine Zeile',
  labels(full, 'sfFolder')[0] === 'logs / tief',
);
check(
  'Unter Weitere Orte steht der Ordner als ganzer Pfad',
  full.some((row: SessionRow) => row.kind === 'sfFolder' && row.farPath === FAR),
);
check(
  'Verlinkt ist eine Datei, die genannt, aber nicht geschrieben wurde',
  isLinkedOnly(file({ name: 'a', origin: 'elsewhere', written: false, linked: true })),
);
check(
  'Eine geschriebene und verlinkte Datei trägt die Marke nicht',
  !isLinkedOnly(file({ name: 'a', origin: 'elsewhere', written: true, linked: true })),
);
check(
  'Eine Datei im Scratchpad ohne Link trägt die Marke nicht',
  !isLinkedOnly(file({ name: 'a', origin: 'scratchpad' })),
);

const inSession: SessionRow[] = build(new Set(defaultSessionExpanded('s7')), 's7');
check(
  'Im Ort Session ist die eigene Gruppe offen und trägt die Marke',
  inSession.some(
    (row: SessionRow) =>
      row.kind === 'sfGroup' && row.group.sessionId === 's7' && row.open && row.isOwn,
  ),
);
check(
  'Im Ort Session sind ihre Orte offen',
  labels(inSession, 'sfPlace').includes('Scratchpad Kommandozeile'),
);
check(
  'Im Ort Session bleibt die andere Gruppe zu und ohne Marke',
  inSession.some(
    (row: SessionRow) =>
      row.kind === 'sfGroup' && row.group.sessionId === 's6' && !row.open && !row.isOwn,
  ),
);

const overview: SessionRow[] = build(new Set(defaultSessionExpanded(null)), null);
check(
  'Im Ort Übersicht sind alle Gruppen zu',
  overview.filter((row: SessionRow) => row.kind === 'sfGroup').length === 2 &&
    overview.every((row: SessionRow) => row.kind !== 'sfGroup' || !row.open),
);
check(
  'Im Ort Übersicht trägt keine Gruppe die Marke diese Session',
  overview.every((row: SessionRow) => row.kind !== 'sfGroup' || !row.isOwn),
);

check(
  'Der Kopf zählt Sessions und Dateien',
  full[0]?.kind === 'sfHead' && full[0].sub === '2 Sessions · 6 Dateien',
);
{
  const single: SessionRow[] = build(new Set(['sf']), null, {
    listing: { groups: [group('s1', 1, [file({ name: 'a', origin: 'scratchpad' })])] },
  });
  check(
    'Der Kopf nennt eine Session und eine Datei in der Einzahl',
    single[0]?.kind === 'sfHead' && single[0].sub === '1 Session · 1 Datei',
  );
}

check(
  'Eine gekürzte Gruppe trägt die Zeile Nur die ersten 2.000 Einträge',
  full.some(
    (row: SessionRow) => row.kind === 'sfNote' && row.text === 'Nur die ersten 2.000 Einträge',
  ),
);
{
  const errors: SessionRow[] = full.filter((row: SessionRow) => row.kind === 'sfError');
  check(
    'Jeder Fehlersatz steht als eigene Zeile',
    errors.length === 2 &&
      errors.some(
        (row: SessionRow) =>
          row.kind === 'sfError' && row.text.startsWith('Scratchpad Kommandozeile'),
      ),
  );
  const cliIndex: number = full.findIndex(
    (row: SessionRow) => row.kind === 'sfPlace' && row.key === 'sf|s6|cliScratchpad',
  );
  check(
    'Der Satz zu einem Ort steht unter diesem Ort, auch ohne Dateien',
    cliIndex >= 0 && full[cliIndex + 1]?.kind === 'sfError',
  );
}
check(
  'Ohne Liste und ohne Fehler gibt es keine Zeilen',
  build(new Set(['sf']), null, { listing: null }).length === 0,
);
{
  const rows: SessionRow[] = build(new Set(['sf']), null, { listing: null, isLoading: true });
  check(
    'Solange die Liste lädt, steht nur der Kopf',
    rows.length === 1 && rows[0]?.kind === 'sfHead' && rows[0].sub === 'werden gelesen …',
  );
}
check(
  'Ohne Gruppen gibt es keine Zeilen',
  build(new Set(['sf']), null, { listing: { groups: [] } }).length === 0,
);

{
  const winPath = (name: string): string => `C:\\Work\\${name}`;
  const listing: SessionFilesListing = {
    groups: [
      group('s2', 2, [file({ name: 'a', origin: 'elsewhere', path: winPath('Report.md') })]),
      group('s1', 1, [
        file({ name: 'a', origin: 'elsewhere', path: winPath('report.md') }),
        file({ name: 'b', origin: 'elsewhere', path: '/home/u/Notes.md' }),
      ]),
    ],
  };
  check(
    'Der genaue Pfad gewinnt vor dem Pfad in anderer Schreibweise, auch aus einer späteren Gruppe',
    findSessionFile(listing, winPath('report.md'))?.group.sessionId === 's1',
  );
  check(
    'Unter Windows zählen Groß-/Kleinschreibung und Trennzeichen nicht',
    findSessionFile(listing, 'c:/work/REPORT.md')?.group.sessionId === 's2',
  );
  check(
    'Bei zwei Treffern in der Schreibweise gewinnt die erste Gruppe',
    findSessionFile(listing, 'c:/WORK/Report.MD')?.file.path === winPath('Report.md'),
  );
  check(
    'Ein Pfad außerhalb von Windows unterscheidet die Schreibweise',
    findSessionFile(listing, '/home/u/notes.md') === null &&
      findSessionFile(listing, '/home/u/Notes.md')?.file.name === 'b',
  );
  check(
    'Ohne Eintrag in der Liste gibt es keinen Treffer',
    findSessionFile(listing, '/tmp/fehlt.md') === null,
  );
}

if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
