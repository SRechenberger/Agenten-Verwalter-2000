# Entwurf „Session-Dateien“ (Taiga 292 Stufe 2 und 387, Release 0.83.0)

`entwurf-session-dateien.html` zeigt nur, was neu ist oder der Fork anders macht als Upstream: den Knoten
„Session-Dateien“ unter den Repository-Knoten, die Datei-Ansicht mit vier Knöpfen und gesperrtem Standardprogramm, die
Form des Reiters „Dateien“ ohne Repository, den Sprung eines Dateilinks aus dem Chat und den Gast, der nur liest. Er ist
nachgebaut im Stil der App (keine Screenshots), hell und dunkel; der Schalter oben wechselt das Schema.

Herkunft: Entwurf der Planung 0.83.0 auf Grundlage der Stories 292 und 387 und der Entscheidungen der Planung vom
2026-12-04. Die Herkunft der Upstream-Stände steht im Nachtrag Stufe 2 von ADR 091.

Was der Entwurf festlegt ([ADR 091](../../decisions/091-betrachter.md), Nachtrag Stufe 2, und
[ADR 090](../../decisions/090-dateien-ansicht.md)):

- **Knoten im selben Baum:** Er hängt unter den Repository-Knoten und an keiner Reichweite: Er zeigt immer alle
  Sessions des Vorhabens. Im Ort Session steht die eigene Gruppe oben, trägt „diese Session“ und ist offen; im Ort
  Übersicht sind alle Gruppen zu. In der Ansicht einer Umsetzung gibt es ihn nicht. Der Kopf zählt Sessions und Dateien.
- **Orte je Session:** „Scratchpad“, „Scratchpad Kommandozeile“, „Weitere Orte“ (Ordner als ganzer Pfad, links
  gekürzt). „verlinkt“ trägt eine Datei, die die Session genannt, aber nicht geschrieben hat.
- **Datei-Ansicht:** Pfadkette „Session-Dateien / #n / Ort / Name“, Größe und Zeit, die Knöpfe „In VS Code öffnen“,
  „Im Ordner zeigen“, „Mit Standardprogramm öffnen“ (bei einem Typ, der ein Programm starten könnte, gesperrt, mit dem
  Satz darunter) und „Pfad kopieren“. Bild, Video, Ton und PDF zeigt der Betrachter, alles andere der Text wie in
  „Dateien“.
- **Gast:** Liste und Lesen laufen über den Host; der Gast sieht nur „Pfad kopieren“, keinen Betrachter und keinen
  Link im Chat auf eine Session-Datei.
- **Schlanke Form ohne Repository:** keine Leiste, keine Übersicht, kein Verlauf, keine Git-Seite, kein Zähler am
  Reiter; ohne geöffnete Datei steht „Keine Datei geöffnet“.
- **Sprung aus dem Chat:** „In Dateien öffnen“ (mit „· Zeile n“) bei einer Session-Datei, „In Artefakte öffnen“ bei
  einer Datei in `.artefakte`.

Die Bilder der Umsetzung liegen unter `umsetzung/`, je Teil hell und dunkel (`-hell`, `-dunkel`): `u1-*.png` Knoten
und Datei-Ansicht, `u2-*.png` Sprung und Form ohne Repository. Sie stammen aus der App mit Wegwerf-Daten
(Datenbank, Scratchpads, `session_files` und `session_links` per SQLite gesetzt, Anzeige `Xvfb`):

- `u1-pdf`, `u1-bild`: Datei im Betrachter, mit den vier Knöpfen und der Pfadkette; `u1-text`: Text mit Zeilennummern in
  einem Unterordner; `u1-gesperrt`: Skript mit gesperrtem „Mit Standardprogramm öffnen“ und dem Satz darunter;
  `u1-weitere-orte`: „Weitere Orte“ mit Ordner als ganzem Pfad und der Marke „verlinkt“;
- `u1-uebersicht`: Ort Übersicht, alle Gruppen zu, ohne „diese Session“; `u1-umsetzung`: Ort Umsetzung, ohne Knoten.
- `u2-ohne-repository-leer`, `-datei`, `-uebersicht`: schlanke Form im Vorhaben „Notizen“ ohne Repository, in der Session ohne und mit geöffneter Datei und in der Übersicht (Gruppe zu). `u1-gesperrt` zeigt seit ui-2 den gesperrten Knopf blass mit Sperr-Zeiger.

Nur von Hand zu prüfen sind der Sprung aus dem Chat (er braucht einen Verlauf mit Dateilink), der Gast (er ist ein zweites Gerät mit Fernsteuerung; die Sperre der Knöpfe am Gast sitzt
in `SessionFileViewer`, Bedingung `useSessionIsRemote`), das Aufklappen mit sehr langen Listen und der gelöschte Zustand
einer offenen Datei. Auf dem Xvfb zeigt WebKit den Inhalt einer PDF im Betrachter nicht, die Kopfzeile des Betrachters
steht. Abweichungen vom Entwurf stehen im Abschnitt „Oberfläche“ des Nachtrags in ADR 091.
