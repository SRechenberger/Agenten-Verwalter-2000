# 084 — Sprint: eine Ebene über den Vorhaben, Sessions und Umsetzungen ohne Vorhaben

**Status:** Basis umgesetzt (Taiga 353, Task 356; Migration 044) · Sprint-Stationen umgesetzt (Task 357; Migration 046) · Freiheiten im Sprint und Oberfläche folgen in eigenen Abschnitten · **Datum:** 2026-11-30

## Kontext

Ein Epic dieses Projekts lief bisher als eine Umsetzung in einem Vorhaben mit einem einzigen Master, der unterwegs mehrfach verdichtet wurde (Epic 289: 11 Lanes, 51 Stationen). Taiga 353 verlangt eine Ebene darüber: den **Sprint**, einen Plan aus Vorhaben, die teils nacheinander, teils parallel laufen. Jede Sprint-Station legt ein Vorhaben an und startet darin einen Master mit frischem Kontext. Bisher gehörte jede Session zu einem Vorhaben, dessen Workspace ihr Arbeitsverzeichnis und ihre Sicherheitsgrenze ist (Critical Rule 5 in `AGENTS.md`), und jede Umsetzung zu einem Vorhaben (`implementations.project_id NOT NULL`, Migration 019).

## Entscheidungen der Story (Nutzer, Taiga 353)

- **E1 Ort:** Der Sprint lebt über allen Vorhaben, als neue Ebene. Der Sprint-Master gehört zu keinem Vorhaben.
- **E2 Start einer Sprint-Station:** Sie legt immer ein neues Vorhaben an, mit Repositories, Gruppe und Priorität, und startet darin die Master-Session mit dem Brief.
- **E3 Ohne den Nutzer** geht im laufenden Sprint: Eine Umsetzung, die ein Master des Sprints anlegt, startet ohne ▶. Sprint-Master und die Master seiner Sprint-Stationen schreiben einander ohne Kasten. Der zuständige Master übernimmt Plan-Änderungen seiner Umsetzung selbst. Rückfragen der Vorhaben-Master beantwortet der Sprint-Master; nur was er nicht lösen kann, kommt zum Nutzer. Beim Nutzer bleiben Rechte-Abfragen, Stationen „durch dich“ sowie Push und Merge.
- **E4 Fertig:** Eine Sprint-Station ist fertig, wenn ihr Vorhaben-Master an den Sprint-Master meldet und der annimmt; er kann zurückgeben wie heute.
- **E5 Workspace des Sprint-Masters:** ein eigener Workspace des Sprints für Briefs und Artefakte, dazu nur lesend die Workspaces und Repositories seiner Vorhaben.
- **E6 Plan des Sprints:** Änderungen am Sprint selbst übernimmt weiter der Nutzer; nur die Umsetzungen in den Vorhaben ändern ihre Master selbst.
- **E7 Rückfragen der Stationen** reichen hoch: erst an ihren Vorhaben-Master, dann an den Sprint-Master; nur was keiner lösen kann, kommt zum Nutzer.
- **E8 Außer dem Plan** hat ein Sprint ein Sprint-Ziel (ein Satz für den Sprint-Master und jede erste Nachricht der Vorhaben-Master), einen Zeitraum (der Verwalter zeigt Verzug, startet nichts nach Kalender) und eine Abschluss-Auswertung.
- **E9 Master desselben Sprints** sprechen im laufenden Sprint frei miteinander; außerhalb gilt Taiga 141 (immer mit Kasten).
- **E10 Release:** 0.81.0 (Epic 307).

## Entscheidungen der Planung 0.81.0 (Nutzer, 2026-11-30)

