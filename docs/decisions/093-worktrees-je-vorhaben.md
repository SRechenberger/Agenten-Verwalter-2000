# 093 — Worktrees je Vorhaben

**Status:** angenommen (Taiga 385, Version 0.83.0; Migration 052) · **Datum:** 2026-12-04 · ersetzt [ADR
010](010-worktrees-durch-den-agenten.md)

Umgesetzt sind der Kern, die Agenten (Rechte, Werkzeuge, Feld im Plan, Grenzen), Überwachung und Karten sowie die
Oberfläche.

## Kontext

Bisher legte der Agent Worktrees nach seinen Anweisungen selbst an (`git worktree add`), vom ausgecheckten Stand des
Haupt-Checkouts, und löschte sie, wann er wollte. Der Verwalter erkannte sie an Namen und Lage (`<repo>-wt-*`) und
führte nicht Buch. Das hatte drei Folgen:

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

Option 2. Worktrees eines Vorhabens entstehen nur noch über den Verwalter, ein Agent bittet per Werkzeug (Lane
`agenten`). Der Kern, diese Lane, liefert das Anlegen, die Buchführung, das Freigeben, den Bestand, die Platzprüfung,
die Einstellungen und die Tauri-Befehle. Der bisherige Befehl `git_create_ticket_worktree` entfällt mit der Oberfläche
(D12).

Zahlen und Einheiten (D1): 1 GB sind 10⁹ Byte. Der Mindestbedarf je Worktree beträgt **10 GB** (heute 7,6 bis 8,2 GB je
Worktree samt Build), die Warnschwelle **30 GB frei**, der Prüftakt **5 Minuten**; alle drei sind Einstellungen
(`worktree_min_need_gb` 1 bis 1000, `worktree_warn_below_gb` 1 bis 10 000, `worktree_check_minutes` 1 bis 60). Dazu
`worktree_setup`: je Repository (Schlüssel `repositories.path`, bei einem inneren Repository sein Ordner) ein
Einrichtungsbefehl.

## Buchführung

Die Tabelle `worktrees` (Migration 052) führt eine Zeile je Worktree und behält sie nach dem Löschen: `released_at`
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
(`origin/<Branch>` besteht und nichts liegt darüber), `unpushed_commits` (über `origin/<Branch>`, ohne ihn die Commits
seit dem Abzweig von `origin/<Basis>`) und `merged` (HEAD ist Vorfahr von `origin/<Basis>` oder der Gesamtdiff seit dem
Abzweig hat die Patch-ID (`git patch-id --stable`) eines Commits dort: ein Squash-Merge). Die Prüfung der
Squash-Erkennung geht höchstens 1000 Commits der Basis durch; ein Branch, dessen Basis weiter gelaufen ist, gilt dann
als nicht gemergt, nie fälschlich als gemergt. Was `origin/<Basis>` schon enthält, ist nicht in Gefahr: Ist `merged`
wahr, zählt `unpushed_commits` 0, sonst hielte ein Branch, dessen Remote-Zweig der Merge gelöscht hat, seine Commits für
ungesichert.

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
7. Einrichten (D6): Ist für das Repository ein Befehl eingestellt, läuft er im neuen Ordner, ohne Shell, in Wörtern wie
   bei Befehls-Stationen (`"…"` hält Leerraum zusammen), mit 15 Minuten Zeitlimit. Er kommt nur aus den Einstellungen;
   eine Freigabeliste gibt es nicht. Scheitert er, bleibt der Worktree stehen, die Zeile entsteht, und der Fehler nennt
   Ordner, Exit und die letzten 20 Zeilen.

**Freigeben** (E3, `worktree_release` und `release_worktree`):

- Arbeitet eine gestartete, nicht gemeldete Station des Plans in dem Worktree, kommt „<Station> arbeitet noch darin.
  Freigeben geht erst nach ihrem Ende.“ Beim Archivieren entfällt die Prüfung, die Stationen sind dann abgebrochen.
- Vor jeder Prüfung läuft `git fetch origin`; scheitert er, sind `pushed` und `merged` falsch.
- **Sicher** heißt: sauber, `unpushed_commits` 0 und (`pushed` oder `merged`). Dann misst der Verwalter `size_bytes` und
  löscht (`git worktree remove`, nötigenfalls `--force` für Ignoriertes, auf Windows bei einem zu langen Pfad den Ordner
  selbst, danach `git worktree prune`). Den lokalen Branch löscht er nur bei `merged` (`git branch -D`); ein nur
  gepushter Branch bleibt.
- **Nicht sicher:** Der Nutzer ohne `force` bekommt `NotSafe` mit Dateien und nicht gepushten Commits (je höchstens 20
  Zeilen) und keine Karte (E16); mit `force` wird gelöscht und der Branch bleibt. Ein Agent bekommt `WaitsForUser`, der
  Verwalter setzt `release_requested_*`, und daraus entsteht die Karte „Worktree freigeben?“ (Lane `karten`).
- **Archivieren** gibt jeden aktiven Worktree des Vorhabens frei wie ein Agent: sichere werden gelöscht, unsichere
  bekommen die Bitte mit `release_requested_by` NULL. Das geschieht, wie das Aufräumen der App-Worktrees, erst nach dem
  Ende der Agenten. Ticket-Worktrees ohne Zeile bleiben unberührt.

**Bestand und verwaiste** (E14): Bestand sind `-wt-`-Ordner der Repositories des Vorhabens, die `git worktree list`
kennt und die keinen aktiven Eintrag haben; sie stehen in `ProjectWorktrees.unmanaged`, `worktree_adopt` übernimmt sie
mit Herkunft `adopted` und ohne Basis. Verwaist ist ein aktiver Eintrag, dessen Ordner fehlt (`state.missing`);
`worktree_forget` setzt `released_at`.

Ein Befehl (`worktree_create`, `worktree_release`, `worktree_adopt`, `worktree_forget`) meldet danach
`worktrees://changed` mit `{ projectId }`. Die Methoden der Registry senden das Ereignis nicht selbst (sie kennen kein
`AppHandle`); wer sie aufruft, ruft danach `emit_worktrees_changed`. `worktree_list` ist `HostRead`, die vier anderen
`NeverGuestLocked`, alle mit `IdKind::Project` (`remote/access.rs`).

## Platz

Gemessen wird der freie Platz auf dem Dateisystem des Elternordners, in dem der Worktree entstünde: auf Unix mit
`statvfs` (frei ist, was ein Programm ohne Systemrechte belegen darf; Kennung des Dateisystems `st_dev`), auf Windows
mit `GetDiskFreeSpaceExW` (eigene `extern "system"`-Deklaration, kein neues Crate; Kennung die Laufwerkswurzel). Der
Bedarf eines neuen Worktrees ist **max(Mindestbedarf, Mittel der letzten 5 gemessenen `size_bytes` von Worktrees
desselben Repositorys, freigegebene eingeschlossen)**. Ist der freie Platz kleiner, legt der Verwalter nichts an; der
Fehler lautet „Abgelehnt: Platz reicht nicht. Frei <x> GB auf <Elternordner>, Bedarf ≈ <y> GB.“ (eine Nachkommastelle).
(geändert, siehe Nachtrag 0.83.1) Der Verwalter merkt sich die Ablehnung (Vorhaben, Session, Branch, Bedarf, frei,
Dateisystem, Zeit) im Speicher für die Karte „Plattenplatz knapp“ (Lane `karten`, `space_refusals`). Die Größe eines
Ordners summiert Dateigrößen und folgt keinem Verweis.

