# 090 — Ansicht „Dateien“: ein Baum je Repository, drei Reichweiten, Verlauf je Session

**Status:** angenommen (Kern und Oberfläche umgesetzt) · **Datum:** 2026-12-04 · Taiga 291, Epic „0.83.0“ · Migration 50 (Vergleichsschlüssel, nur Linux und macOS) · Quelle: Upstream-ADR 067 (dort „Dateien-Ansicht“)

## Kontext

Der Reiter „Changes“ zeigt je Checkout einen eigenen Block (Haupt-Checkout, jeder Ticket-Worktree, jedes innere Repository) und darin nur die geänderten Dateien. Wer nachvollziehen will, was ein Vorhaben geändert hat, sieht weder die Umgebung einer Änderung noch, welche Session sie wann gemacht hat, und liest Worktree-Ordnernamen statt eines Gesamtbilds. Upstream hat das gelöst (dort ADR 067, dessen Nummer im Fork für die Werkzeug-Retro vergeben ist). Der Fork übernimmt die Funktion und passt sie an drei Stellen an: die Reichweite „Umsetzung“ ([ADR 014](014-changes-je-session.md), Nachtrag), die Sprint-Sessions ([ADR 084](084-sprint.md)) und die Fernsteuerung ([ADR 059](059-remote-sessions.md)).

## Entscheidung

- Der Reiter „Dateien“ ersetzt „Changes“ in Session, Übersicht und Umsetzung. Feature `files` in allen Schichten; die Changes (`changes_load`, `changes_file_diff`, `changes_file_lines`) bleiben die Quelle der Änderungen und der Diffs und unverändert.
- **Ein Knoten je Repository.** `Source` und `RepositoryChanges` tragen `group`, `group_name` und `is_main`; die Oberfläche legt Einträge gleicher Gruppe zusammen. Worktree-Ordnernamen erscheinen nur noch auf der Git-Seite, wo Git-Befehle je Checkout wirken. Der **Anker** einer Gruppe ist der Eintrag mit der jüngsten Änderung, ohne Änderungen der Haupt-Checkout; sein Ordner liefert den Baum „Alle Dateien“ und den Inhalt unveränderter Dateien.
- **Baum „Alle Dateien“** (`files_tree`) aus `git ls-files` (versioniert und neu) plus ignorierte Einträge aus `git status --ignored`; ein ignorierter Ordner mit eigenem `.git` entfällt. Ein ignorierter Ordner wird erst beim Aufklappen gelesen (`files_ignored_children`).
- **Dateiinhalt** (`files_read`) als Text, Bild, binär, zu groß oder fehlend. Jeder Pfad aus der Oberfläche wird nach dem Auflösen symbolischer Links gegen den Ordner des Eintrags geprüft (`files::checked_path`). Der Fork ergänzt Größe und Zeit: `FileContent::Text` trägt `bytes`, jede Variante außer `Missing` trägt `modifiedAt` (ms seit 1970, fehlt, wenn das Dateisystem sie nicht nennt); damit zeigt der Kopf der Datei beides auch für Repository-Dateien.
- **Verlauf aus `session_commits`** (`files_history`): je Session ihre Commits mit Betreff, Zeit und Dateien. Ein Commit, der in keinem Eintrag zwischen Basis und `HEAD` liegt, steht nur im Verlauf (mit Diff, `files_commit_diff`), nicht im Baum; ein nicht mehr vorhandener wird gezählt. (geändert, siehe Nachtrag 0.83.1)
- **VS Code** öffnet `files_open_in_editor` (mit Zeile) über `vs_code_command`: `code` bzw. unter Windows `code.cmd` direkt, nie über `cmd /C` und nie über `Command::new` (`clippy.toml`).
- **Dateilinks im Chat** ([ADR 023](023-dateiverweise-im-chat.md)): `file_link_resolve` sagt, wohin ein Link führt (`view` mit Schlüssel, Pfad und optionaler Zeile, `external`, `name`), und öffnet nichts. HTML und PDF gehen weiter ins Standardprogramm; die Sicherheitsgrenze von ADR 023 bleibt.
- Die Leiste „Dateibaum“ heißt `PanelId::FilesTree`; die Speicherschlüssel `panel_width.changes_tree` und `panel_collapsed.changes_tree` bleiben ([ADR 056](056-verschiebbare-leisten.md), Nachtrag).
- Dateien bearbeiten bleibt ausgeschlossen: Die Ansicht liest nur und öffnet auf Wunsch VS Code.

