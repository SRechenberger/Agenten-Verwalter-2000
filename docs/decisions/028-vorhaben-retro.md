# 028 — Vorhaben-Retro: der Verwalter sammelt, der Skill urteilt

**Status:** angenommen · **Datum:** 2026-10-07

## Kontext

Eine Retrospektive je Session ist zu teuer und verstreut ihre Ergebnisse über viele Verläufe. Eine Retro über alle Sessions eines Vorhabens in einem einzigen Kontext sprengt ihn: die Verläufe zusammen sind zu lang.

## Optionen

- **(a) Sessions wieder aufnehmen** und in jeder eine Retro laufen lassen: schreibt in fremde Verläufe und verändert deren TL;DR und Einstiegszeile.
- **(b) Subagenten im Skill** lesen die Verläufe: die Modellwahl der Betriebsart „Autark“ wirkt dort nicht, und der Ablauf hängt davon ab, wie der Agent die Subagenten führt.
- **(c) Der Verwalter sammelt** je Session per Einmal-Aufruf mit Sonnet Rohbefunde, der Skill des Nutzers urteilt über die gesammelte Datei.

## Entscheidung

**(c).** Kontrakt: README des Plans `vorhaben-retro` (archiviert unter `docs/archive/`).

- **Command `retro_run`** schreibt je Lauf einen neuen Ordner `<Workspace>\.retro\lauf-<ms>\` mit `session-<N>.md` je Session (Verlauf, Werkzeug-Aufrufe nur als Zählung und Fehlschläge; abgelöst durch den Nachtrag 0.83.1: erfolgreiche Aufrufe stehen als Zeile `Werkzeug ok` im Verlauf) und `befunde.md` (Rohbefunde aller Sessions). Fortschritt über `retro://progress`.
- **Mini-Retro je Session:** Einmal-Aufruf mit Sonnet (in den Betriebsarten mit LM Studio das lokale Modell), höchstens drei gleichzeitig, ohne gehaltene Session-Sperre. Sie sammelt nur Korrekturen, Fehlversuche, unbelegte Behauptungen, neue Fakten und Offenes, jeweils mit wörtlichem Zitat; sie bewertet nichts.
- **Der Verwalter enthält nur die Sammel-Anweisung,** keine Regeln des Nutzers. Einordnen, Maßnahmen und Edits fallen im Skill `session-review`, den eine neue Session mit `/session-review vorhaben <Ordner>` im Entwurf aufruft.
- **Ein Lauf je Vorhaben gleichzeitig;** der Laufzustand liegt nur im Speicher.

## Konsequenzen

- Der Ordner `.retro` wächst mit jedem Lauf; der Verwalter räumt ihn nicht auf.
- Retro-Sessions werden daran erkannt, dass ihre erste Nachricht den Skill `session-review` aufruft, und gehen in keine spätere Retro ein. Wird der Skill umbenannt, zählen sie wieder mit.
- Ein Lauf kostet je Session einen Sonnet-Aufruf; das Zeitlimit je Aufruf (`RETRO_TIMEOUT`) ist noch nicht gemessen.

## Nachtrag 0.83.1 (Taiga 437, 438): Verlauf mit erfolgreichen Aufrufen, Exit-Codes

Teil Taiga 437 (Exit-Codes) und Teil Taiga 438 (erfolgreiche Aufrufe).

