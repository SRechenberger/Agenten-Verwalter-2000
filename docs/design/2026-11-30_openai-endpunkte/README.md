# Entwurf: OpenAI-kompatible Endpunkte (Taiga 200)

Herkunft: Entwurf der Planung 0.81.0 (Taiga 200, Planung 2026-11-30), hier unverändert als `entwurf-200-endpunkte.html` abgelegt. Die Seite ist ein statischer Entwurf mit vier Bildern:

1. Einstellungen › Agent: Abschnitt „Endpunkte“ mit Liste, Standardmodell und Grenzen je Anbieter.
2. Dialog „Endpunkt bearbeiten“: Felder, „Modelle abfragen“, Tabelle der Modelle mit Kontext, Bildern, Werkzeugen und Hinweis; Fehlerband bei 401; Ollama mit gesperrten Häkchen.
3. Wo eine Session zeigt, womit sie spricht (Anbieter-Marke).
4. Umsetzung: Anbieter je Station, „Anbieter umstellen“, „Mit Claude wiederholen“.

Gewählte Varianten (Nutzer, 2026-11-30):

- **A7** „Anbieter umstellen …“ sitzt im Kopf der Umsetzung, als Dialog mit Umfang (ganze Umsetzung oder eine Lane).
- **A13** Die Anbieter-Marke erscheint nur, wenn mindestens ein Endpunkt angelegt ist.
- **A14** Zeichen und Farben: ✳ Claude im Akzent, ◯ Endpunkt in Türkis, ◎ Codex in Violett.

Umgesetzt in dieser Lane (`endpunkte`) sind Bild 1 (Abschnitt „Endpunkte“) und Bild 2 (Dialog). Bild 3 und 4 folgen in den Lanes `anbieter` und `ep-stationen`. Abweichungen der Lane vom Entwurf: siehe ADR 083, Abschnitt „Endpunkte und Modellabfrage“. Belege des Probelaufs: `umsetzung/`.