- **S1 Ohne Vorhaben:** Der Sprint gehört auch technisch zu keinem Vorhaben. Sessions und Umsetzungen bekommen ein optionales Vorhaben; genau eines von `project_id` und `sprint_id` ist gesetzt. Der Sprint hat eine eigene Tabelle und einen eigenen Workspace. Verworfen wurde die Empfehlung „verborgenes Sprint-Vorhaben“.
- **S2 Lesegrenze:** Der Sprint-Master liest die Vorhaben seines Sprints über Werkzeugregeln: `Read(//…/**)` erlaubt, `Edit(//…/**)` und `Write(//…/**)` verboten. Schreibende Bash-Befehle fängt das nicht ab (siehe Sicherheitsgrenze).
- **S3:** Zwischen Mastern desselben laufenden Sprints gibt es weder Kasten noch Kettenbremse.
- **S4 Push und Merge nur mit ▶:** Sessions in Vorhaben eines laufenden Sprints dürfen `git push` und `gh pr merge` nicht aufrufen; beides läuft dort als Befehls-Station, die nur mit ▶ des Nutzers startet.
- **L-A:** Die Vorhaben eines Sprints stehen in der Leiste nur unter dem Sprint; nach dessen Abschluss rücken sie in die allgemeine Liste.

## Verträge

**V-H (ohne Vorhaben; Abschnitt „Basis“).**
```
Session: genau eines von projectId / sprintId ist gesetzt.
  SessionSummary { …, projectId: string | null, sprintId: string | null }
  ImplementationView { …, projectId: string | null, sprintId: string | null }   // die Umsetzung eines Sprints ist sein Plan
Sprint (ts-rs, camelCase):
  { id, title, goal, startsOn: string | null, endsOn: string | null,   // YYYY-MM-DD, nur Anzeige
    parallelMax: number | null, paused: bool, started: bool,
    workspace: string, masterSessionId: string | null, implementationId: string | null,
    createdAt, finishedAt: string | null, cancelledAt: string | null }
DB (eine Migration): Tabelle sprints; sessions.sprint_id; implementations.project_id nullbar (Tabelle neu aufbauen,
  alle Spalten, Fremdschlüssel und Indizes samt implementations_one_unfinished_per_master erhalten) + implementations.sprint_id;
  projects.sprint_id (Vorhaben, die eine Sprint-Station angelegt hat).
Workspace: <Daten>/sprints/<8 Zeichen der Sprint-ID>, mit .artefakte und .scratchpad wie ein Vorhaben.
Befehle (alle Klasse LocalOnly): sprint_list() -> Sprint[]
  sprint_create(input: { title, goal, startsOn, endsOn, parallelMax, task, model, effort }) -> { sprint: Sprint, sessionId: string }
     // legt Sprint, Workspace und Sprint-Master an und startet ihn mit dem Planungsauftrag (plan_prompt + PlanGuard wie ADR 062)
  sprint_update(id, patch: { title?, goal?, startsOn?, endsOn?, parallelMax? }) -> Sprint
  sprint_delete(id)   // nur ohne gestartete Sprint-Station
Ereignis: sprints://changed (ganze Liste)
Kern: Registry::sprint_of_session(session) -> Option<String>; Registry::project_is_paused(project) bleibt die einzige Abfrage
  (wahr, wenn die eigene Stufe pausiert ist oder der Sprint des Vorhabens pausiert ist).
Laden: Keine Session ohne Vorhaben und ohne Sprint; COALESCE(project_id, id) entfällt; restore erfindet kein Vorhaben.
Fernsteuerung: Sessions und Umsetzungen ohne Vorhaben sieht der Gast nie; eine ID ohne Vorhaben lehnt der Gast-Zugang ab.
MCP: Der Schlüssel bindet Session und Vorhaben oder Sprint; verwalter_get_sessions nennt dem Sprint-Master die Sessions seines Sprints
  und die Master seiner Vorhaben.
```