## Rechte

Eine Funktion baut die Regeln jeder Session, ohne Tauri: `worktrees::session_rules` aus den Repositories der Session und
`ProjectWorktreeDirs` (aktive Worktrees des Vorhabens, Bestand, Station oder nicht). Den Stand liest
`worktree_agents::project_worktree_dirs` beim Start aus der Datenbank und aus `git worktree list`. Der Hauptprozess
(`start_process`) und die Nebenfrage (`SideParts::into_options`) setzen ihn gleich zusammen (`rules_of`, dann
`process_rules`). So bleiben ihre Argumente gleich (ADR 044). Schreibweise wie `permission_rules` (`rule_path`;
„`permission_rules` entfällt“ siehe Nachtrag 0.83.1):

- **Nicht-Station:** `Edit(<wt>/**)` und `Read(<wt>/**)` für jeden aktiven Worktree des Vorhabens.
- **Station:** beide Regeln nur für ihren eigenen Worktree (`worktree_id`) bei `access: write`, bei `read` nur `Read`.
  Die übrigen Worktrees des Vorhabens bekommt sie mit `Read` ohne `Edit`. Eine Station ohne `worktree` schreibt in kein
  Repository.
- **Haupt-Checkout und innere Repositories:** `Read(<Ordner>/**)` ohne `Edit`. Daraus macht `write_denials` die Verbote
  `Edit(…)` und `Write(…)`. Ordner ohne Git bekommen keine Regel und bleiben über `--add-dir` schreibbar, App-Worktrees
  vor ADR 010 ebenso. (Für den eigenen Agenten berichtigt am 2026-12-15, Story 503: Ein `-wt-`-Ordner eines inneren
  Repositorys darin ist über den Lese-Glob nur lesbar, siehe Nachtrag.)
- **Bestand:** ~~Je nicht übernommener `-wt-`-Ordner, der beim Start da ist, gibt es `Read(<Ordner>/**)` und damit
  Verbote.~~ (Ersetzt am 2026-12-15, Story 503: Bestand bekommt keine Einzelregel mehr, siehe Nachtrag.) Bestand ist ein
  `-wt-`-Ordner, den Git kennt und der kein aktiver Worktree dieses Vorhabens ist.
- **Lese-Glob:** `Read(<eltern>/<repo>-wt-*/**)` je Haupt-Checkout und inneres Repository erzeugt **kein** Verbot.
  `write_denials` übergeht Muster mit `*` vor dem `/**`. In Claude Code schlägt ein Verbot jede Freigabe, ein
  Verbots-Glob sperrte also auch die eigenen Worktrees.
- **Für jede Session**, auch den Sprint-Master und die Nebenfrage, gilt `WORKTREE_DENIED_TOOLS`:
  `Bash(git worktree add:*)`, `Bash(git worktree remove:*)`, `Bash(git -C * worktree add *)` und
  `Bash(git -C * worktree remove *)`, über `deny_rules`/`tool_denials` wie `SPRINT_DENIED_TOOLS`.
- **Codex und eigener Agent** lesen nur `Read` und `Edit`. Codex bekommt als `writableRoots` Workspace, Scratchpad,
  `--add-dir`-Ordner und Worktrees mit `Edit`-Regel, ohne Ordner, die unter einem nur lesbaren Ordner der Regeln liegen
  (`codex/policy.rs` `writable_roots`). Beim eigenen Agenten geht ein nur lesbarer Ordner der Regeln den beschreibbaren
  vor (`standalone/paths.rs` `Roots::access`), auch innerhalb eines `--add-dir`-Ordners.
- **Neuer Worktree während einer Session (D10):** Nach `worktree_request`, nach dem Anlegen beim Stationsstart und nach
  `worktree_create` und `worktree_adopt` des Nutzers beendet
  `refresh_worktree_rules` die ruhenden Prozesse der Nicht-Stationen des Vorhabens wie `add_repository`. Ein laufender
  bekommt `stale_rules`, und der nächste Zug startet ihn mit den neuen Regeln neu, sobald er ruht.

## Werkzeuge

Der Satz `worktrees::tools::WorktreeTools` (`mcp_access::tool_sets`) bietet `worktree_request(repository, branch,
base?)`, `worktree_release(path)` und `worktree_list()` an. Angeboten werden sie nur Sessions eines Vorhabens, die dort
keine Station sind (E4, `worktree_tool_project`: `station_of`). Ein Kind-Master im Sprint hängt über
`child_master_session_id` an seiner Sprint-Station, nicht über `session_id`. Er ist deshalb keine Station seines
Vorhabens und bekommt die Werkzeuge. Die Nebenfrage darf nur `worktree_list` aufrufen (`readOnlyHint`).

- `worktree_request` geht über „Anlegen“ mit `origin = tool` und antwortet mit den Zeilen `Pfad:`, `Branch:`,
  `Einrichten:`, `Platz:` und `Schreibrecht:`. Bei „schon angelegt“ entfallen `Einrichten:` und `Platz:`, denn dann
  wurde nichts eingerichtet und nichts gemessen.
- Eine Ablehnung wegen Platz endet mit dem Hinweis auf den Aufräumvorschlag.
- Scheitert nur das Einrichten, kommt der Fehler mit Ordner, Exit und Ausgabe; der Worktree steht trotzdem.
- `worktree_release` gibt frei wie ein Agent: Ein unsicherer Worktree bekommt `release_requested_*`. Die Antwort lautet
  „Nicht gelöscht: <Grund>. Der Nutzer entscheidet im Postfach; …“, ohne das „Nicht sicher:“ des Grundes.
- Nach jedem Anlegen und Freigeben folgt `worktrees://changed`, nach einem Anlegen auch `refresh_worktree_rules`.

Das Anlegen hält `SessionRegistry::worktree_creation` von der Prüfung bis zur Zeile in `worktrees`. Zwei gleichzeitige
Aufrufe für denselben Ordner bekommen so denselben Worktree. Das Einrichten läuft danach, außerhalb der Sperre, denn es
darf 15 Minuten dauern.

## Feld im Plan

`implementation_create` und `implementation_edit` (`StationInput`, `StationPatch`) nehmen an Agenten-Stationen
`worktree: { path, access? }` oder `worktree: { repository, branch, base?, access? }` (`StationWorktree`, `access`
Standard `write`). Gespeichert ist das Feld als JSON in `implementation_stations.worktree`.

- **Form** (`model::check_worktree_field`): nur an Agenten-Stationen, nicht bei `by` gleich `command`, `message` oder
  `you` und nicht bei `kind: "project"`. Genau eines von `path` (absolut) und `repository` mit `branch`; `base` nur
  dort.
- **Gegen das Vorhaben** (`check_station_worktrees` in `check_new_stations`): `path` ist ein aktiver Worktree des
  Vorhabens. `repository` ist ein Repository des Vorhabens mit Git, und der Branch ergibt einen gültigen Ordnernamen.
  Ein Sprint hat keine Repositories (E11).
- **Ein Schreiber je Worktree** (`implementation::worktree::check_single_writers`, über `check_worktree_writers` in
  `create_implementation` und `plan_of`): Zwei Stationen mit `write` auf denselben Ordner müssen über `after` geordnet
  sein, transitiv. Der Ordner kommt aus `worktree_id`, aus `path` oder aus der Namensregel für `repository` mit
  `branch`. Fertige Stationen zählen nicht, gestartete mit. Sonst kommt die Ablehnung mit dem Satz aus dem Vertrag.
