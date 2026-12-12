# Entwurf „Warteleiste“ (Taiga-Story 458, Release 0.83.1)

Anlass: Mit mehreren wartenden Nachrichten, eigenen (Story 190) und fremden (Story 218), schob sich der Verlauf nach oben
und eine offene Rückfrage stand nicht mehr direkt über der Eingabe. `entwurf.html` zeigt die Lösung in einer Variante:
Die wartenden Nachrichten stehen in einer Spalte am rechten Rand der Chat-Ansicht, im schmalen Fenster als Marke mit
Überlagerung. Er ist nachgebaut im Stil der App, hell und dunkel, ohne Screenshots. Kriterien und Entscheidungen stehen in
der Taiga-Story 458; die Umsetzung hält [ADR 068](../../decisions/068-globale-warteschlange.md) im Nachtrag 2026-12-09 fest.

Was er festlegt:

- **W1 Name und Ort:** „Warteleiste“ (im Glossar meint „Leiste“ allein die linke), Komponente in `src/features/queue/`,
  rechte Spalte von `.chat-view`, etwa 280 px, so hoch wie die Ansicht, scrollt für sich. Wartet nichts, gibt es weder
  Spalte noch Rand.
- **W2 Inhalt:** oben die eigenen Nachrichten mit Platz und „Jetzt senden“, je Nachricht Marke und „Verwerfen“; darunter
  die fremden mit Hinweis, Absender (Sprung), Betreff und Grund, ohne „Verwerfen“.
- **W3 Verlauf:** Wartende Einträge stehen nicht mehr im Verlauf; verworfene bleiben wie bisher, zugestellte rücken an
  ihre Stelle.
- **W4 Schmal:** Bei `@container main (max-width: 900px)` bleibt eine Marke mit Uhr und Anzahl unter der TL;DR-Karte; ein
  Klick klappt die Leiste als Überlagerung auf, Marke, × oder Escape klappen sie ein. Der Zustand wird nicht gespeichert. Umgesetzt: Aufgeklappt ersetzt der Kopf mit × die Marke, × oder Escape klappen ein.
- **W5 Texte:** alle neuen Texte in `queueTexts.ts`, Fälle in `queueTexts.selftest.ts`.
- **W6 Doku:** Nachtrag in ADR 068 und 078, Glossar, Code-Map.
- **W7 Gast:** dieselbe `ChatView`, `useForeignWaiting` liest am Gast `remote_inbox_list`.
- **W8 Nachweis:** Probelauf vorher und nachher mit Bildern unter `umsetzung/`.