**V-S (Sprint-Stationen; Abschnitt „Sprint-Stationen“).**
```
StationKind::Project, serde "project", Text „Vorhaben“. Nur in der Umsetzung eines Sprints erlaubt, dort nur diese Art
  und „durch dich“ (Fehler beim Anlegen mit Feld und Grund).
StationView.project: Option<ProjectStation { name, repositories: string[], group: string | null, priority: ProjectPriority,
  childProjectId: string | null, childMasterSessionId: string | null, progress: { done: number, total: number } | null,
  masterState: string | null }>
Planen: implementation_create / implementation_set_phases / implementation_edit nehmen je Station
  kind: "project", project: { name, repositories, group?, priority? }, brief (wird Auftrag des Masters),
  agent / model / effort / prompt (für die Master-Session).
Lesewerkzeug für den Planer: sprint_context -> { repositories: [{ path, name }], groups: [string], promptTemplates: [{ id, name }] }
Start („▶ Sprint starten“ = implementation_start der Sprint-Umsetzung): Eine fällige Sprint-Station legt das Vorhaben an
  (wie project_create, mit projects.sprint_id, Gruppe, Priorität) und darin die Master-Session mit Planungsauftrag
  (plan_prompt + PlanGuard). Erste Nachricht: Sprint, Sprint-Ziel, Sprint-Station, Sprint-Master (Nummer, ID), dann der Brief.
  Der Master wartet wie jede Session auf einen Platz der globalen Grenze.
Gleichzeitigkeit: Sprint-Stationen starten ohne Tor (wie Befehls-Stationen), höchstens parallelMax gestartete, nicht angenommene je Sprint.
Bindung: childProjectId und childMasterSessionId, NICHT session_id (sonst station_of → S6/D9 am Kind-Master).
  Wechselt der Master des Kind-Vorhabens (Übergabe), folgt childMasterSessionId.
Melden: implementation_complete_station aus der Kind-Master-Session meldet die Sprint-Station.
  implementation_review_station durch den Sprint-Master; eine Rückgabe geht als Nachricht an den Kind-Master (MAX_RETURNS wie heute).
Pausieren / Abbrechen: sprint_set_paused(id, paused) — keine neue Sprint-Station, Vorhaben des Sprints gelten als pausiert,
  ihre eigene Priorität bleibt. Abbrechen = implementation_cancel der Sprint-Umsetzung: keine neue Sprint-Station,
  laufende Vorhaben laufen weiter.
Lesegrenze (S2): Der Sprint-Master bekommt für jedes Kind-Vorhaben dessen Workspace und Haupt-Checkouts als
  Read(//…/**) erlaubt und Edit(//…/**), Write(//…/**) verboten (Claude); eigener Agent: Roots.readonly; Codex: nicht in writableRoots.
```

**V-F (Freiheiten im Sprint; Abschnitt „Freiheiten im Sprint“).**
```
Registry::sprint_masters(sprint) -> Menge: Sprint-Master + childMasterSessionId aller gestarteten Sprint-Stationen.
Gilt nur, solange der Sprint läuft (gestartet, nicht fertig, nicht abgebrochen).
F1 implementation_create durch einen Kind-Master → start_implementation sofort (kein ▶).
F2 implementation_edit durch einen Kind-Master an seiner Umsetzung → edit::apply sofort. Am Sprint-Plan → Vorschlag wie heute (E6).
F3 reach::judge: Absender und Empfänger in sprint_masters desselben Sprints → kein Kasten und keine Kettenbremse (S3).
F4 Rückfragen (QuestionKind Frage, nie Recht): Station im Kind-Vorhaben → Nachricht an den Kind-Master mit Frage-ID;
   der Kind-Master fragt selbst → an den Sprint-Master; der Sprint-Master → an den Nutzer wie heute.
   Werkzeuge: verwalter_answer_question { questionId, answers } und verwalter_forward_question { questionId, note? }.
   Beim Nutzer: Karte „Frage aus Sprint …“ mit der Kette und den Notizen.
F5 Bleibt beim Nutzer, Kern-Sperre, je Regel ein Test: Rechte-Abfragen gehen nie an einen Master; Stationen „durch dich“
   gibt keine Sprint-Session frei; Änderungen am Sprint-Plan bleiben Vorschlag; Push und Merge (S4): Sessions in Vorhaben
   eines laufenden Sprints bekommen Bash(git push:*) und Bash(gh pr merge:*) als verbotene Werkzeuge, und eine Befehls-Station
   in der Umsetzung eines Sprint-Vorhabens startet nie von selbst (kein Countdown, nur ▶ des Nutzers).
F6 „Sprint fertig“: Nach der Annahme der letzten Sprint-Station weckt der Verwalter den Sprint-Master mit dem Auftrag
   der Abschluss-Auswertung (Artefakt im Sprint-Workspace: Ziel erreicht, Dauer je Vorhaben, Rückgaben, Rückfragen beim Nutzer, Offenes).
Wortlaute (erste Nachricht, Frage als Nachricht, „Sprint fertig“) misst die Lane an Haiku wie ADR 070 (Probe mit --selftest).
```

## Sicherheitsgrenze