- **Start** (`prepare_station_worktree` in `start_claimed`, vor der Session): Bei `path` muss der Worktree aktiv sein,
  sonst gibt es einen Startfehler. Bei `repository` mit `branch` legt „Anlegen“ ihn an (`origin = plan`, `created_by` =
  Master), danach steht `worktree_id`.
- **Warten:** Reicht der Platz nicht, oder schreibt eine gestartete, nicht fertige Station mit `write` im selben Ordner,
  wartet die Station ohne Fehler und ohne Session. Eine startende Station mit `write` hält einen Anspruch je Ordner
  (`SessionRegistry::worktree_claims`, Schlüssel `normalized_dir`): Prüfen und Anspruch nehmen sind ein Schritt
  (`claim_worktree`), also startet von zwei gleichzeitigen Schreibern einer, und der andere wartet auf ihn. Der Anspruch
  endet beim Warten, beim Startfehler und mit `release_start`, nach der Bindung zählt `started_at`. Er zählt nur,
  solange seine Station startet (`is_starting`), ein vergessener blockiert also nicht. `StationView.waitsFor` sagt
  worauf, und `due_for_countdown` plant keinen Countdown. Jeder Durchgang der Warteschlange prüft zuerst neu
  (`recheck_station_waits`: freier Platz, laufender oder startender Schreiber). Die Wartenden auf Platz liefert
  `stations_waiting_for_space` für die Karte „Plattenplatz knapp“.
- **Fix-Runde:** Sie übernimmt `worktree` der Station, von der sie Modell und Skill übernimmt (`Carried`). Die
  wiederholte Stufe übernimmt den Worktree der meldenden Station.
- **Ansicht:** `StationView.worktreePath` ist der Ordner, aufgelöst oder geplant (`apply_station_worktrees`).

## Grenzen

- **Bash schreibt weiter in den Haupt-Checkout.** Die Verbote gelten für `Edit` und `Write`. Ein schreibender
  Bash-Befehl (`sed -i`, `>`, `git checkout`) fällt nicht darunter (wie ADR 084, S2).
- **Der Mittel-`*` in `Bash(git -C * worktree add *)` trifft auch eine Commit-Nachricht**, die „worktree add“ enthält,
  etwa `git -C <Ordner> commit -m "… worktree add …"`. Abhilfe: die Nachricht aus einer Datei (`commit -F`).
- **Codex sieht die Worktree-Werkzeuge nicht** (ADR 092, „Codex“: nur `verwalter_anleitung` und `artifact_*`).
  Die Regeln für `writableRoots` (K11) sind nur durch Tests belegt, nicht gegen eine echte `codex`.
- **Codex** schreibt in einem schreibbaren Ordner ohne Git auch in dessen innere Repositories. `writableRoots` kennt
  keine Ausnahmen darunter. Ein Haupt-Checkout fällt dagegen ganz heraus.
- **Innere Repositories eines Haupt-Checkouts:** Ihre Worktrees lägen im Haupt-Checkout, und dessen Verbot gälte auch
  für sie, denn in Claude Code schlägt ein Verbot jede Freigabe. Deshalb lehnen `worktree_request` und das Feld
  `worktree` im Plan (`implementation_create`, `implementation_edit`, `implementation_set_phases`) einen solchen
  Worktree ab, bevor ein Ordner, ein Branch oder eine Zeile entsteht: Der Nutzer legt ihn von Hand an oder hängt das
  Repository als eigenes an.
- **`worktree` lässt sich per `change` ersetzen, aber nicht entfernen.** Wer keinen Worktree mehr will, entfernt die
  Station und legt sie neu an.
- **Neue Regeln erst ab dem nächsten Zug** (geändert, siehe Nachtrag 0.83.1): Ein laufender Prozess behält seine
  Argumente. Die Nebenfrage liest die Regeln beim Fragen neu. Kam seit dem Start des Hauptprozesses ein Worktree dazu,
  weichen ihre Argumente bis zu dessen Neustart ab, und sie verfehlt dann seinen Prompt-Cache (ADR 044).

## Überwachung und Karten

Der Reaper-Thread (alle 15 s) ruft `disk_tick`. Der Takt prüft nicht jedes Mal (geändert, siehe Nachtrag 0.83.1),
sondern wenn `worktree_check_minutes` vergangen sind oder die Zahl der Ablehnungen und wartenden Stationen sich geändert
hat (dann sofort). Die Messung läuft in einem eigenen Thread, nie zwei zugleich (`claim_measuring`), und hält dabei
keine Sperre der Registry: Sie misst den freien Platz je Vorhaben und Dateisystem (`volume`), zählt die Größe der
aktiven Worktrees nach (`size_bytes`, `measured_at`) und trägt das Ergebnis in den Merker `DiskWatch` ein. Danach sendet
sie `worktrees://changed` je Vorhaben. Laufendes läuft weiter: Der Takt hält keine Station an und startet keine;
wartende Stationen versucht der Durchgang der Warteschlange wie bisher neu. Auch eine volle Messung erledigt passende
Ablehnungen: Der Bedarf wird mit den aktuellen Einstellungen und den jüngsten Größen des Repositorys neu gerechnet
(`SpaceRefusal` merkt sich das Repository), passt er jetzt, bekommt die Session „Platz ist frei (<x> GB). Fordere den
Worktree erneut an.“ und die Ablehnung entfällt, wie nach dem Aufräumen. Ebenso rechnet der Durchgang der Warteschlange
den Bedarf einer wartenden Station jedes Mal neu (nach dem Repository aus ihrem Plan) und schreibt Bedarf und frei neu
in `waitsFor`; senkt der Nutzer den Mindestbedarf, startet sie im nächsten Durchgang. Gelingt `create_worktree` für
einen Branch, fallen die Ablehnungen dieses Branches im Vorhaben weg, gleich auf welchem Weg (Werkzeug, Station,
Dialog).

- **Karte `worktree`** (`DashboardTaskKind::Worktree`, Stufe und Standardton wie `asks`, in `ALL` und `name()`) mit dem
  Feld `DashboardTask.worktree` (`WorktreeCard`). Sie wird wie jede Karte aus der Momentaufnahme abgeleitet, nicht
  gespeichert; die Momentaufnahme trägt die fertig berechneten Karten (`Snapshot.worktrees`), denn Git und die
  Platzmessung gehören nicht in `dashboard::build`. Ein Gast bekommt nur die Karten der Vorhaben, die sein Gerät hält.
- **„Worktree freigeben?“** (`release`): je aktiver Zeile mit `release_requested_at`, auch für ein archiviertes
  Vorhaben. Kennung `worktree:<Vorhaben>:release:<Nummer>`. Sie zeigt Ordner, Branch, Grund, die Dateien und die nicht
  gepushten Commits (je höchstens 20 Zeilen, wie `NotSafe`) und die anfordernde Session. `worktree_answer`: `keep` setzt
  die Bitte zurück („Der Nutzer behält <Ordner>.“), `back` ebenfalls („Der Nutzer bittet: committe und pushe in
  <Ordner>, dann gib ihn erneut frei (worktree_release).“ (geändert, siehe Nachtrag 0.83.1); ohne anfordernde Session,
  beim Archivieren, gibt es kein `back`), `delete` löscht wie `force` („Der Nutzer hat <Ordner> gelöscht; Branch <b>
  bleibt.“). Die Nachricht geht als Verwalter an die anfordernde Session (`send_station_message`, wie die Stationen
  „Nachricht“, ADR 073).
