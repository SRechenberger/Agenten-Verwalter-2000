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

- **Command `retro_run`** schreibt je Lauf einen neuen Ordner `<Workspace>\.retro\lauf-<ms>\` mit `session-<N>.md` je Session (Verlauf, Werkzeug-Aufrufe nur als Zählung und Fehlschläge) und `befunde.md` (Rohbefunde aller Sessions). Fortschritt über `retro://progress`.
- **Mini-Retro je Session:** Einmal-Aufruf mit Sonnet (in den Betriebsarten mit LM Studio das lokale Modell), höchstens drei gleichzeitig, ohne gehaltene Session-Sperre. Sie sammelt nur Korrekturen, Fehlversuche, unbelegte Behauptungen, neue Fakten und Offenes, jeweils mit wörtlichem Zitat; sie bewertet nichts.
- **Der Verwalter enthält nur die Sammel-Anweisung,** keine Regeln des Nutzers. Einordnen, Maßnahmen und Edits fallen im Skill `session-review`, den eine neue Session mit `/session-review vorhaben <Ordner>` im Entwurf aufruft.
- **Ein Lauf je Vorhaben gleichzeitig;** der Laufzustand liegt nur im Speicher.

## Konsequenzen

- Der Ordner `.retro` wächst mit jedem Lauf; der Verwalter räumt ihn nicht auf.
- Retro-Sessions werden daran erkannt, dass ihre erste Nachricht den Skill `session-review` aufruft, und gehen in keine spätere Retro ein. Wird der Skill umbenannt, zählen sie wieder mit.
- Ein Lauf kostet je Session einen Sonnet-Aufruf; das Zeitlimit je Aufruf (`RETRO_TIMEOUT`) ist noch nicht gemessen.

## Nachtrag 0.83.1 (Taiga 437, 438): Verlauf mit erfolgreichen Aufrufen, Exit-Codes

Teil Taiga 437 (Exit-Codes); den Teil zu Taiga 438 (erfolgreiche Aufrufe) ergänzt die Umsetzung von 438 an dieser Stelle.

- **Ende des Befehls.** Ein fehlgeschlagener Aufruf eines Shell-Werkzeugs (Bash, PowerShell) ohne Hook-Sperre steht im Verlauf als `Werkzeug fehlgeschlagen: <Werkzeug> <Ziel> … <letzte Zeile> — <Fehlertext>`. Das Ziel ist nur die erste Zeile des Befehls; den Exit-Code setzt aber der letzte Befehl (`wait $mb` nach `kill $mb` ergab 143, ein abschließendes `ls` auf eine fehlende Datei 2), und die Retro hatte beide als „abgebrochen“ und als Fehlversuch gedeutet. `<letzte Zeile>` ist die letzte nicht leere Zeile der vollen Eingabe aus `tool_details`, getrimmt und von hinten auf 120 Zeichen gekürzt (dann mit `…` davor). Sie entfällt, wenn sie schon das ganze Ziel ist oder die Eingabe fehlt oder bei 32 KiB gekürzt wurde (dann endete sie nicht mit dem letzten Befehl). `traces::collect` merkt sie beim schon vorhandenen Laden der Details fehlgeschlagener Aufrufe (`RuleTraces::tool_last_lines`); kein zusätzlicher Datenbankzugriff. Andere Werkzeuge, Hook-Sperren und abgebrochene Aufrufe bleiben unverändert.
- **Exit-Codes in beiden Anweisungen.** `SESSION_SYSTEM_PROMPT` und `TOOLS_SYSTEM_PROMPT` sagen: Der Exit-Code eines zusammengesetzten Shell-Aufrufs ist der seines letzten Befehls und sagt nichts über die davor; 128 + n heißt „beendet durch Signal n“ (143 SIGTERM, 137 SIGKILL, 130 SIGINT), oft vom Skript selbst mit `kill …; wait` ausgelöst; „abgebrochen“ heißt nur die Zeile `Werkzeug abgebrochen` bzw. der Status abgebrochen.
- **Ein Fehlschlag ohne Folge ist kein Befund.** `failures` nennt nur Fehlschläge, auf die der Agent reagiert (er wiederholt, wechselt deswegen den Weg oder geht im Text darauf ein), und Wiederholungen derselben Sache. `friction` verlangt, dass ein Folgeaufruf den fehlgeschlagenen wiederholt (gleiches Werkzeug, im Kern gleiches Ziel oder gleicher Befehl) und bessere Vorbereitung ihn vermieden hätte; die Anweisung lässt dafür den Folgeaufruf mit dem fehlgeschlagenen vergleichen. Ein Folgeaufruf mit neuem Schritt ist keine Wiederholung, und arbeitet der Agent ohne Wiederholung weiter, ist es weder ein Fehlversuch noch Reibung. Die Schemas `SESSION_SCHEMA` und `TOOLS_SCHEMA` bleiben unverändert.
