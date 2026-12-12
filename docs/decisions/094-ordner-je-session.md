# 094 — Ordner je Session

**Status:** angenommen (Taiga 105, Version 0.83.0; Migration 54) · **Datum:** 2026-12-06 · baut auf [ADR 014](014-changes-je-session.md), [ADR 090](090-dateien-ansicht.md) und [ADR 093](093-worktrees-je-vorhaben.md)

Umgesetzt sind der Kern (Tabelle, Prüfung, Registry, Befehle und die Changes), Werkzeug und Plan sowie die Oberfläche.

## Kontext

Die Changes einer Session zeigen nur, was sie selbst geändert hat (ADR 014): eigene Commits, vom Agenten geschriebene
Dateien. Arbeitet jemand anders im selben Worktree, etwa der Nutzer von Hand oder eine Station im Worktree der
Nachbar-Lane, fehlt das in der Ansicht „Dateien“. Seit ADR 093 führt der Verwalter die Worktrees eines Vorhabens, und ADR 090
hat die Reichweite `Session` als Einhängepunkt für Ordner je Session vorgesehen. Die Story fordert, dass eine Session
zusätzlich zu ihren eigenen alles in einem zugewiesenen Ordner zeigt.

## Optionen

**Bezugspunkt eines Ticket-Worktrees** (gegen was gemessen wird):

1. **Basis des Eintrags** (die Abzweigung vom Branch, aus dem der Worktree entstand). Gewählt.
2. **Zeitpunkt der Zuweisung.** Verworfen: Ein später zugewiesener Ordner zeigte nichts von dem, was dort schon liegt,
   und der Zeitpunkt überlebt keinen Neustart der Session.
3. **Nur Uncommittetes.** Verworfen: Commits der Lane, die im Ordner gearbeitet hat, blieben unsichtbar.

**Reichweiten:**

1. **Vereinigung der Ordner aller Sessions der Reichweite.** Gewählt: Die Reichweite Umsetzung zeigt die Ordner ihrer
   Stationen, das Vorhaben die Worktrees des Vorhabens.
2. **Nur die Ordner der angefragten Session.** Verworfen: Dieselbe Datei hätte je nach Reichweite einen anderen Eigentümer.

## Entscheidung

- **Zugewiesener Ordner (O1 bis O3):** ein absoluter Ordner, dessen Änderungen eine Session **zusätzlich** zu ihren
  eigenen zeigt. Für eine Datei `f` im Eintrag mit Ordner `D`, deren `D/f` gleich oder unter einem zugewiesenen Ordner
  liegt, zählt jeder Commit seit der Basis des Eintrags, der `f` ändert, als eigener, jede uncommittete Änderung
  (auch Untracked) als eigene, und `foreign` ist `false`. `commit_count` zählt die Commits, die eigen sind oder eine Datei
  in einem Ordner ändern. Alle übrigen Dateien behandelt der Verwalter wie bisher. Ohne Ordner ändert sich kein Ergebnis
  von `changes::load`.
- **Basis eines Ticket-Worktrees (O1):** Branch `B` ist `worktrees.base` der aktiven Zeile mit diesem Pfad, sonst der
  ausgecheckte Branch des Haupt-Checkouts. Gibt es `refs/remotes/origin/B`, ist die Basis `merge-base(HEAD, origin/B)`,
  sonst gilt `worktrees::ticket_base` wie bisher. Das gilt für jeden Ticket-Worktree-Eintrag in jeder Reichweite, auch ohne
  Ordner; Haupt-Checkout und innere Repositories behalten ihre Basis.
- **Einträge:** Liegt ein Ordner in einem Worktree eines Repositorys der Session, den `sources::sources` noch nicht baut,
  kommt seine Wurzel über denselben Weg wie die Dateien der Session in `discovered`. Ein optionaler Eintrag (inneres
  Repository), der einen Ordner enthält oder darin liegt, entfällt nicht; dort, wo `has_touched_under` entscheidet, zählt
  der Ordner wie eine geschriebene Datei.
- **Abgeleitet (E10):** Die Worktrees einer Session gelten automatisch als Ordner: bei einer Station ihr eigener
  (`access` `write` oder `read`), bei einer Nicht-Station jeder aktive Worktree ihres Vorhabens. Gelesen aus den Zeilen von
  `worktrees` und `implementation_stations`, nicht aus `git worktree list`. Sie sind nicht entfernbar. Sessions ohne
  Vorhaben haben keine.
