# 093 — Worktrees je Vorhaben

**Status:** in Umsetzung (Taiga 385, Version 0.83.0; Migration 050, vorläufig) · **Datum:** 2026-12-04 · ersetzt [ADR 010](010-worktrees-durch-den-agenten.md)

Dieser Stand ist der Kern (Task 394, Lane `kern`). Rechte, Werkzeuge, das Feld im Plan und die Grenzen ergänzt Lane
`agenten`, „Überwachung und Karten“ Lane `karten`, „Oberfläche“ Lane `ui`.

## Kontext

Bisher legte der Agent Worktrees nach seinen Anweisungen selbst an (`git worktree add`), vom ausgecheckten Stand des
Haupt-Checkouts, und löschte sie, wann er wollte. Der Verwalter erkannte sie an Namen und Lage (`<repo>-wt-*`) und führte
nicht Buch. Das hatte drei Folgen:

- Ein Branch ging vom lokalen Stand aus, nicht von `origin/<Basis>`, und bekam über `git worktree add -b` leicht einen
  Upstream auf die Basis; ein späteres `git push` lief dann in die Basis.
- Niemand prüfte den Plattenplatz. Ein Worktree mit Build braucht 8 bis 34 GB; zehn gemergte Lanes füllten `/home`
  (Learning „merged-lane-worktrees-fill-disk“).
- Löschen war Sache des Agenten. Ein Worktree mit ungesicherter Arbeit ging verloren, ein gesicherter blieb liegen.

## Optionen

1. **Wie bisher, mit Hinweisen im Systemprompt.** Der Agent bleibt Herr der Worktrees. Verworfen: Es ändert nichts an
   den drei Folgen, nur an der Wahrscheinlichkeit.
2. **Der Verwalter legt an und löscht, der Agent bittet per Werkzeug.** Eine Funktion legt an (Werkzeug, Plan, Dialog),
   der Verwalter führt Buch in der Datenbank, misst den Platz vor dem Anlegen und löscht nur, was gesichert ist.
   Gewählt.
3. **Der Verwalter legt an, der Agent löscht selbst.** Verworfen: Das Löschen ist der Teil, der Arbeit kostet.

## Entscheidung

Option 2. Worktrees eines Vorhabens entstehen nur noch über den Verwalter, ein Agent bittet per Werkzeug (Lane `agenten`).
Der Kern, diese Lane, liefert das Anlegen, die Buchführung, das Freigeben, den Bestand, die Platzprüfung, die
Einstellungen und die Tauri-Befehle. Das bisherige `git_create_ticket_worktree` bleibt bis zur Lane `ui` bestehen.

Zahlen und Einheiten (D1): 1 GB sind 10⁹ Byte. Der Mindestbedarf je Worktree beträgt **10 GB** (heute 7,6 bis 8,2 GB je
Worktree samt Build), die Warnschwelle **30 GB frei**, der Prüftakt **5 Minuten**; alle drei sind Einstellungen
(`worktree_min_need_gb` 1 bis 1000, `worktree_warn_below_gb` 1 bis 10 000, `worktree_check_minutes` 1 bis 60). Dazu
`worktree_setup`: je Repository (Schlüssel `repositories.path`, bei einem inneren Repository sein Ordner) ein
Einrichtungsbefehl.

## Buchführung

Die Tabelle `worktrees` (Migration 050) führt eine Zeile je Worktree und behält sie nach dem Löschen: `released_at`
trennt aktive von freigegebenen. `UNIQUE(path) WHERE released_at IS NULL` hält einen Ordner höchstens einmal aktiv. Die
Zeile nennt Vorhaben, Repository (Haupt-Checkout oder inneres Repository), Ordner, Branch, Basis (ohne `origin/`; NULL
bei einem vorhandenen Branch und bei Bestand), Herkunft (`tool`, `plan`, `user`, `adopted`), die anlegende Session
(`created_by`, beim Nutzer NULL), die Bitte um Freigabe (`release_requested_at`, `release_requested_by`,
`release_reason`) und die letzte Messung (`size_bytes`, `measured_at`). Zeiten sind `REAL`, ms seit 1970.

`implementation_stations` bekommt `worktree` (die Angabe aus dem Plan als JSON) und `worktree_id`. Beide füllt Lane
`agenten`; der Kern liest `worktree_id`, um ein Freigeben zu verweigern, solange eine gestartete, nicht gemeldete
Station in dem Worktree arbeitet.