- **Sessions ohne Vorhaben.** Bisher war jede Session über ihr Vorhaben an einen Workspace gebunden. Jetzt hat eine Session genau ein Zuhause: ein Vorhaben oder einen Sprint. Der Kern prüft das beim Speichern (`db::sessions::require_home`, Fehler mit Satz) und beim Laden (`load_active` lässt eine Zeile ohne beides liegen). `restore` erfindet kein Vorhaben mehr; das frühere `COALESCE(project_id, id)` entfällt. Eine Zeile ohne beides entsteht durch keinen Weg des Kerns.
- **Workspace des Sprints.** Der Sprint-Master und die Stationen der Sprint-Umsetzung arbeiten in `<Daten>/sprints/<8 Zeichen der Sprint-ID>` (belegt: die volle ID), mit `.artefakte` und `.scratchpad` wie ein Vorhaben. Er ist ihr Arbeitsverzeichnis und ihre Grenze, wie der Workspace eines Vorhabens für dessen Sessions (Critical Rule 5). Repositories hat der Sprint-Master keine.
- **Lesegrenze (S2).** Für die Vorhaben seines Sprints bekommt der Sprint-Master Leserechte über Werkzeugregeln (Abschnitt „Sprint-Stationen“). Ein schreibender Bash-Befehl (`echo > Datei`, `sed -i`, `git commit`) im Workspace oder Haupt-Checkout eines Kind-Vorhabens wird davon nicht abgefangen. Das ist dieselbe Lücke wie heute am Workspace eines Vorhabens: Bash läuft mit den Rechten des Benutzers. Die Grenze ist eine Absprache mit dem Agenten, keine Sandbox.
- **Fernsteuerung.** Ein Gast sieht keine Session und keine Umsetzung ohne Vorhaben: Die Listen fallen durch den Filter nach gehaltenem Vorhaben (`filter_list`), Warteschlange und Postfach ebenso, und eine Session-ID ohne Vorhaben löst `project_of` zu nichts auf, sodass der Gast-Zugang sie ablehnt. `PROTOCOL` steht auf 6 ([ADR 059](059-remote-sessions.md), Nachtrag); einen Sprint über mehrere Instanzen gibt es nicht (Taiga 19).
- **MCP.** Der Schlüssel bindet weiter jeden Aufruf an seine Session ([ADR 046](046-mcp-zugang.md)) und damit an ihr Vorhaben oder ihren Sprint. Kein Argument benennt einen Sprint.

## Basis (Lane sprint-basis)