- **„Plattenplatz knapp“** (`disk`): je Vorhaben und `volume`, Kennung `worktree:<Vorhaben>:disk:<volume>`. Sie gilt,
  sobald der freie Platz unter der Warnschwelle liegt oder für das Vorhaben auf diesem Dateisystem eine Anforderung
  abgelehnt wurde oder eine Station auf Platz wartet, und **einmal je Unterschreitung**: weitere Messungen darunter
  ändern `since` nicht. Sie verschwindet, wenn nichts davon mehr gilt, und erscheint bei der nächsten Unterschreitung
  neu. Jeder Branch steht genau einmal darauf: eine Ablehnung ist nur ein Eintrag je Branch (die jüngste), und steht der
  Branch bei den wartenden Stationen (`space_waits`, der Branch kommt aus dem Plan), fällt die Ablehnung weg.
- **Aufräumvorschlag** (`worktrees::cleanup`, ohne Tauri): sichere Worktrees des Vorhabens ohne laufende Station (`id`
  `worktree:<Nummer>`, vorgewählt), Bestand (`unmanaged:<Pfad>`, vorgewählt, wenn sauber und gemergt) und Build-Ordner
  (`build:<Pfad>`, `target` mit `CACHEDIR.TAG` bis Tiefe 2) in Worktrees, deren Station fertig gemeldet hat, nie
  vorgewählt (E15). Ein unsicherer oder verwaister Worktree und einer mit laufender Station steht nicht darin. Der Takt
  baut den Vorschlag mit Größen; die Karte zeigt nur Einträge auf ihrem Dateisystem, denn nur dort schaffen sie Platz.
- **`disk_answer`:** `cleanup` löscht die gewählten Einträge, **aber nur, was ausdrücklich gewählt und im Vorschlag
  von jetzt ist**: Der Vorschlag wird beim Antworten neu gebaut. Was nicht mehr darin steht (der Worktree wurde
  beschrieben, die Station läuft wieder) oder sich nicht löschen lässt, steht in `DiskCleanup.failed`, und nichts davon
  wird angefasst. Worktrees gibt der Nutzer wie in „Freigeben“ ohne `force` frei, Bestand geht über
  `git worktree remove` ohne `--force`, Build-Ordner werden gelöscht (erst Build-Ordner, dann Bestand, zuletzt
  Worktrees). Danach bekommt jede abgelehnte Session, deren Bedarf jetzt passt, „Platz ist frei (<x> GB). Fordere den
  Worktree erneut an.“ und ihre Ablehnung ist erledigt; eine, deren Bedarf noch nicht passt, bleibt abgelehnt. Ein
  Durchgang der Warteschlange versucht wartende Stationen erneut. `later` blendet alle Karten des Vorhabens aus, bis der
  Platz um einen weiteren Mindestbedarf sinkt oder über die Schwelle steigt und erneut darunter fällt.
- **Grenzen:** Die Prüfung der Schwelle misst alle `worktree_check_minutes` für alle Dateisysteme zugleich (nicht je
  Dateisystem einzeln). Ablehnungen und wartende Stationen stehen nur im Speicher; ein Neustart der App vergisst sie.

## Oberfläche

Die Oberfläche (Lane `ui`) zeigt und bedient, was Kern und Karten liefern; sie rechnet nichts nach, was der Kern weiß.

- **Karte „Worktrees“** (`src/features/worktrees/WorktreesCard.tsx`) in der Übersicht eines Vorhabens, unter den
  Repositories (E12). Je Dateisystem (`volume`) eine Platzanzeige mit der Warnschwelle als Marke, rot darunter; je
  Worktree eine Zeile mit Ordner (kurz `…-wt-…`, ganzer Pfad im `title`), Branch und Basis, den Zustandsmarken, der
  Größe oder „—“ und der Station mit „schreibt“ oder „liest“. Die Liste lädt `worktree_list` und bei
  `worktrees://changed` dieses Vorhabens neu. Die Tabelle scrollt waagerecht in der Karte (`worktrees-card__scroll`),
  damit „Freigeben“ im schmalen Fenster erreichbar bleibt (0.83.0). Neben den Repositories steht einmal je Vorhaben
  (geändert, siehe Nachtrag 0.83.1), dass Haupt-Checkouts für Agenten nur lesbar sind, und nur, wenn mindestens ein
  Repository Git hat (ein Name, den `list_repositories` nicht kennt, etwa beim Vorhaben eines Hosts, zählt als Git); ein
  Vorhaben nur mit Ordnern ohne Git zeigt sie nicht.
- **Freigeben** (E3, E16): `worktree_release` ohne `force`. Gelöscht → ein Hinweis mit den frei gewordenen GB und dem
  Schicksal des Branches. `NotSafe` → der Dialog „Worktree trotzdem löschen?“ mit Dateien und Commits; erst „Löschen“
  ruft mit `force` auf, und der Branch bleibt. Eine Karte im Postfach gibt es dafür nicht. Arbeitet eine Station
  darin, zeigt die Karte den Satz des Kerns. Ein verwaister Eintrag bekommt „Austragen“ (`worktree_forget`).
- **Dialog „Neuer Worktree“** (`NewWorktreeDialog`): Eine Komponente für „+ Worktree …“ in der Karte und „Neuer Branch
  als Worktree …“ im Branch-Menü der Changes (`GitEntryBar` hält den Dialog, weil das Menü beim Öffnen schließt). Er
  zeigt den Einrichtungsbefehl des Repositorys und die Platzzeile (frei gegen Bedarf aus `DiskSpace`); „Anlegen“ ist bei
  zu wenig Platz gesperrt und auch dann, wenn ohne Vorwahl noch keine Basis gewählt ist. Scheitert nur das Einrichten,
  steht der Worktree trotzdem (D6): Der Dialog zeigt den Fehlertext des Kerns, die Karte lädt über das Ereignis neu. Die
  Basis ist eine Auswahl: der lesende Befehl `worktree_bases` (HostRead) liefert die `origin/*`-Branches des
  Haupt-Checkouts, sortiert und ohne `origin/HEAD` (`git::status::branches`, kein Abruf; die Auswahl ist die reine
  Funktion `managed::origin_bases`) und die Vorwahl `origin/<ausgecheckter Branch>` (D5). Scheitert `worktree_bases`,
  gibt es keine Auswahl: Es bleibt „Branch des Haupt-Checkouts“ (Basis `null`, D5), und der Dialog zeigt den Fehlertext.
  Ohne Vorwahl (losgelöster HEAD und kein `origin/HEAD`) steht vor den Basen die leere Option „Basis wählen …“, eine
  stille Wahl der ersten Basis gibt es nicht; die Entscheidung trifft die reine Funktion `needsBasePick` in
  `worktreeTexts.ts`. Einen vorhandenen Branch erkennt der Kern selbst (lokal oder auf origin), eine eigene Wahl dafür
  gibt es nicht.
- **D12:** `git_create_ticket_worktree` ist samt Klasse in `remote/access.rs`, Eintrag in `lib.rs`, Wrapper und
  `actions::create_ticket_worktree` entfernt, ebenso `SessionRegistry::remember_ticket_worktree`, deren einziger
  Aufrufer der Befehl war.
- **Bestand übernehmen:** Der Dialog listet `unmanaged` mit Häkchen (alle vorgewählt), Branch, Zustand und Größe und
  ruft `worktree_adopt`.