## Reichweiten

`ChangesReach { Session, Implementation, Project }` bleibt. Der Standard je Ort ist wie in „Changes“ (Entscheidung des Nutzers 2026-12-04): in der Session die Session, in der Übersicht das Vorhaben, in der Umsetzung die Umsetzung; die Oberfläche bietet einen Wähler statt Upstreams Session-Filter (Abschnitt „Oberfläche“).

| Befehl | Reichweite |
|---|---|
| `files_tree`, `files_ignored_children`, `files_read`, `files_commit_diff`, `files_open_in_editor`, `file_link_resolve` | immer `Project`: ein Schlüssel eines Eintrags ist von der Reichweite unabhängig, jeder Eintrag des Vorhabens ist lesbar, gleich aus welcher Session er stammt |
| `files_history(reach)` | `Session` nur die Session; `Implementation` die Stationen und Rückfragen derselben Umsetzung (ohne Umsetzung derselbe Fehler wie `changes_input`); `Project` alle Sessions des Zuhauses (`home_members`, also auch Sprint-Sessions) |
| „Geändert“ | weiter `changes_load(reach)` |

`files_history` und `changes_input` wählen die Sessions mit derselben Regel (`implementation_members`, `home_members`); eine zweite Kopie gibt es nicht.

## Vergleichsschlüssel und Migration