- **Tabelle `sprints`** (Migration 044) mit Titel, Ziel, Zeitraum (`starts_on`, `ends_on` als `JJJJ-MM-TT`, nur Anzeige), „Parallel max.“, `paused`, `started`, Workspace, Master, Umsetzung und den Zeiten nach RFC 3339. Dazu `sessions.sprint_id`, `projects.sprint_id` und `implementations.sprint_id`. `implementations` wird neu aufgebaut, weil SQLite NOT NULL nicht entfernen kann. Die Migration beginnt mit der Zeile `-- foreign_keys: off`; `db::migrations::run` schaltet für sie die Fremdschlüssel aus, sonst löschte `DROP TABLE` Phasen und Änderungen über `ON DELETE CASCADE`. Vor dem Commit prüft `run` `PRAGMA foreign_key_check` und rollt bei einem Verstoß zurück. Index 036 (`implementations_one_unfinished_per_master`) entsteht neu. Geprüft an einer Kopie einer Datenbank im Stand 0.80.0 (45 Umsetzungen, 1272 Stationen): gleiche Zeilenzahlen vor und nach, keine Verstöße.
- **Zuhause im Kern.** `Session.project_id` ist im ganzen Kern `Option`, daneben `sprint_id`. `Home` (Vorhaben, Sprint) fasst zusammen, wer Workspace und Ordner teilt: `home_members` statt `project_members` für Ticket-Worktrees, Git-Sperre, Changes, Artefakte und `verwalter_get_sessions`; `create_fresh_in(Home)` legt die Station einer Sprint-Umsetzung im Sprint an. Wo ein Vorhaben fehlt, gilt eine Session des Sprints wie die eines eigenen, nie pausierten Vorhabens mit Stufe „normal“: Warteschlange (`QueueEntry` mit `projectId: null`, `sprintId`), Selbstfreigabe (Vorgabe der Einstellungen), kein TL;DR eines Vorhabens, keine Pause. Dashboard und Leiste zeigen Sessions und Umsetzungen ohne Vorhaben nicht; ihre Oberfläche bringt der Abschnitt „Oberfläche“.
- **`sprint_create`** prüft Eingabe und Betriebsart (nur „Claude“, wie „Plane Vorhaben“), legt Zeile, Workspace und Sprint-Master an (Session ohne Vorhaben, Nummer 1, Modell und Denkaufwand aus dem Aufruf). Der Planungsauftrag nennt Sprint, Ziel und Zeitraum vor dem Auftrag. Er wartet als eigene Nachricht im Posteingang (Taiga 190); der Master steht so lange auf „pausiert“, und ein Durchgang der Warteschlange oder „Jetzt senden“ gibt ihn frei (`deliver_user_messages`, `session_tools.rs`). „Fortsetzen“ tut bei jeder Session nichts, die noch keinen Zug hatte und deren eigene Nachricht wartet; sie startet über die Warteschlange oder „Jetzt senden“, beide mit `plan_prompt` und Wächter. Das ist eine Ausnahme zu [ADR 068](068-globale-warteschlange.md) D6. Die Freigabe schickt den ersten Zug eines Sprint-Masters, solange sein Sprint keine Umsetzung hat, als Planungszug: `plan_prompt` an den Agenten, Wächter wie ADR 062. Legt der Sprint-Master mit `implementation_create` eine Umsetzung an, bekommt sie `sprintId` statt `projectId` und wird die Umsetzung des Sprints. Bis die Sprint-Stationen da sind, plant er nur mit den heutigen Stationsarten.
- **`sprint_update`** ändert Titel, Ziel, Zeitraum und „Parallel max.“; ein fehlendes Feld bleibt, `null` leert ein nullbares. **`sprint_delete`** lehnt ab, sobald eine Station der Sprint-Umsetzung gestartet ist. Sonst beendet es die Agenten der Sprint-Sessions und löscht Sessions, Umsetzung, Zeile und Workspace; Vorhaben, die der Sprint angelegt hat, verlieren nur den Verweis. Jede Änderung meldet `sprints://changed` mit der ganzen Liste.
- **`Registry::sprint_of_session`** nennt den Sprint der Session selbst oder den, der ihr Vorhaben angelegt hat. **`Registry::project_is_paused`** ist wahr, wenn die eigene Stufe pausiert ist oder der Sprint des Vorhabens (`projects.sprint_id`) pausiert ist; die Warteschlange hält solche Vorhaben wie pausierte, ihre eigene Stufe bleibt. Den Befehl `sprint_set_paused` bringt der Abschnitt „Sprint-Stationen“.
- **`verwalter_get_sessions`** nennt einer Session des Sprints die Sessions ihres Sprints und unter `sprintProjectMasters` die Master der Vorhaben mit `projects.sprint_id` = ihr Sprint: je Vorhaben die Master seiner unfertigen Umsetzungen, sonst dessen Session mit der kleinsten Nummer.
- **Prompt-Texte** an den Agenten bleiben gleich, auch für Sessions eines Sprints („Artefakte dieses Vorhabens“, „Sessions dieses Vorhabens“): Der Sprint ist für sie das Vorhaben, in dem sie arbeiten. Eigene Wortlaute für den Sprint misst der Abschnitt „Freiheiten im Sprint“ am kleinsten Modell.

## Sprint-Stationen

Lane `sprint-stat` (Task 357, Migration 046). Vertrag V-S oben.