- **Gespeichert (O4, O9):** Tabelle `session_folders` (`session_id`, `path`, `origin` `user|tool|plan`, `added_at`).
  `path` ist der geprüfte kanonische Pfad in der Form von `filesystem::display_path`; Doppelte erkennt
  `attribution::normalize_path`, ein schon gespeicherter Pfad behält seine Herkunft. Die Prüfung (`session_folders::check`,
  `check_planned`) lässt nur Pfade zu, die gleich oder unter einem Repository des Vorhabens oder unter
  `<Repository>-wt-<Name>` liegen, vor und nach `fs::canonicalize`; ein Link aus dem Vorhaben heraus fällt durch.
  Verglichen wird kanonisch auf beiden Seiten: `scope_paths` formt abgeleitete Ordner um, `changes` den Pfad des
  Eintrags (einmal je Eintrag), und ein Pfad, den `fs::canonicalize` nicht auflöst, bleibt, wie er ist. So zeigt ein
  Ordner auch dann etwas, wenn das Repository über einen Link oder Kurznamen eingetragen ist.
- **Eine Funktion (O5):** `SessionRegistry::change_folders` ist die einzige Stelle, die speichert (Befehl, Werkzeug,
  Stationsstart). Sie ist atomar: Scheitert ein Eintrag, ändert sich nichts, und der Fehler nennt den ersten. Der Befehl
  `session_folders_change` ist Klasse `HostWrite`, `session_folders` und `session_folders_start` Klasse `HostRead`; das Ereignis
  `session-folders://changed` mit `{ sessionId }` geht an Gäste der Session.
- **Kurznamen und Links:** Der Ort gilt in eingetragener oder kanonischer Form eines Repositorys; ein Link aus dem Vorhaben
  heraus fällt in `check` weiter durch. Die Basis eines Worktrees ordnet `worktrees::same_dir` zu (Kurzname, Link).

## Grenzen

- `files_history` zeigt weiter nur die Commits der Sessions; ein Ordner ändert den Verlauf nicht (O3). „Commits“ in der Übersicht zählt dagegen die Changes, nicht den Verlauf (siehe Nachtrag 0.83.1).
- Ein Ticket-Worktree ohne `origin/<B>` misst wie bisher ab dem Standard-Branch.
- Die Suche nach eigenen Commits (`changes/scan.rs`, `registry/commit_scan.rs`) misst Ticket-Worktrees weiter ab
  `worktrees::ticket_base`, ohne O1. Ihr Suchbereich ist dadurch größer als der der Changes; das Zeitfenster filtert
  danach, das Ergebnis bleibt gleich.
- Ein Ordner im Haupt-Checkout oder in einem Ordner ohne Git baut keinen neuen Eintrag; die Dateien darin kommen über den
  vorhandenen Eintrag des Repositorys.
- Die Prüfung verlässt sich auf das Dateisystem zum Zeitpunkt der Zuweisung; ein Link, der später auf einen anderen Ort
  zeigt, wird nicht neu geprüft.

## Werkzeug und Plan

**Werkzeug.** `verwalter_session_folders` (Eingabe `{ add?, remove? }`, beide optional) liest und ändert die Ordner der
eigenen Session des Aufrufers und ruft `change_folders` mit `FolderOrigin::Tool`; danach folgt `session-folders://changed`.
Ohne Argumente liest es nur. Es steht nicht in `is_read_only`, eine Nebenfrage ruft es also nicht, und es hat keinen
Kasten: Die Prüfung von `check` ist die Schranke. Die Antwort lautet „Ordner dieser Session:“ mit einer Zeile
`<Pfad> · <Herkunft>` je Ordner (`Nutzer`, `Agent`, `Plan`, `Worktree der Station`, `Worktree des Vorhabens`), ohne Ordner
„Diese Session hat keine zugewiesenen Ordner.“ Ein Fehler kommt mit der Meldung aus `change_folders`, ohne das Präfix
„Dateisystem:“. Das Thema `ordner` der Anleitung (ADR 092) beschreibt es.

**Feld im Plan.** `StationInput`, `StationPatch`, `StationRow` und `StationView` haben `folders` (Spalte
`implementation_stations.folders`, JSON-Liste, `NULL` ohne Feld). Es gilt nur an Agenten-Stationen (sonst die Meldung
„Abgelehnt: folders gilt nur für Agenten-Stationen …“). Je Eintrag prüft die Registry beim Anlegen und Ändern mit
`check_planned` gegen die Repositories des Vorhabens, ohne Dateisystem; ein Sprint hat keine, dort scheitert jeder
Eintrag. `edit` ersetzt die Liste, eine leere entfernt sie, und die Fix-Runde erbt sie (`Carried`). Beim Start ruft der
Verwalter nach `bind_station` für jeden Eintrag einzeln `change_folders(…, Plan)`: Ein Eintrag, der scheitert (etwa ein
Ordner, den es noch nicht gibt), kommt mit seiner Meldung ins Log der Session, die anderen werden übernommen, und die
Station startet. Die Beschreibungen von `implementation_create`, `implementation_edit` und `implementation_set_phases`
und das Thema `umsetzungen` nennen das Feld.

## Oberfläche

Der Mock liegt unter `docs/design/2026-12-06_ordner/` (O8: Der Baum bleibt ein Knoten je Repository).

