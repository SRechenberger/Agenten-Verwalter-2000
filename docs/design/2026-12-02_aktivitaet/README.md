# Bereich „Aktivität“ (Taiga 290, 295)

`entwurf.html` ist der Entwurf der Planung 0.82.0: Bereich rechts neben oder unter dem Chat, Karten nach Entwurf A,
Terminal-Dock, Arbeitszeile und Seitenleiste. Mit `#alle` am Ende der Adresse zeigt er rechts und unten, hell und dunkel.
Beschrieben in [ADR 085](../../decisions/085-aktivitaet.md).

## Entscheidungen der Story #290

- **E1** Ein ein- und ausblendbarer Bereich „Aktivität“ ersetzt das Hintergrund-Panel.
- **E2** Reiter Aktivität (Karten), Scratchpad, Nebenfragen.
- **E3** Die Zeile im Chat bleibt; ein Klick blendet den Bereich ein, wählt „Aktivität“, scrollt zur Karte und hebt sie hervor.
- **E4** Der Bereich geht nur von Hand auf; offen oder zu bleibt gespeichert; die Zahl der laufenden Einträge steht am Knopf.
- **E5** Die Seitenleiste zählt Agenten und Skripte.
- **E6** Subagenten speichern ihre Zwischentexte als Schritte; aufgeklappt stehen sie in der Karte.
- **E7** Skripte zeigen Zweck, Schätzung, Fortschritt und Restdauer („Befehle verstehen“).

## Entscheidungen der Planung

- **P1** Bereich und Terminal-Dock in derselben Lage: das Öffnen des einen schließt das andere; in verschiedenen Lagen beide offen.
- **P2** Arbeitszeile: Todo-Zeile vorn, Werkzeug dahinter (Lane `zeile`).
- **P3** Lage nur in den Einstellungen („Aktivität: rechts / unter dem Chat“); Breite `background`, Höhe `activityHeight`; offen oder zu ist `activity_open`, Standard zu.
- **P4** Seitenleiste: „1 Agent“, „n Agenten“, „1 Skript“, „n Skripte“ mit der Uhr des ältesten; bei genau einem Skript mit Schätzung ab 5 s die Restdauer.
- **P5** Knopf „Aktivität“ in der Kopfzeile, Zahl = alle laufenden Einträge.