- **Einstellungen › App › Worktrees:** der Einrichtungsbefehl je bekanntem Repository mit Git (leer = keiner), der
  Mindestbedarf, die Warnschwelle und der Prüftakt mit den Grenzen des Vertrags (`worktreeNumberText.ts`) und die feste
  Zeile „Branch beim Freigeben“.
- **Postfach:** `WorktreeBody` (`src/features/dashboard/WorktreeBodies.tsx`) zeigt beide Fälle von `WorktreeCard`.
  „Worktree freigeben?“ hat „Behalten“, „Zurück an <Session> …“ (nur mit anfordernder Session) und „Trotzdem
  löschen …“ mit Bestätigung. „Plattenplatz knapp“ zeigt Anzeige, Ablehnungen, Wartende und den Aufräumvorschlag als
  Häkchenliste (Vorwahl vom Kern, Summe der Gewählten); Antworten gehen über `worktree_answer` und `disk_answer`. Titel,
  Liste, Chat-Karten und Standardton der Art `worktree` stehen schon aus der Lane `karten`; im Postfach gehört die Art
  zum Ordner „Fragt und bittet“.
- **Umsetzung:** Die Karte einer Station mit `worktreePath` zeigt „Worktree: <Ordner kurz> · schreibt|liest“, dazu
  `waitsFor`.
- **Texte mit Selbsttest:** Größe, Zustandsmarken, Ordnername, Summe und Sätze in `worktreeTexts.ts`, die drei Zahlen
  der Einstellungen in `worktreeNumberText.ts`.

## Ort für #105

E10 ist umgesetzt in [ADR 094](094-ordner-je-session.md): Die Worktrees einer Session gelten dort als zugewiesene
Ordner.

Das Vorhaben „Ordner“ (Taiga 105) zeigt den Worktree einer Station später als Ordner in ihren Changes; E10 wird hier
nicht gebaut. Der Worktree einer Station steht in `implementation_stations.worktree_id` → `worktrees.id` (die Zeile mit
`path`), die Angabe aus dem Plan in `implementation_stations.worktree`. An der Tauri-Grenze stehen beide in
`StationView.worktree` und `StationView.worktreePath` (Lane `agenten`). Die Worktrees eines Vorhabens sind die Zeilen
von `worktrees` mit seiner `project_id` und `released_at IS NULL`.

## Folgen

- Ein Worktree hat einen Besitzer, einen Ort in der Datenbank und einen Zustand, den die Oberfläche aus Git liest.
- Das Löschen kostet nie ungesicherte Arbeit ohne `force`; die Sicherheit des Nutzers hängt an `git fetch origin`
  und der Patch-ID, nicht am Urteil des Agenten.
- Verlassene Worktrees tauchen als Bestand oder verwaist auf, statt still Platz zu belegen.
- Ein Agent schreibt nur noch in Worktrees seines Vorhabens; der Haupt-Checkout ist für ihn nur lesbar (Critical Rule
  5).
- Offen für die folgende Lane: die Oberfläche (Karten im Postfach, Dialoge, Einstellungen).

### Nachtrag 2026-12-09: Eine verworfene Station ist kein Schreiber (Taiga 426)

Eine verworfene Station ([ADR 061](061-constraint-ablaeufe.md), Nachtrag 2026-12-09) zählt für den Worktree wie eine fertige: Sie ist kein Schreiber mehr. Das gilt für `worktree::check_single_writers` (Schreiber ist, wer weder fertig noch verworfen ist), für `working_in_worktree` und `working_station` (`discarded_at IS NULL`), für `stations_of_worktree` (zählt als „fertig“), `worktree_has_finished_station` und `station_may_start`. Eine neue Station mit `write` im selben Worktree besteht die Prüfung, ohne dass sie hinter die verworfene geordnet sein muss.

## Nachtrag 0.83.1 (Taiga 434)

Die Nacharbeiten zu 0.83.0 ändern diese Punkte.

- **Schreibrecht sofort (nur mit Claude).** Eine Rechte-Abfrage einer Nicht-Station in einer Claude-Session (nicht
  Codex, Autark, „Claude Code + LM Studio“) für Edit, Write, MultiEdit oder NotebookEdit beantwortet der Verwalter
  sofort mit „erlauben“, ohne Karte, wenn die Kommandozeile sie mit dem Grund `workingDir` stellt (`QuestionAsked.tool`
  und `reason_type`, gelesen aus `decision_reason_type`) und der Pfad absolut ist, kein `..` enthält und nach dem
  Auflösen der Links in einem aktiven Worktree des eigenen Vorhabens liegt (`worktrees::may_write_now`,
  `allow_write_now`). Er erlaubt nie mehr als die Regeln beim nächsten Start: Sensible Pfade (`.git`, `.envrc`,
  `.cargo` …, Grund `safetyCheck`), `ask`-Regeln (Grund `rule`), Haupt-Checkout, Bestand, Worktrees anderer Vorhaben,
  Stationen, andere Werkzeuge, der Modus Plan und jede Anfrage ohne Grund fragen weiter wie bisher; Codex, Autark und
  der Endpunkt bekommen den Worktree wie bisher beim nächsten Start. Die Ordner liest der Verwalter bei jeder Abfrage
  frisch aus der Datenbank; ein Link, den der Agent zwischen Prüfung und Schreiben setzt, ist wie bei den Regeln der
  Kommandozeile nicht abgedeckt. Antwort, Beschreibung des Werkzeugs und Thema sagten „mit Claude sofort, sonst ab dem
  nächsten Zug“; seit 0.83.1 (AK9, E3 auch neben dem Repository) sagen sie für jeden Agenten „ab deinem nächsten Zug“
  (siehe Nachtrag 0.83.1, „Schreibrecht sofort“). Das änderte „Neuer Worktree während einer Session (D10)“ und „Neue
  Regeln erst ab dem nächsten Zug“ für Claude: Das Schreibrecht im neuen Worktree galt noch im selben Zug, ein Prozess
  mit Sperre für den Pfad blieb bis zum nächsten Zug bei seiner Sperre. Das Windows-Verhalten (`#[cfg(windows)]`-Test) belegt erst die Windows-CI.
- **Neutrale Texte.** Die Texte zum Pushen sind neutral: Der Agent committet und pusht nur, wenn es erlaubt ist. Ohne
  Push entscheidet der Nutzer im Postfach. Das betrifft das Thema der Anleitung ([ADR
  092](092-anleitung-fuer-agenten.md)), die Beschreibungen von `worktree_request` und `worktree_release`, den Text
  „Zurück an …“ und die Karte. „Zurück an …“ bittet die Session, zu committen, zu pushen, wenn sie darf, und den
  Worktree erneut freizugeben; ist er dann nicht gepusht, kommt die Karte wieder.
- **Sofortige Prüfung.** Wer `worktree_min_need_gb`, `worktree_warn_below_gb` oder `worktree_check_minutes` ändert, löst
  einen Durchlauf und eine sofortige Platzprüfung aus; der Takt wartet nicht mehr auf den nächsten Ablauf.
- **Dezimalkomma.** Auch die Texte für die Agenten schreiben Größen mit Komma („12,3 GB“), wie die Oberfläche. Es gibt
  eine Formatierung (`gb_text`), `gb_bytes` entfällt.