- **Knopf „Ordner“** (`src/features/files/FoldersButton.tsx`) in `FilesToolbar` hinter dem Reichweiten-Wähler, nur im Ort
  Session und nur mit Repository. Er trägt die Zahl aller Ordner (ohne Ordner keine Zahl) und öffnet ein Klappfenster
  wie der Wähler der Reichweite: Erklärzeile, Gruppe „Zugewiesen“ (Pfad, Herkunft „du“, „Agent“ oder „Plan“, ×), Gruppe
  „Worktrees · automatisch“ (Herkunft „Worktree der Station“ oder „Worktree des Vorhabens“, Schloss statt ×), ohne
  Ordner der Satz „Keine Ordner. …“, unten „+ Ordner …“. Escape (Capture-Phase am `document`, danach der Fokus
  sichtbar am Knopf) und ein Klick daneben schließen es; eine Ablehnung steht nur bis dahin. Das Ende des Pfads bleibt
  sichtbar, der Anfang wird gekürzt (`shortFolderPath`, 40 Zeichen, die Trenner bleiben), und der volle Pfad steht im
  `title`.
- **Zuweisen und Entfernen** laufen über `session_folders_change` (Herkunft `user`). „+ Ordner …“ öffnet den
  Ordner-Dialog des Systems. Ein Fehler des Kerns steht mit seinem Satz als Zeile mit `role="alert"` im Klappfenster.
  Gäste sehen den Knopf; ihr Schreiben lehnt der Kern ab (Klasse C), und der Fehler erscheint dort.
- **Neuladen:** `useSessionFolders` liest die Liste und lädt sie bei `session-folders://changed` dieser Session neu. Danach
  laden die Changes der Reichweite und der Git-Zustand neu, und mit den Changes der Baum.
- **Hinweis der Reichweite** in der Standard-Reichweite des Ortes Session (`folderReachNote`): „… dazu alles in ihrem
  Ordner.“ (1), „… in ihren n Ordnern.“ (n > 1), ohne Ordner unverändert. Texte und Herkunft stehen rein in
  `folderTexts.ts` mit Selbsttest.
- **Start des Dialogs:** Der Dialog startet im Haupt-Checkout des ersten Repositorys der Session
  (`session_folders_start`, Wrapper `sessionFoldersStart`). Ohne Startordner öffnet GTK „Zuletzt verwendet“, und dort
  greift ein getippter Pfad (Strg L, Enter) nicht. Liefert der Befehl nichts oder scheitert er, öffnet der Dialog ohne
  Startordner.

## Folgen

- Die Worktrees einer Station gehören über E10 zu den Einträgen von `changes_input` und damit zu `file_links::roots(&input).allowed` und `viewer::allowed_roots`, auch wenn dort keine Session geschrieben hat (Test `a_folder_worktree_is_an_allowed_root_without_written_files`). Eine Datei im Worktree einer Station steht im Baum unter dem Eintrag des Worktrees, nicht im Knoten „Session-Dateien“. Das folgt aus [ADR 091](091-betrachter.md), Nachtrag Stufe 2, Auflösung Schritt 3 („im Repository-Eintrag“ vor „sonst in der Grenze“) und ist kein Fehler.
- Eine Session zeigt in den Changes aller drei Reichweiten, was in ihren Ordnern liegt, ohne dass ein Agent dort schrieb.
- Uncommittetes im Ordner zählt im Git-Bereich als eigen (O3): `changes::foreign_uncommitted` teilt `open_uncommitted`.
  Es fehlt in `GitEntryStatus.foreign`, und die Commit-Box hakt es vor.
- Ein Ticket-Worktree zeigt nur noch den Branch gegen `origin/<Basis>`, nicht gegen den lokalen Standard-Branch: Commits,
  die `origin/<Basis>` schon enthält, fallen aus seinen Einträgen.
- Die Migration (54, nach 053 `session_links` von Session-Dateien) legt `session_folders` an und die Spalte `implementation_stations.folders` für Lane
  `agenten`; der Abgleich mit `dev` hat sie von 053 auf 54 verschoben.

## Nachtrag 0.83.1 (Taiga 434)

Die Nacharbeiten zu 0.83.0 bestätigen oder ergänzen diese Punkte.

- **Verlauf und „Commits“.** Der Verlauf bleibt je Session (O3). „Commits“ in der Übersicht und in der Zeile „Codebasis“ zählen die Changes, auch die Commits der zugewiesenen Ordner ([ADR 090](090-dateien-ansicht.md), Nachtrag 0.83.1).
- **Reichweite „Umsetzung“ ohne den Master.** Sie besteht aus den Stationen und Rückfragen der Umsetzung, der Master gehört nicht dazu. Das bleibt so gewollt (ADR 090, „Reichweiten“): Die Ordner des Masters, abgeleitet aus allen Stationen, machten die Reichweite fast zum ganzen Vorhaben. Wer die Ordner des Masters sehen will, wählt seine Session oder das Vorhaben.