Der Zustand (`WorktreeState`) kommt aus Git und steht nicht in der Tabelle: `missing` (Ordner fehlt, verwaist),
`dirty_files` (Zeilen von `git status --porcelain`, Unversioniertes zählt, Ignoriertes nicht), `pushed`
(`origin/<Branch>` besteht und nichts liegt darüber), `unpushed_commits` (über `origin/<Branch>`, ohne ihn die Commits seit
dem Abzweig von `origin/<Basis>`) und `merged` (HEAD ist Vorfahr von `origin/<Basis>` oder der Gesamtdiff seit dem
Abzweig hat die Patch-ID (`git patch-id --stable`) eines Commits dort: ein Squash-Merge). Die Prüfung der Squash-Erkennung
geht höchstens 1000 Commits der Basis durch; ein Branch, dessen Basis weiter gelaufen ist, gilt dann als nicht gemergt,
nie fälschlich als gemergt. Was `origin/<Basis>` schon enthält, ist nicht in Gefahr: Ist `merged` wahr, zählt
`unpushed_commits` 0, sonst hielte ein Branch, dessen Remote-Zweig der Merge gelöscht hat, seine Commits für ungesichert.

Ein Git-Fehler macht den Zustand ungünstiger, nie günstiger: eine unlesbare Statusliste zählt als eine geänderte Datei,
ein unlesbarer Zählstand als ein Commit. `worktree_list` ruft kein `git fetch` auf (es liest die Remote-Zweige, wie sie
liegen) und misst keine Größe: `sizeBytes` kommt aus der Tabelle, die erste Messung entsteht beim Anlegen nach dem
Einrichten, das Nachmessen macht der Takt (Lane `karten`).

## Anlegen und Freigeben

**Anlegen** (`SessionRegistry::create_worktree`, eine Funktion für Werkzeug, Plan und Dialog):

1. Nur für ein Repository des Vorhabens mit Git; ein Ordner ohne Git ist ohne Worktree schreibbar und liefert den Fehler
   „<Name> hat kein Git; Ordner ohne Git sind ohne Worktree schreibbar.“
2. Ordner `<Elternordner>/<Ordnername des Repositorys>-wt-<Branch, „/“ durch „-“>`, bei einem inneren Repository im
   angehängten Ordner neben ihm; erlaubt sind nur die Zeichen von `is_folder_character`.
3. Basis: die genannte, sonst der ausgecheckte Branch des Haupt-Checkouts, bei losgelöstem HEAD der Standard-Branch
   (`git::default_branch`). Dann `git fetch origin`; ohne Remote `origin` ein Fehler.
4. Platz (siehe unten); reicht er nicht, entsteht nichts.
5. Branch: lokal vorhanden → `git worktree add <Ordner> <Branch>`; nur `origin/<Branch>` → `git worktree add -b <Branch>
   <Ordner> origin/<Branch>`; sonst neu mit `git worktree add --no-track -b <Branch> <Ordner> origin/<Basis>`. Das
   `--no-track` verhindert den Upstream auf die Basis.
6. Derselbe Ordner als aktiver Worktree dieses Vorhabens kommt unverändert zurück (idempotent). Gehört er einem anderen
   Vorhaben oder dem Bestand, oder ist er sonst belegt, ist es ein Fehler mit Grund.
7. Einrichten (D6): Ist für das Repository ein Befehl eingestellt, läuft er im neuen Ordner, ohne Shell, in Wörtern wie bei
   Befehls-Stationen (`"…"` hält Leerraum zusammen), mit 15 Minuten Zeitlimit. Er kommt nur aus den Einstellungen; eine
   Freigabeliste gibt es nicht. Scheitert er, bleibt der Worktree stehen, die Zeile entsteht, und der Fehler nennt Ordner,
   Exit und die letzten 20 Zeilen.

**Freigeben** (E3, `worktree_release` und `release_worktree`):

- Arbeitet eine gestartete, nicht gemeldete Station des Plans in dem Worktree, kommt „<Station> arbeitet noch darin.
  Freigeben geht erst nach ihrem Ende.“ Beim Archivieren entfällt die Prüfung, die Stationen sind dann abgebrochen.
- Vor jeder Prüfung läuft `git fetch origin`; scheitert er, sind `pushed` und `merged` falsch.
- **Sicher** heißt: sauber, `unpushed_commits` 0 und (`pushed` oder `merged`). Dann misst der Verwalter `size_bytes` und
  löscht (`git worktree remove`, nötigenfalls `--force` für Ignoriertes, auf Windows bei einem zu langen Pfad den Ordner
  selbst, danach `git worktree prune`). Den lokalen Branch löscht er nur bei `merged` (`git branch -D`); ein nur gepushter
  Branch bleibt.
