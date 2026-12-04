# Entwurf „Dateien“ (Taiga 291, Release 0.83.0)

`entwurf-dateien.html` zeigt nur, was der Fork anders macht als der Entwurf der Ansicht „Dateien“ von Upstream: den
Reichweiten-Wähler mit Standard je Ort (Session, Übersicht, Umsetzung), den Hinweis zur Reichweite, den Kopf einer Datei
mit Größe und Zeit und die Beschriftung der Dateilinks. Er ist nachgebaut im Stil der App (keine Screenshots), hell und
dunkel; der Schalter oben wechselt den Ort.

Herkunft: Entwurf der Planung 0.83.0 auf Grundlage der Story 291 und der Entscheidungen der Planung vom 2026-12-04.
Aufbau, Baum, Übersicht, Datei, Suche und Git-Seite folgen dem Entwurf von Upstream (dessen ADR 067); den findet man im
Upstream-Repository unter `docs/archive/2026-11/2026-11-18_dateien-ansicht/artifacts/` mit den Bildern
`01-uebersicht.png` bis `06-git-seite.png`.

Was der Entwurf festlegt ([ADR 090](../../decisions/090-dateien-ansicht.md)):

- **Wähler statt Session-Filter:** Gruppen „Vorhaben“, „Umsetzungen“, „Sessions“; der Eintrag, der an diesem Ort ohne
  Wahl gilt, trägt „Standard hier“. In der Session heißt die eigene Session „Diese Session · #n“. Die Wahl gilt je
  Ansicht und wird nicht gespeichert; ein Wechsel lädt „Geändert“ (`changes_load(reach)`) und den Verlauf
  (`files_history(reach)`) neu, „Alle Dateien“ ist von der Reichweite unabhängig.
- **Hinweis zur Reichweite** (`REACH_TEXT`) unter der Überschrift der Übersicht, in der Farbe des Wartens.
- **Kopf einer Datei:** Größe und Zeit auch für Dateien aus Repositories (Follow-up d, `FileContent.bytes` und
  `modifiedAt`); fehlt dem Dateisystem die Zeit, fehlt nur dieser Teil.
- **Beschriftung der Dateilinks** nach dem Ergebnis von `file_link_resolve` (Follow-up c): „In Dateien öffnen“,
  „Im Standardprogramm öffnen ↗“, „Datei suchen“.

Abweichungen der Umsetzung vom Entwurf: Der Wähler führt nur Sessions mit Repository auf (die übrigen haben keine
Änderungen), die Umsetzung nur mit Anker; er hat ein Suchfeld wie Upstreams Session-Filter. Die Knöpfe „Standard“ in
der Leiste setzen die Wahl zurück.