- **Art „Vorhaben“** (`StationKind::Project`, Text „Vorhaben“). Der Planer gibt je Station `kind: "project"` und `project: { name, repositories, group?, priority? }`; `brief` wird Auftrag des Masters, `agent`, `model`, `effort` und `prompt` gelten für dessen Session. `by`, `skill` und die Felder von Befehls- und Nachricht-Station sind an ihr verboten. Repositories sind Pfade oder Namen bekannter Repositories, die Gruppe ein Name; beides löst `resolve_sprint_project` beim Anlegen und noch einmal beim Start auf. In der Umsetzung eines Sprints sind nur Sprint-Stationen und Stationen „durch dich“ erlaubt, in der eines Vorhabens keine Sprint-Station (`model::check_kinds_at_home` in `check_new_stations`, also bei `implementation_create`, `implementation_set_phases` und `implementation_edit`; der Satz nennt Feld und Grund). Eine Sprint-Station bekommt keine Fix-Runde: Der Sprint-Master gibt zurück.
- **Speicher.** Migration 046 hängt die Spalten `project_name`, `project_repositories` (JSON-Liste), `project_group`, `project_priority`, `child_project_id` und `child_master_session_id` an `implementation_stations` (`ProjectStationRow`).
- **Start ohne Tor.** Wie Befehls- und Nachricht-Stationen startet eine fällige Sprint-Station im Durchgang der Warteschlange ohne Platz (`project_station::due_in_pass` wählt sie, `start_due` startet sie, beides in `run_pass`), aber nur in einer scharfen Umsetzung: Nach einem Neustart der App startet keine von selbst, bevor ein Ereignis ihrer Umsetzung kommt (Critical Rule 4). Der Beginn steht zuerst in der Datenbank (`begin_project_run`): nie zweimal und mit der Automatik höchstens „Parallel max.“ gestartete, nicht angenommene Sprint-Stationen je Sprint, in derselben Anweisung gezählt, sodass auch ein zweiter Durchgang die Grenze nicht überschreitet. ▶ geht über „Parallel max.“ hinaus wie bei Agent-Stationen über die globale Grenze, startet aber in einem pausierten Sprint nichts. Danach entsteht das Vorhaben sofort (`create_sprint_project`: `projects.sprint_id`, Gruppe, Priorität, Repositories, eigener Workspace), darin der Master „pausiert“ mit der ersten Nachricht als wartender eigener Nachricht (Taiga 190): Er wartet wie jede Session auf einen Platz der globalen Grenze, nicht am Tor vorbei. Die Freigabe schickt den ersten Zug als Planungszug (`plan_prompt` und Wächter wie ADR 062; `plans_sprint` erkennt den Kind-Master an seinem Merker). Scheitert der Start vor dem Vorhaben (unbekanntes Repository, gelöschter Typ), steht der Grund in `start_error` und die Station wieder bereit. Der erste Start setzt `sprints.started`.
- **Erste Nachricht** des Kind-Masters (`project_station::first_message`): Sprint, Sprint-Ziel, Sprint-Station (Kennung · Name, Vorhaben), Sprint-Master (Nummer, Titel, ID), Auftrag samt Übergabenotizen, Ergebnisse der Vorgänger und der Satz, wie er meldet. Abweichung vom Brief: Den Planungsauftrag setzt die Freigabe als festen Teil davor (`plan_prompt` endet mit „Mein Auftrag:“ und diesem Text), nicht dahinter; so bleibt es derselbe Weg wie bei „Plane Vorhaben“ und beim Sprint-Master. Die Lane `sprint-frei` misst die Wortlaute an Haiku.
- **Bindung.** Die Station kennt ihr Vorhaben und dessen Master über `child_project_id` und `child_master_session_id`, nie über `session_id`: Der Kind-Master hat kein `station_of`, deshalb greifen S6 (eine Station legt keine Umsetzung an) und D9 (eine Station schreibt nur ihrem Master) an ihm nicht. Im Speicher trägt er `sprint_station_of` (die Umsetzung des Sprints), beim App-Start aus der Datenbank (`child_master_sessions`). Bestimmt der Benutzer im Kind-Vorhaben einen neuen Master (`implementation_set_master`), ziehen Bindung und Merker nach (`hand_over_child_master`).
- **Melden, Annehmen, Zurückgeben.** `implementation_complete_station` findet die Station über die Session; hat die keine, über `project_station_of_master`. Das Zugende des Kind-Masters geht an den Haken der Sprint-Umsetzung (`SessionState::reporting_for`) und weckt den Sprint-Master nur, wenn eine Meldung liegt (`wakes_after_turn`): Als Master seiner eigenen Umsetzung beendet der Kind-Master ständig Züge, die den Sprint-Master nichts angehen. Er weckt einmal je Meldung, nicht je Zug: Der Schlüssel für „genau einmal“ (`wake::WakeEvent`) nimmt bei einer gemeldeten Sprint-Station statt der Zugmarke die Zeit der Meldung (`project_station::wake_marker`). Weitere Züge ohne neue Meldung wecken nicht, eine neue Meldung nach einer Rückgabe weckt wieder. Annehmen verlangt Meldung und beendeten Zug des Kind-Masters (`reporting_session`); danach plant die Umsetzung des Sprints weiter, und die nächste Sprint-Station startet von selbst. Eine Rückgabe geht als Nachricht an den Kind-Master, höchstens `MAX_RETURNS` wie bei jeder Station.
- **Ansicht.** `StationView.project` trägt Name, Repositories, Gruppe, Priorität, Bindung, `progress` (angenommene von allen Stationen der Umsetzungen des Kind-Vorhabens) und `masterState` (Status der Kind-Master-Session). Zustand der Station: „startet“ zwischen Beginn und Vorhaben, „läuft“ mit Vorhaben, „gemeldet“ mit Meldung, „fertig“ nach der Annahme.
- **Pausieren und Abbrechen (V8).** `sprint_set_paused(id, paused)` (Befehl, `LocalOnly`, kein MCP-Werkzeug) schreibt `sprints.paused`: Es startet keine neue Sprint-Station, die Vorhaben des Sprints gelten über `project_is_paused` als pausiert, ihre eigene Priorität bleibt gespeichert; Fortsetzen lässt einen Durchgang laufen. Abbrechen ist `implementation_cancel` der Sprint-Umsetzung: Es setzt `sprints.cancelled_at`, startet keine Sprint-Station mehr und stoppt keinen Kind-Master, denn eine Sprint-Station hat keine eigene Session; die Vorhaben laufen weiter.
- **Planer-Werkzeug `sprint_context`** (Werkzeugsatz `sprint_`, nur für den Sprint-Master): bekannte Repositories mit Pfad und Name, Gruppen, Prompt-Vorlagen mit ID und Name; Agententypen liest weiter `implementation_agent_types`. Der Planungsauftrag von `sprint_create` nennt das Werkzeug und die Art „Vorhaben“.
- **Lesegrenze (S2).** Der Sprint-Master trägt `read_only_dirs`: Workspace und Haupt-Checkouts der Sessions aller Vorhaben mit `projects.sprint_id` = sein Sprint, neu gesetzt nach jedem angelegten Kind-Vorhaben und beim App-Start (`refresh_sprint_reads`). Sie gehen als `Read(//…/**)` in `--allowedTools`; eine `Read`-Regel ohne `Edit`-Regel mit demselben Muster ist ein Ordner nur zum Lesen: Claude bekommt `Edit(//…/**)` und `Write(//…/**)` in `--disallowedTools` (`worktrees::write_denials`), der eigene Agent einen Ordner in `Roots.readonly` (`standalone::paths::read_only_roots`), Codex schreibt dort nicht, weil `writableRoots` nur Ticket-Worktrees aus `Edit`-Regeln aufnimmt. Die Nebenfrage bekommt dieselben Regeln (ADR 044). **Wirksam** beim nächsten Start des Agenten des Sprint-Masters: Ein laufender Agent behält seine Argumente; die Ordner eines neuen Kind-Vorhabens gelten ab dem nächsten Zug nach einem Neustart der App, nachdem der Verwalter seinen Agenten beendet hat (etwa im Leerlauf oder beim Abbrechen) oder nach „Neu starten“. Ein Repository, das ein Kind-Vorhaben später bekommt, kommt erst beim nächsten Start der App in die Lesegrenze, denn `refresh_sprint_reads` läuft nur beim Anlegen eines Kind-Vorhabens und beim App-Start. Bis dahin kann der Sprint-Master es nicht lesen, schreiben kann er dort ohnehin nicht. **Grenze:** Ein schreibender Bash-Befehl im Workspace oder Haupt-Checkout eines Kind-Vorhabens fällt nicht unter diese Regeln (siehe Sicherheitsgrenze).