- **Schloss je Repository.** Der Hinweis, dass Haupt-Checkouts nur lesbar sind, steht als Schloss an jedem
  Git-Repository, nicht einmal je Vorhaben. Ordner ohne Git bekommen keines.
- **Neu lesen und Übernehmen.** Die Liste der Worktrees und die Regeln werden nur nach einer Änderung neu gelesen: wenn
  das Anlegen gelungen ist oder nur das Einrichten scheiterte. „Übernehmen“ (`worktree_adopt`) geschieht ganz oder gar
  nicht.
- **`permission_rules` entfällt.** Die Regeln einer Session kommen nur noch aus `session_rules` und `deny_rules`; die
  Beispielsonde `side-probe` ruft diese auf.
- **Einzahl und Mehrzahl.** Texte unterscheiden „1 Commit“ und „n Commits“, an allen drei Stellen, die Commits zählen.
- **Kein Cache für Zeilen.** Die Zeilen (Dateien und nicht gepushte Commits) gibt es nur für Karten „Worktree
  freigeben?“. Ein Cache lohnt dafür nicht.

## Nachtrag 0.83.1: Worktrees im Repository (Taiga 451)

Neue Worktrees liegen im Repository, nicht daneben. Die Entscheidungen E1 bis E8 des Plans gelten; die Rechte für Claude folgen der Messung mit Claude Code 2.1.296 (Form K6a).