- **Nicht sicher:** Der Nutzer ohne `force` bekommt `NotSafe` mit Dateien und nicht gepushten Commits (je höchstens 20
  Zeilen) und keine Karte (E16); mit `force` wird gelöscht und der Branch bleibt. Ein Agent bekommt `WaitsForUser`, der
  Verwalter setzt `release_requested_*`, und daraus entsteht die Karte „Worktree freigeben?“ (Lane `karten`).
- **Archivieren** gibt jeden aktiven Worktree des Vorhabens frei wie ein Agent: sichere werden gelöscht, unsichere
  bekommen die Bitte mit `release_requested_by` NULL. Das geschieht, wie das Aufräumen der App-Worktrees, erst nach dem
  Ende der Agenten. Ticket-Worktrees ohne Zeile bleiben unberührt.

**Bestand und verwaiste** (E14): Bestand sind `-wt-`-Ordner der Repositories des Vorhabens, die `git worktree list` kennt
und die keinen aktiven Eintrag haben; sie stehen in `ProjectWorktrees.unmanaged`, `worktree_adopt` übernimmt sie mit
Herkunft `adopted` und ohne Basis. Verwaist ist ein aktiver Eintrag, dessen Ordner fehlt (`state.missing`);
`worktree_forget` setzt `released_at`.

Ein Befehl (`worktree_create`, `worktree_release`, `worktree_adopt`, `worktree_forget`) meldet danach
`worktrees://changed` mit `{ projectId }`. Die Methoden der Registry senden das Ereignis nicht selbst (sie kennen kein
`AppHandle`); wer sie aufruft, ruft danach `emit_worktrees_changed`. `worktree_list` ist `HostRead`, die vier anderen
`NeverGuestLocked`, alle mit `IdKind::Project` (`remote/access.rs`).

## Platz

Gemessen wird der freie Platz auf dem Dateisystem des Elternordners, in dem der Worktree entstünde: auf Unix mit
`statvfs` (frei ist, was ein Programm ohne Systemrechte belegen darf; Kennung des Dateisystems `st_dev`), auf Windows mit
`GetDiskFreeSpaceExW` (eigene `extern "system"`-Deklaration, kein neues Crate; Kennung die Laufwerkswurzel). Der Bedarf
eines neuen Worktrees ist **max(Mindestbedarf, Mittel der letzten 5 gemessenen `size_bytes` von Worktrees desselben
Repositorys, freigegebene eingeschlossen)**. Ist der freie Platz kleiner, legt der Verwalter nichts an; der Fehler lautet
„Abgelehnt: Platz reicht nicht. Frei <x> GB auf <Elternordner>, Bedarf ≈ <y> GB.“ (eine Nachkommastelle). Der Verwalter
merkt sich die Ablehnung (Vorhaben, Session, Branch, Bedarf, frei, Dateisystem, Zeit) im Speicher für die Karte
„Plattenplatz knapp“ (Lane `karten`, `space_refusals`). Die Größe eines Ordners summiert Dateigrößen und folgt keinem
Verweis.

## Ort für #105

Das Vorhaben „Ordner“ (Taiga 105) zeigt den Worktree einer Station später als Ordner in ihren Changes; E10 wird hier nicht
gebaut. Der Worktree einer Station steht in `implementation_stations.worktree_id` → `worktrees.id` (die Zeile mit `path`),
die Angabe aus dem Plan in `implementation_stations.worktree`. An der Tauri-Grenze stehen beide in `StationView.worktree`
und `StationView.worktreePath` (Lane `agenten`). Die Worktrees eines Vorhabens sind die Zeilen von `worktrees` mit seiner
`project_id` und `released_at IS NULL`.

## Folgen

- Ein Worktree hat einen Besitzer, einen Ort in der Datenbank und einen Zustand, den die Oberfläche aus Git liest.
- Das Löschen kostet nie ungesicherte Arbeit ohne `force`; die Sicherheit des Nutzers hängt an `git fetch origin`
  und der Patch-ID, nicht am Urteil des Agenten.
- Verlassene Worktrees tauchen als Bestand oder verwaist auf, statt still Platz zu belegen.
- Offen für die folgenden Lanes: Rechte und Werkzeuge der Agenten, die Karten, der Takt und die Oberfläche.