`changes::attribution::normalize_path` schrieb auf jedem System klein und mit `\`. Unter Linux und macOS sind `Readme.md` und `README.md` zwei Dateien und `\` ein Namenszeichen; die Ansicht braucht dort echte Pfade. Seit dieser Änderung bleibt der Schlüssel dort unverändert (ohne `/` am Ende, die Wurzel ist `/`), unter Windows bleibt alles wie bisher; wer Ordner im Schlüssel abgrenzt, nimmt `NORMALIZED_SEPARATOR`.

Gespeichert ist der Schlüssel nur in `session_files.path`. Ohne Umbau fände keine alte Session ihre geschriebenen Dateien mehr. **Migration 50** (`050_session_files_keys.sql`, ohne Schemaänderung, sie hält den Platz in der Liste) ruft deshalb nach ihrem Skript, in derselben Transaktion und nur unter Linux und macOS, `session_files::rekey_to_file_system` auf (Hook wie bei den Kanten, [ADR 061](061-constraint-ablaeufe.md)):

- Je Zeile `\` → `/`, dann Bestandteil für Bestandteil ab `/` die Schreibung vom Dateisystem: der genaue Treffer im Ordner zuerst, sonst der eine Treffer ohne Rücksicht auf die Schreibung. Bei zwei Treffern oder keinem bleibt der Rest, wie er war (klein, mit `/`): eine nicht mehr vorhandene Datei verliert nichts, sie findet nur kein Gegenstück mehr.
- Fallen zwei Zeilen einer Session auf denselben Schlüssel, gilt `touched_at` = das spätere und `first_touched_at` = das frühere (ein fehlender Wert zählt nicht).
- Jeder Ordner wird einmal gelesen, nicht je Zeile; die Zugriffe auf das Dateisystem hängen an der Zahl der Ordner. Je Zeile laufen drei SQL-Anweisungen. Gemessen an der echten Tabelle eines Entwicklungsrechners: 2915 Zeilen in 0,14 s.
- Bestehende Migrationsdateien bleiben unverändert.

## Kommentare

`comment_folders` löst den Ordner eines Review-Kommentars über die Reichweite `Project` auf (bisher `Session`). `Project` ist eine Obermenge von `Session`; ein Kommentar, der in der Session auflösbar war, bleibt es, und einer an einer Datei einer anderen Session des Vorhabens wird erst jetzt auflösbar. Ordner werden nie gespeichert, es gibt nichts zu migrieren. Der Arm für externe Artefakte bleibt. Kommentieren ([ADR 015](015-changes-review.md)) ist in jeder Reichweite erlaubt, sobald eine Session als Ziel feststeht; im Diff eines einzelnen Schritts nicht (seine Zeilennummern gehören zu einem alten Stand).

## Zugriff

Jeder neue Befehl hat genau eine Klasse in `remote/access.rs` ([ADR 059](059-remote-sessions.md), Critical Rule 5): `files_tree`, `files_ignored_children`, `files_read`, `files_history`, `files_commit_diff` und `file_link_resolve` sind `HostRead` mit `IdKind::Session`, ein Gast sieht also, was er heute in „Changes“ sieht. `files_open_in_editor` ist `NeverGuestOpen` mit `IdKind::Session`: Es startet ein Programm auf dem Host. Der Test `every_command_in_lib_rs_has_exactly_one_class` hält das fest.

## Einhängepunkte für #105 und #292/#387

- **#105 (Ordner je Session), erfüllt durch [ADR 094](094-ordner-je-session.md):** Die Reichweite `Session` ist der Einhängepunkt. `changes_input(Session)` und `files_history(Session)` kennen genau die Ordner einer Session; ein Ordner je Session ändert, welche Einträge `sources::sources` für sie baut, nicht die Befehle der Ansicht.
- **#292 Stufe 2 und #387 (Dateien ohne Repository, Session-Dateien):** Der Einhängepunkt ist der Baum je Repository. Eine Gruppe (`group`, `groupName`) ist ein Knoten der Oberfläche; Dateien ohne Repository kommen als weitere Knoten neben den Repository-Knoten hinzu, mit einem eigenen Schlüssel und Ordner, den `entry_dir` auflöst (`checked_path` gilt dort wie überall). Ein einzelner Knoten im Baum öffnet über dieselben Befehle `files_read` und `files_open_in_editor`. Die Session-Dateien sind eine Ausnahme: Sie lesen über den absoluten Pfad mit `session_file_read` (und öffnen mit `file_open_in_editor`), nicht über `entry_dir`, weil „Weitere Orte“ außerhalb jedes Eintrags liegt; der Knoten „Session-Dateien“ hängt dafür an keiner Reichweite ([ADR 091](091-betrachter.md), Nachtrag Stufe 2, Abschnitt „Oberfläche“).

## Oberfläche

Entwurf: `docs/design/2026-12-04_dateien/` (zeigt, was der Fork anders macht; der Rest folgt dem Entwurf von Upstream). Feature `src/features/files/`, Zustand `src/stores/files.ts` (Auswahl je Ansicht, nur solange die App läuft, Schlüssel `session:|project:|implementation:<id>`).

- **Reiter „Dateien“** in Session, Übersicht und Umsetzung, an der Stelle des bisherigen Reiters „Changes“, mit dessen Zähler (die geänderten Dateien der Reichweite des Ortes). In der Übersicht und der Umsetzung gibt es ihn mit mindestens einem Repository.
- **Reichweiten-Wähler** (`ReachPicker`) statt Upstreams Session-Filter: „Ganzes Vorhaben“, je Umsetzung mit Anker „Umsetzung · <Name>“, je Session mit Repository „#n Name“ (jüngste zuerst). Der Standard je Ort steht in `filesReach.ts`: Session → diese Session, Übersicht → ganzes Vorhaben, Umsetzung → diese Umsetzung; er trägt im Wähler „Standard hier“. Die Wahl gilt je Ansicht, wird nicht gespeichert und fällt auf den Standard zurück, wenn ihr Ziel verschwindet (Selbsttest `filesReach.selftest.ts`).
- **Wer liest was:** Die Standard-Reichweite lädt `App` wie bisher (`changes`, auch für Zähler und Übersicht); jede andere Wahl lädt die Ansicht selbst über den Anker (`implementationAnchor` bzw. die gewählte Session). Bäume, Diffs und Verlauf lesen über denselben Anker; „Alle Dateien“ ist von der Reichweite unabhängig.
- **Hinweise** aus `changesScope.ts` bleiben: `REACH_TEXT` und „Erfasst seit …“ in der Übersicht, `FOREIGN_TEXT` im Diff.
- **Leiste** `usePanelWidth('filesTree')`, keine neue Leiste. Ein gemerkter Spiegel im `localStorage` mit dem alten Namen `changesTree` wird beim Lesen übersetzt.
- **Datei ansehen** (`FileViewer`): Kopf mit Pfad (Teile klappen den Ordner im Baum auf), Zustand, „Änderung · Ganze Datei“, Fassungen und Schritten (aus dem Verlauf der gewählten Reichweite; ein Schritt öffnet seinen Diff über `files_commit_diff`), Sprung von Stelle zu Stelle (`stopNavigation.ts`). Zustände Bild, Binärdatei, zu groß, gelöscht. Mit gewählter Session öffnet „Änderung“ mit deren jüngstem Schritt.
- **Größe und Zeit** der Datei stehen im Kopf auch für Dateien des Repositorys, nicht nur für geänderte: aus `FileContent.bytes` und `modifiedAt` (Ansicht „Änderung“ liest dafür die Datei ebenfalls).
- **Kommentare:** `DiffView` bekommt statt eines Schalters die Ziel-Session (`commentSessionId`). Sie ist im Ort Session die Session selbst, sonst die gewählte Session, sonst keine (nur lesen). Gesammelte Kommentare der Ziel-Session, ohne sie die der lesenden Session, bleiben in jeder Reichweite zu sehen. Im Diff eines Schritts gibt es keine Kommentare.
- **In VS Code öffnen** geht über `files_open_in_editor` (mit der Zeile oben in der ganzen Datei) und ist für Gäste verborgen: der Editor ginge am Bildschirm des Hosts auf.

- **Dateisuche** (Strg P, `FileSearch`, `searchFiles.ts`): aus jeder Ansicht des Vorhabens mit Repository springt das Kürzel in „Dateien“ des Ortes und setzt den Fokus ins Suchfeld; das Terminal lässt `p` durch. Gesucht wird in den Bäumen aller Repositories (beim ersten Fokus geladen); ein Treffer klappt seine Ordner auf, bei einer unveränderten Datei wechselt der Baum auf „Alle Dateien“.
- **Dateilinks** (`FileLink`, `openFromLink.ts`): Die Beschriftung kommt von `file_link_resolve`, nicht von der Endung („In Dateien öffnen“, „Im Standardprogramm öffnen ↗“, „Datei suchen“); gefragt wird beim ersten Zeigen oder Fokus, je Session und Pfad einmal. Ein Link in einem Popup des Dashboards wechselt zur Session des Popups und öffnet dort „Dateien“.
- **Dateilinks außerhalb der Repositories:** Ein Link auf eine Session-Datei öffnet sie im Knoten „Session-Dateien“, ein Link in `.artefakte` wählt die Datei in „Artefakte“ ([ADR 091](091-betrachter.md), Nachtrag Stufe 2, „Oberfläche“).
- **Ohne Repository** zeigt der Reiter „Dateien“ in Session und Übersicht nur die Session-Dateien (schlanke Form), sobald das Vorhaben eine hat; in der Umsetzung gibt es ihn weiter nur mit Repository.
- **Git-Seite** (`GitPage`): „Git“ am Repository-Knoten oder die Zeile der Übersicht öffnet rechts je Eintrag Git-Leiste, Dateiliste mit allen Git-Zeilen und Verlauf, mit den Bausteinen des Forks (`GitLockHint`, `GitOperationRow`, `useGitActions`); die Sperre bei Fernsteuerung gilt unverändert. Sie gibt es nur im Ort Session; hat die Session im Knoten nicht gearbeitet, sagt die Seite es. Die Pille in der Kopfzeile führt auf „Dateien“, `/changes` heißt `/files`.
- **Reiter „Changes“ entfällt** samt seiner Leiste, Übersicht und seinem Zustand; Diff, Dateibaum der Git-Seite und die Hinweise aus `changesScope.ts` bleiben in `features/changes/`. Erwähnungen der Changes-Ansicht in Code und Doku sind auf „Dateien“ umgestellt; Archiv, Entwürfe und das Konzept bleiben als Geschichte stehen.
- **Gäste:** Bei „Zu groß“ fehlt für Gäste der Hinweis auf VS Code, weil ihnen der Knopf verborgen ist.

## Folgen

- Lose Commits fehlen im Baum und in den Kennzahlen; die Übersicht nennt ihre Zahl.
- Der Baum „Alle Dateien“ zeigt den Ordner des Ankers; bei zwei offenen Linien ist das die zuletzt geänderte.
- Je aufgeklapptem Repository läuft mit jedem Nachladen der Changes ein `git ls-files` und ein `git status --ignored`.
- Die Suche findet nur Dateinamen und Pfade.
- Pfade im Kern werden unter Linux und macOS nicht mehr klein verglichen; wer einen Schlüssel von Hand schreibt, nimmt `normalize_path`.
- Eine Datenbank, die Migration 50 durchlaufen hat, trägt echte Pfade; eine ältere Version der App versteht sie nicht mehr als eigene Dateien (die App meldet ohnehin, dass die Datenbank von einer neueren Version stammt).

## Löst ab

In [ADR 015](015-changes-review.md) „Kommentieren nur in der Changes-Ansicht einer Session“ (jetzt: in der Ansicht „Dateien“, in jeder Reichweite); in [ADR 023](023-dateiverweise-im-chat.md) „Ein Klick … öffnet die Datei mit dem Standardprogramm“ für alles außer HTML und PDF; in [ADR 056](056-verschiebbare-leisten.md) die Leiste „Dateibaum der Changes“.

## Nachtrag 0.83.1 (Taiga 434)

Die Nacharbeiten zu 0.83.0 ändern diese Punkte; was hier nicht steht, gilt wie oben.

- **Verworfene Commits.** Ein Commit aus `session_commits`, den kein Ref erreicht (nach Reset, Amend oder Rebase), ist verworfen („Verworfener Commit“ im Glossar). Er fällt aus dem Verlauf, auch aus den Schritten und den Zählungen, und wird gezählt: Unter dem Verlauf steht „1 verworfener Commit ausgeblendet“ oder „n verworfene Commits ausgeblendet“, wie bei den nicht mehr vorhandenen. Lose Commits auf einem anderen Branch bleiben sichtbar.
- **Zähler.** Der Zähler der Dateien zählt jeden Pfad je Repository einmal, auch wenn mehrere Einträge ihn ändern.
- **Lose Commits.** Die Übersicht nennt die Zahl der losen Commits, wie „Folgen“ es verspricht. Im Baum und in den Kennzahlen fehlen sie weiter.
- **Commits in der Übersicht.** „Commits“ in der Übersicht und in der Zeile „Codebasis“ kommen aus den Changes (`commitCount` je Eintrag), nicht aus dem Verlauf.
- **Farbe.** Es gibt das Token `--color-red-700` (#be332c). Im hellen Schema zeigt `--color-diff-del-fg` darauf und erreicht auf jedem Zeilenzustand 4,5:1; der Spiegel in `shell.html` zieht mit. Das dunkle Schema bleibt. Offen: „+n“ (`--color-green-700`) liegt auf Hover und Auswahl unter 4,5:1.
- **Bleibt, wie oben festgelegt.** Die Suche findet nur Namen und Pfade, auch nicht den Inhalt (Punkt „Dateisuche“ und „Folgen“). Jedes Repository hat einen Knoten im Baum, die Zweige stehen im Kopf (siehe auch O8 in [ADR 094](094-ordner-je-session.md)).