- **Anlegen.** Ein neuer Worktree liegt nach der Einstellung „Ablage der Worktrees“ (`worktree_location`, Standard `in_repository`) unter `<Repository>/.worktrees/<Branch, „/“ durch „-“>`, bei einem inneren Repository unter `<inneres Repository>/.worktrees/<…>`; `beside_repository` legt ihn wie bisher als `<Repository>-wt-<…>` neben das Repository. Eine Einstellungsdatei ohne das Feld gilt als `in_repository`, es gibt keine Migration; bestehende Worktrees bleiben, wo sie sind, und beide Formen werden erkannt (`worktrees::worktree_name_of`, `IN_REPOSITORY_DIR`). Vor dem ersten Worktree trägt der Verwalter `/.worktrees/` in `<git-common-dir>/info/exclude` ein, die `.gitignore` des Repositorys bleibt unberührt; der freie Platz wird am nächsten vorhandenen Elternordner gemessen, das ist das Repository. `inside_main_checkout` lehnt den Worktree eines inneren Repositorys unter `<inneres>/.worktrees/<x>` nicht mehr ab, weil er schreibbar ist; die Form `<inneres>-wt-<x>` im äußeren Haupt-Checkout bleibt abgelehnt.
- **Rechte.** Der Haupt-Checkout bleibt für jeden Agenten nur lesbar. Ein `Edit`-Ordner, der echt in einem nur lesbaren Ordner liegt (eigener Worktree unter `.worktrees/`), ist schreibbar; alles andere darin bleibt verwehrt. Claude Code 2.1.296 kennt in Verbotsmustern keine verneinten Zeichenklassen (`[^x]` und `[!x]` sind die Zeichen `^`/`!` und `x`) und kein Extglob `!(…)`; ein Treffer auf einen Ordner sperrt alles darunter. Claude: `write_denials` verbietet den nur lesbaren Ordner ohne diese Ordner als Komplement (Form K6a der Messung), nur mit `Edit(…)`-Mustern, die die Kommandozeile auch für Write prüft. Je Ebene des Wegs zu einem `Edit`-Ordner gibt es einen Präfixbaum über die freien Namen, je Anfang `<Anfang><Klasse>*` mit einer Klasse aus Bereichen von U+0001 bis U+FFFF ohne `/` und ohne die nächsten Zeichen in beiden Schreibweisen; echte Anfänge außer `.` und `..` kommen nackt, freie Namen ohne Fortsetzung als `<Name>?*`. Ohne `Edit`-Ordner darin bleibt `<Ordner>/**` mit `Edit` und `Write`. Codex nimmt den `Edit`-Ordner in `writableRoots` auf, der eigene Agent lässt in `Roots::access` den spezifischeren Ordner gewinnen. Beide prüfen die Ausnahme über `paths::is_read_only` komponentenweise, unter Unix exakt und unter Windows mit ASCII ohne Groß/Klein. Ein `Edit`-Ordner gleich dem oder über dem nur lesbaren Ordner gibt nichts frei. Fremde `-wt-` sind gesperrt (AK9): Zum Lese-Glob `<Eltern>/<Name>-wt-*/**` bildet `write_denials` im Ordner `<Eltern>` das Komplement ab dem Knoten `<Name>-wt-`, mit derselben Bildungsregel und nur als nackte `Edit(…)`-Muster: gesperrt ist jeder Name, der mit `<Name>-wt-` beginnt, auch der mit leerem Rest, außer den `Edit`-Ordnern direkt in `<Eltern>` (den eigenen `-wt-`-Worktrees). Ein `Edit`-Ordner tiefer unter `<Name>-wt-<x>` (`<Name>-wt-tools/.worktrees/x`, `<Name>-wt-tools` ist ein Repository der Session) steigt ebenso ab wie unter `complement_patterns`: Neben dem Weg zum `Edit`-Ordner ist alles gesperrt, ob `<Name>-wt-<x>` eine eigene Lese-Regel hat oder nicht (hat es eine, entstehen dieselben Muster doppelt). Ohne eigene `-wt-`-Worktrees sind es `<Name>-wt-` und `<Name>-wt-?*`. `<Name>` selbst und die Geschwister `<Name>-x`, `<Name>-wt` und `<Name>-wtx` bleiben unberührt, ebenso der Lese-Glob unter `allow` (bis 0.83.1 `--allowedTools`), denn ein Verbots-Glob sperrte auch die eigenen. Das gilt für alle drei Modi, für Nicht-Stationen und Stationen, und deckt Worktrees anderer Vorhaben neben dem Repository, die der Verwalter nicht führt. Die übrigen Worktrees des eigenen Vorhabens sind für eine Station schon `Read` ohne `Edit` und bleiben gesperrt. Codex und der eigene Agent schreiben dort nicht: Codex nur in `writableRoots` (Arbeitsordner, `--add-dir`, Scratchpad, Worktrees aus `Edit`-Regeln), der eigene Agent nur in seinen Wurzeln und in `Edit`-Mustern; ein fremder `<Name>-wt-…` liegt außerhalb aller Wurzeln (Ausnahme: ein Ordner ohne Git als `--add-dir`, siehe „Grenzen“), und der eigene Agent fragt dort in jedem Modus (`standalone::permissions::decide`), unter `.worktrees/` gilt der nur lesbare Haupt-Checkout.
- **Bestand.** Bestand ist jeder Ordner, den Git als Worktree des Repositorys führt und der dem Namen nach dazugehört (`<Repository>/.worktrees/<Name>` oder `<Repository>-wt-<Name>`), solange der Verwalter ihn nicht führt; er lässt sich übernehmen, und `cwd` einer Befehls-Station, `folders` und die Changes erkennen beide Formen.
- **Schreibrecht sofort.** `worktrees::may_write_now` und `allow_write_now` (Nachtrag Taiga 434) erkennen einen aktiven Worktree unter `.worktrees/` wie einen daneben, mit denselben Grenzen: Worktrees anderer Vorhaben und anderer Repositorys, sensible Pfade wie `.envrc` und der Haupt-Checkout fragen weiter. Im Repository nützt das Claude nicht: Das Verbot der Komplement-Muster geht der Freigabe vor, ein neuer Worktree unter `.worktrees/` ist erst nach dem Neubilden der Regeln schreibbar (siehe „Grenzen“). Seit AK9 gilt E3 auch neben dem Repository: Ein Worktree, den eine Session während ihres Zugs anfordert, ist für Claude, Codex und den eigenen Agenten erst ab dem nächsten Zug schreibbar, neben dem Repository wie unter `.worktrees/`; der Ordner ist bis dahin durch die Verbote gesperrt, die der Rückfrage vorgehen. Worktrees aus dem Plan entstehen vor dem Start der Station und sind sofort schreibbar. `may_write_now` und `allow_write_now` bleiben im Code, erreichen aber für einen neu angeforderten Worktree eines Repositorys der Session die Abfrage nicht mehr; übrig bleibt ein aktiver Worktree, zu dem die Session kein Repository kennt.
- **Grenzen.** Ein neuer eigener Worktree unter `.worktrees/` ist erst nach dem Neubilden der Regeln schreibbar (nächster Zug; Claude, Codex und eigener Agent über `refresh_worktree_rules`). Was nach dem Bilden der Regeln im Haupt-Checkout oder in `.worktrees/` neu entsteht, bleibt für Claude gesperrt; die Muster hängen nur von den Namen auf dem Weg zu den `Edit`-Ordnern ab. Im Modus `auto` gibt es außerhalb der Arbeitsordner keine Rückfrage, dort schützen nur statische Verbote. E3 gilt auch neben dem Repository (AK9): Ein angeforderter Worktree ist für jeden Agenten erst ab dem nächsten Zug schreibbar, `<Repository>-wt-…` wie `.worktrees/`. Groß/Klein: Für Claude ist unter Linux jede Groß/Klein-Variante des ganzen Wegs zum eigenen Worktree schreibbar, bei `<Name>-wt-<eigen>` genau der Name in anderer Schreibweise (wie T16: `<Name>-wt-A` für `<Name>-wt-a`). Weicht die Variante schon vor dem Namen des Worktrees ab (etwa `.WORKTREES/own/`), legt das einen neuen Ordner im Haupt-Checkout an, den `info/exclude` nicht abdeckt und der in `git status` erscheint; weicht nur der Name ab (etwa `.worktrees/OWN/`), bleibt der neue Ordner in `.worktrees/` ignoriert. Vorhandene Dateien bleiben gesperrt. Für Codex und den eigenen Agenten ist unter Linux keine Variante des Wegs unter `.worktrees/` schreibbar; bei `<Name>-wt-<eigen>` nehmen beide eine vorhandene Groß/Klein-Variante auf (`existing_ticket_worktrees`, `ticket_patterns`; das Verhalten ist älter als dieser Nachtrag); unter Windows gilt dem eigenen Agenten eine ASCII-Variante als derselbe Ordner. Für Claude unter Windows ist das ungemessen, ebenso die Untergrenze U+0001 der Klassen mit der Kommandozeile unter Windows. Für Claude lässt ein Name auf dem Weg zu einem `Edit`-Ordner mit Zeichen außer ASCII-Buchstaben, ASCII-Ziffern, `-`, `_`, `.` den ganzen nur lesbaren Ordner gesperrt; Codex und den eigenen Agenten betrifft das nicht. Zeichen ab U+10000 sind mit der Kommandozeile ungemessen. Einen eigenen `<Name>-wt-…`-Worktree mit solchen Zeichen gibt es nicht: `wt_folders` nimmt nur Namen nach `worktree_name_of`, und `folder_for` legt solche Namen nicht an. Erreichbar ist der Namensfehler, wenn ein Repository der Session `<Name>-wt-<…>` mit solchen Zeichen neben `<Name>` liegt und einen aktiven Worktree hat: Jeder Name auf dem Weg ab `<Name>-wt-` wird geprüft, und der Start einer Claude-Session scheitert („Claude-Start abgebrochen: …“, mit dem Worktree, den erlaubten Zeichen und dem Hinweis, den Worktree freizugeben): Ein Rückfall auf den Glob sperrte auch ihn. Ein Ordner ohne Git bekommt keine Regel und bleibt über `--add-dir` schreibbar. Enthält er das Repository, ist ein fremder Worktree darin für Codex (`writableRoots`) und den eigenen Agenten (`Access::Write` ohne Rückfrage) schreibbar (Für den eigenen Agenten berichtigt am 2026-12-15, Story 503: Ein `<Name>-wt-…`-Ordner neben einem Repository der Session ist dort nur lesbar, `Roots::is_read_only_by_pattern`, Test `the_own_agent_reads_unmanaged_worktrees_of_an_inner_repository_in_a_folder_without_git`; schreibbar bleibt, was kein Lese-Glob trifft. Für Codex gilt der Satz weiter.); für Claude ist ein Ordner ohne Git namens `<Name>-wt-…` gesperrt, außer dem Weg zu einem aktiven Worktree darin. Der eigene Agent behandelt `\` unter Unix als Zeichen im Namen (`standalone::paths::is_within`, für jede beschreibbare Wurzel); unter Windows bleibt es ein Trenner. Ein Repository-Pfad mit `[`, `]`, `*`, `?`, `{` oder `}` wird in `rule_path` nicht maskiert: Die Muster von `Edit(<Ordner>/**)` und des Komplements treffen dort falsch; die Maskierung berührt `rule_path`, `write_denials`, `standalone::paths` und den Nachbau des Matchers und braucht eine Messung (Taiga 497, 0.84.0). Im Modus `auto` entscheidet Codex' eigener Prüfer (`approvalsReviewer`, `codex::policy::approvals_reviewer`) statt des Nutzers, wenn Codex für einen Schreibzugriff außerhalb von `writableRoots` um Freigabe bittet; das gilt für einen fremden Worktree wie für den Haupt-Checkout und ist ungemessen (Taiga 498, 0.84.0). Länge: Ein Worktree mit einem Namen aus 29 Zeichen kostet in diesem Repository 79 Regeln (6 889 UTF-16-Einheiten, je Regel + 3), drei Worktrees mit Namen aus 20 bis 29 Zeichen 115 Regeln (10 080 Einheiten); beide mit dem Lese-Glob `<Eltern>/<Name>-wt-*/**`, den `session_rules` jedem Haupt-Checkout gibt. *Ersetzt durch den Nachtrag 0.83.2 (Taiga 496):* Bis 0.83.1 durften die Verbote unter Windows zusammen höchstens 16 000 UTF-16-Einheiten lang sein, sonst scheiterte der Start der Claude-Session mit einer Meldung (AK9, Entscheidung des Nutzers). Diese Grenze ist entfallen; die Verbote stehen in der Regeldatei, die Länge der Befehlszeile hängt nicht mehr von ihnen ab. Der Namensfehler bleibt: Seine Meldung erreicht `spawn` als `io::Error` (`write_denials` → `common_args` → `build_command`) und kommt als Fehler des Befehls zurück. Er betrifft nur Claude: Sessions auf einem Endpunkt (LM Studio) laufen seit ADR 083 A2 mit dem eigenen Agenten, Codex und der eigene Agent bekommen keine Regeldatei und starten ohne diese Verbote (`common_args` ruft `write_denials` nur ohne Unterbefehl in `leading_args` auf), ihre Rechte bleiben unverändert; bei einer Station steht sie im Session-Log („Erste Nachricht nicht gesendet“). Die Tests zur Grenze (`many_repositories_fail_the_start_above_a_known_count` und die übrigen Budget-Tests) sind durch `many_long_worktree_names_and_stock_folders_keep_every_denial_and_the_command_line_short` ersetzt.

## Nachtrag 0.83.2: Regeln per Datei (Taiga 496)

*2026-12-15.* Claude bekommt Freigaben und Verbote einer Session in einer Datei per `--settings`, nicht mehr als `--allowedTools` und `--disallowedTools`. Das Windows-Budget entfällt: Im Abschnitt „Grenzen“ gilt der Teil zu Länge und Budget nicht mehr (dort als ersetzt markiert).

- **Inhalt.** `{"permissions": {"allow": [...], "deny": [...]}}`, sonst nichts: `allow` sind die bisherigen `--allowedTools` samt `mcp__verwalter`, `deny` die bisherigen `--disallowedTools` (`write_denials`, `tool_denials`, `SendMessage` und `ListAgents`) und am Ende das Selbstverbot `Edit(<Ordner der Datei>/**)`. Codex und der eigene Agent haben einen Unterbefehl in `leading_args` und bekommen weiter `--allowedTools`.
- **Ort und Lebenszyklus.** `<Daten>/regeln/<Session-ID>-<main|side>.json`, außerhalb jedes Workspaces, je Session: Der Hauptprozess hat `main`, Nebenfragen und Ping teilen sich `side`. Mehrere Prozesse können sie gleichzeitig schreiben, jeder über eine eigene temporäre Datei. Sie wird vor jedem Start atomar geschrieben (temporäre Datei im selben Ordner, dann umbenennen), auch vor `--resume` und jeder Nebenfrage, und nicht nach dem Start gelöscht: Liest eine spätere CLI sie neu, fände sie sonst keine. Mit der Session wird sie entfernt. Lässt sie sich nicht schreiben, bricht der Start mit Pfad und Grund ab; Claude startet nie ohne `--settings` und damit nie ohne Verbote.
- **Messung** (Claude Code 2.1.296, echte CLI, Wegwerf-`HOME`, `claude -p --model haiku --strict-mcp-config`):
    - **M1:** Die Datei wirkt wie die Optionen, in `default`, `acceptEdits` und `auto` 6 von 6 Läufen; eine ungültige Regel in `deny` lässt die übrigen wirken.
    - **M2:** Ein Verbot der Datei schlägt jede Freigabe aus jeder Quelle; Claude führt die Quellen zusammen, die Hooks des Nutzers laufen weiter, darum steht nur `permissions` in der Datei. Offen: Warum `.claude/settings.json` im Arbeitsordner keine Freigabe liefert, ist ohne Folgen.
    - **M3:** Claude liest die Datei nur beim Start; Ändern oder Löschen danach wirkt nicht, Regeln gelten ab dem nächsten Start.
    - **M4:** In `auto` liest der Agent die Datei und ersetzt sie per `Write`, in `default` und `acceptEdits` fragt Claude schon beim Lesen nach. Mit `Edit(<Ordner>/**)` in `deny` lehnen alle drei Modi `Edit` und `Write` ab; das ist das Selbstverbot, ein `Write(…)` braucht es nicht.
    - **M5:** Werkzeugverbote ohne Pfad (`SendMessage`, `ListAgents`, Push und Merge) wirken aus der Datei wie aus den Optionen, die Werkzeugliste ist gleich.
    - **M6:** `--resume` mit der Datei geht, auch der Wechsel von Optionen auf Datei bei Sessions, die unter 0.83.1 begonnen haben.

## Nachtrag 2026-12-15: Bestand ohne Einzelregeln, jederzeit aufräumbar (Taiga 503, aus Issue 501)

Jeder Bestands-Ordner bekam eine eigene Lese-Regel und damit eigene Verbote, obwohl ihn für Claude schon der Lese-Glob und die Verbote der fremden Namen sperren (AK9); gebraucht hat sie nur der eigene Agent, der den Lese-Glob nicht auswertete. Bis 0.83.1 kostete das unter Windows Länge der Befehlszeile, im Bericht aus Taiga 501 anfangs rund 6 400 der erlaubten 16 000 Einheiten. Den Abbruch des Starts dort verursachte vor allem das Komplement der eigenen Worktrees (23 316 Einheiten), das der Nachtrag 0.83.2 behebt. Bestand ist darum kein Posten der Regeln mehr.

- **Keine Einzelregel.** `session_rules` gibt Bestand (`ProjectWorktreeDirs.unmanaged`) keine Regel mehr; mit 300 Bestands-Ordnern sind Regeln und `write_denials` dieselben wie ohne. Für Claude sperren ihn der Lese-Glob `Read(<Eltern>/<Name>-wt-*/**)` (ohne eigenes Verbot) und die Verbote der fremden Namen (`wt_complement`), wie jeden fremden `-wt-`-Ordner. `may_write_now` liest `unmanaged` weiter direkt und bleibt unverändert. Codex kennt Bestand nie als Wurzel und bleibt unverändert.
- **Eigener Agent.** `standalone::paths::Roots` wertet jede `Read`-Regel, deren Ordner einen Platzhalter enthält und zu der es keine `Edit`-Regel mit demselben Muster gibt, als nur lesbar aus (`read_only_patterns`, ohne Groß/Klein, `literal_separator`). Ein Pfad, den sie trifft, auch der Ordner selbst, ist `ReadOnly`, außer er liegt streng in einem `Edit`-Ordner, der selbst unter den Glob fällt (der eigene Worktree neben dem Repository); die Sperre geht beschreibbaren Wurzeln vor, wie bei `is_read_only`. Damit ist Bestand neben dem Repository nur lesbar statt `Outside`, in einem Ordner ohne Git als `--add-dir` nur lesbar statt beschreibbar, und auch ein `-wt-`-Ordner, der erst nach dem Start entsteht, ist nur lesbar. Eine andere Schreibweise des Namens trifft der Glob, die Ausnahme (streng, Unix exakt) nicht: im Zweifel nur lesbar.
- **Bestand aufräumen.** Die Karte Worktrees zeigt „Bestand aufräumen (N) …“ vor „Bestand übernehmen (N) …“, sobald es Bestand gibt, jederzeit und nicht nur bei „Plattenplatz knapp“ (Mock Variante A, Entscheidung des Nutzers vom 2026-12-15, `docs/design/2026-12-15_bestand-aufraeumen/`). Beim Öffnen läuft je Repository mit Git `git worktree prune` und `git fetch origin` (`worktree_stock_prepare`, `cleanup::prepare_stock`); die Statuszeile nennt Abruf und bereinigte Einträge, scheitert der Abruf, sagt sie, dass der Stand vom letzten Abruf ist. Gelistet wird der frische Bestand mit Branch, Zustand und Größe; sauber und gemergt ist vorgewählt, ein Eintrag mit ungesicherten Dateien nicht wählbar. „Löschen“ (`worktree_stock_delete`) nimmt `cleanup_candidates` auf Bestand gefiltert (`cleanup::stock_only`) und `cleanup::run`: Gelöscht wird nur, was im aktuellen Vorschlag steht, mit `git worktree remove` ohne `--force`, der Branch bleibt, nie ein aktiver Worktree irgendeines Vorhabens. Fehlschläge stehen danach im Dialog, die Karte lädt über `worktrees://changed` neu.
- **Grenze.** `git worktree prune` trägt jeden Eintrag ohne Ordner aus, auch den eines aktiven Worktrees, dessen Laufwerk gerade fehlt.