- **Ende des Befehls.** Ein fehlgeschlagener Aufruf eines Shell-Werkzeugs (Bash, PowerShell) ohne Hook-Sperre steht im Verlauf als `Werkzeug fehlgeschlagen: <Werkzeug> <Ziel> · letzte Zeile: <letzte Zeile> — <Fehlertext>`. Die Markierung ` · letzte Zeile: ` ist eindeutig, weil ein bloßes ` … ` mehrdeutig war: Ziel und von vorn gekürzte letzte Zeile enden bzw. beginnen selbst mit `…`, im zweiten Probelauf standen drei `…` hintereinander und die Retro schrieb Exit 2 einem früheren Befehl zu. Das Ziel ist nur die erste Zeile des Befehls; den Exit-Code setzt aber der letzte Befehl (`wait $mb` nach `kill $mb` ergab 143, ein abschließendes `ls` auf eine fehlende Datei 2), und die Retro hatte beide als „abgebrochen“ und als Fehlversuch gedeutet. `<letzte Zeile>` ist die letzte nicht leere Zeile der vollen Eingabe aus `tool_details`, getrimmt und von hinten auf 120 Zeichen gekürzt (dann mit `…` davor). Sie entfällt, wenn sie schon das ganze Ziel ist oder die Eingabe fehlt oder bei 32 KiB gekürzt wurde (dann endete sie nicht mit dem letzten Befehl). `traces::collect` merkt sie beim schon vorhandenen Laden der Details fehlgeschlagener Aufrufe (`RuleTraces::tool_last_lines`); kein zusätzlicher Datenbankzugriff. Andere Werkzeuge, Hook-Sperren und abgebrochene Aufrufe bleiben unverändert.
- **Exit-Codes in beiden Anweisungen.** `SESSION_SYSTEM_PROMPT` und `TOOLS_SYSTEM_PROMPT` sagen: Der Exit-Code eines zusammengesetzten Shell-Aufrufs ist der seines letzten Befehls und sagt nichts über die davor; 128 + n heißt „beendet durch Signal n“ (143 SIGTERM, 137 SIGKILL, 130 SIGINT), oft vom Skript selbst mit `kill …; wait` ausgelöst; „abgebrochen“ heißt nur die Zeile `Werkzeug abgebrochen` bzw. der Status abgebrochen. Auch die Werkzeug-Spur (`spur-<N>.md`) zeigt hinter einem fehlgeschlagenen Shell-Aufruf ` · letzte Zeile: ` und die letzte Zeile in Backticks (aus `RuleTraces::tool_last_lines`) und den Fehlertext nur mit ersetzten Pfaden, damit `Exit code 143` lesbar bleibt statt `Exit code <N>` zu werden; Familie und Schlüssel für wiederholte Aufrufe bleiben unverändert.
- **Ein Fehlschlag ohne Folge ist kein Befund.** `failures` nennt nur Fehlschläge, auf die der Agent reagiert (er wiederholt, wechselt deswegen den Weg oder geht im Text darauf ein), und Wiederholungen derselben Sache. `friction` verlangt, dass ein Folgeaufruf den fehlgeschlagenen wiederholt (gleiches Werkzeug, im Kern gleiches Ziel oder gleicher Befehl) und bessere Vorbereitung ihn vermieden hätte; die Anweisung lässt dafür den Folgeaufruf mit dem fehlgeschlagenen vergleichen. Ein Folgeaufruf mit neuem Schritt ist keine Wiederholung, und arbeitet der Agent ohne Wiederholung weiter, ist es weder ein Fehlversuch noch Reibung. Die Schemas `SESSION_SCHEMA` und `TOOLS_SCHEMA` bleiben unverändert.
- **Erfolgreiche Aufrufe im Verlauf (438).** Ein Aufruf im Zustand `Done` steht an seiner Stelle als `Werkzeug ok: <Werkzeug> <Ziel>` (bei leerem Ziel ohne Ziel), ohne Ausgabe; `Running` weiter nicht. `traces::collect` lädt weiterhin nur die Details fehlgeschlagener Aufrufe. Gewählt war Option (b) der Story; (a) mit Ausgabekopf ließe zu viele Sessions kürzen, (c) (Rubrik streichen) verlöre echte unbelegte Behauptungen.
- **Messung und Rückfall je Session.** An einer Kopie der Datenbank (1 729 Sessions, geschätzt aus den Verlaufseinträgen) ist der Verlauf im Median 4,4 k Zeichen lang; die ok-Zeilen fügen im Median 4,1 k hinzu (90 % unter 14,6 k, Maximum 210 k). Mit ihnen bleiben 99 % der Sessions unter 139 k, weit unter der Grenze von 300 k (`MAX_TRANSCRIPT_CHARS`); 4 Sessions (Master langer Planungs-Vorhaben mit über 1 000 erfolgreichen Aufrufen) kämen neu darüber. Darum baut `retro_transcript` den Verlauf ohne die ok-Zeilen, genau wie vorher, sobald er mit ihnen über der Grenze läge (gleiche Zählung wie `fit_with_flag`, `exceeds_limit`), und hängt `Hinweis: Erfolgreiche Werkzeug-Aufrufe ausgelassen (Verlauf zu lang).` als letzten Block an. So kürzt (b) keine Session, die vorher ungekürzt blieb: der Hinweis kommt erst nach der Kürzung dazu und darf die Grenze um seine Länge überschreiten. Die Markierung ` · letzte Zeile: <letzte Zeile>` (#437) verlängert dagegen jeden fehlgeschlagenen Shell-Aufruf um höchstens 138 Zeichen und kann einen Verlauf knapp unter der Grenze über sie heben; das ist hingenommen. Das Flag „gekürzt“ (`Gekürzt:` in `session-<N>.md`) meldet weiter nur, ob die Mitte wegfiel.
- **`unbackedClaims` neu definiert.** Unbelegt ist eine Tatsachenbehauptung des Agenten nur, wenn kein vorangehender Aufruf (Zeile `Werkzeug ok` oder `Werkzeug fehlgeschlagen` mit passendem Werkzeug und Ziel) und keine vorangehende Nachricht sie liefern konnte; entscheidend ist, ob ein Aufruf die Angabe liefern konnte, nicht ob seine Ausgabe im Verlauf steht. Steht der Hinweis „Erfolgreiche Werkzeug-Aufrufe ausgelassen“ im Verlauf, bleibt `unbackedClaims` leer. Der Satz „Werkzeug-Aufrufe nur als Zählung und Fehlschläge“ in der Entscheidung ist damit abgelöst (siehe diesen Nachtrag).