## Freiheiten im Sprint

## Oberfläche

Lane `sprint-ui` (Task 359, keine Migration, kein Protokoll). Der Entwurf liegt unter `docs/design/2026-11-30_sprint/`.

- **Leiste (L-A).** Ein Abschnitt „Sprints“ steht über der Liste „Vorhaben“. Ein Sprint ist eine Zeile mit Name, Zeitraum, Ziel, Verzug und dem Fortschritt „angenommene/alle Sprint-Stationen“; darunter stehen sein Master (die Session mit eigener Zeile) und seine Vorhaben. Ein Vorhaben steht nur unter dem offenen Sprint, der es angelegt hat (Platz: `childProjectId` der Sprint-Stationen, in Plan-Reihenfolge); nach Abschluss oder Abbruch des Sprints steht es in der allgemeinen Liste, nach Gruppe wie heute. „Neuer Sprint“ steht unter „Neues Vorhaben“.
- **Neuer Sprint.** Name, Ziel, Zeitraum (nativer Datumswähler), „Parallel max.“ (leer = unbegrenzt), Auftrag an den Planer mit Prompt-Vorlagen, Modell und Denkaufwand → `sprint_create`; danach öffnet sich der Chat des Sprint-Masters. Gestartet wird erst mit „▶ Sprint starten“.
- **Verzug** ist eine Anzeige aus Zeitraum und heutigem Datum (vor dem Beginn, im Zeitraum, am Endtag noch im Zeitraum, danach „n Tage Verzug“, ohne Ende nie überzogen, nach Abschluss oder Abbruch keiner). Der Verwalter startet und stoppt nichts nach Kalender.
- **Sprint-Ansicht.** Die Ansicht der Umsetzung des Sprints (`ImplementationView` mit `sprint`): Kopf „Sprint › Name“ mit Ziel, Zeitraum, Verzug, „Parallel max.“ und „n von m angenommen“; „▶ Sprint starten“ (`implementation_start`, nur vor dem Start), „Pausieren“ und „Fortsetzen“ (`sprint_set_paused`), „Abbrechen“ (`implementation_cancel`; laufende Vorhaben laufen weiter). Zeitleiste und Karten wie die Umsetzungsansicht; die Karte einer Sprint-Station zeigt Vorhaben mit Sprung hinein, Repositories, Gruppe, Priorität, Fortschritt „n von m“ und den Zustand des Masters mit Sprung zu ihm. Ohne Plan zeigt ein Klick auf den Sprint den Chat des Masters. „Neue Lane“, „Neue Rückfrage“ und den Wechsel des Masters bietet die Sprint-Ansicht nicht an.
- **Postfach.** Je Sprint ein Ordner `sprint:<Sprint-ID>` im Abschnitt „Sprints“ mit den Karten des Sprint-Masters und aller Vorhaben seiner Sprint-Stationen. Das Dashboard des Kerns nimmt den Sprint dafür als „Vorhaben“ des Sprint-Masters (`dashboard_snapshot`: ID und Titel des Sprints, keine Gruppe); ein Gast sieht ihn nie, weil er ihn nicht hält. Auch die Umsetzung des Sprints steht als Ablauf im Ordner (`flow_facts`: Heimat ist das Vorhaben, sonst der Sprint), damit die Karten „bereit zum Start“ und „durch dich“ ihrer Stationen dort stehen.
- **„Fortsetzen“ und die Warteschlange.** Wartet die eigene Nachricht einer pausierten Session auf einen Platz (`QueueEntry` der Art `message`), zeigen Kopf der Session, Karte „Pausiert“ und Sammelaktion statt „Fortsetzen“ den Zustand „wartet auf einen Platz“: Die Session startet über die Warteschlange, `resume` tut bei ihr nichts. Die Oberfläche nimmt dafür, was die Warteschlange schon liefert; sie kennt `has_agent_history` nicht und zeigt den Zustand auch bei einer pausierten Session mit Verlauf, deren Nachricht wartet.

## Verworfen

- **Verborgenes Sprint-Vorhaben** (Empfehlung der Planung): Es hätte jede Stelle mit Vorhaben unverändert gelassen, aber ein Vorhaben vorgetäuscht, das der Nutzer nicht angelegt hat und das Leiste, Gast und Warteschlange hätten ausblenden müssen. Der Nutzer wählte S1.
- **Planungsauftrag am Tor vorbei**, wie `create_project` und „Plane Vorhaben“ den Agenten heute starten: Ein Sprint-Master soll wie jede Session auf einen Platz warten.
