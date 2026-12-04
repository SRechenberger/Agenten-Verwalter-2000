# Probelauf der Station Lane aktivitaet (Taiga 386)

Zweiter Probelauf, getrennt vom Lauf der Umsetzung (eine Ebene höher), auf dem Stand nach Fix-Runde 2. Echte App unter
Linux (`pnpm tauri dev`, Vite-Port 1452 mit `--strictPort`, Xvfb :52, Wegwerf-`HOME`, Wegwerf-Datenbank mit allen
Migrationen, kein verlinktes `~/.claude`). Die Session läuft auf dem Endpunkt „Attrappe“ (`127.0.0.1:1455`, Python
`http.server` ohne Paket: `GET /v1/models` nennt `attrappe-1` mit Werkzeugen, `POST /v1/chat/completions` streamt per SSE
einen `tool_call` Bash mit `description`, nach dem Ergebnis Text). Szenario `fg`: `sleep 3; echo fertig`. Szenario `bg`:
zwei Skripte mit `run_in_background` und Zeilen `[i/10]` (3 s) und `[i/6]` (5 s). Eingaben per XTEST auf :52, Fenstergröße
per Xlib auf :52. Messungen im DOM über einen Lese-Treiber, den eine Vite-Konfiguration außerhalb des Repos einhängt (kein
Code des Repos geändert). Log der App: `probelauf.txt`, Log der Attrappe: `attrappe.txt`, Wartezeile: `wartezeile.txt`.

| Kriterium | Weg | Beleg | Erwartet | Tatsächlich | Urteil |
|---|---|---|---|---|---|
| A1 (12) | Nachricht „Noch einmal bitte“ an die Session, Szenario `fg`, Bilder alle 0,4 s | `a1-arbeitszeile-gruppe-karte.png`, `a1-karte-fertig.png`, `attrappe.txt` | Beschreibung in Werkzeuggruppe, Arbeitszeile und Karte; Systemprompt mit „Shell-Befehle: Gib bei jedem Bash …“ | Gruppe „Bash Drei Sekunden warten und fertig melden“, Arbeitszeile „Drei Sekunden warten und fertig melden … · 1 Aufruf“, Karte „Skript“ mit Beschreibung, Befehl darunter, „0:01 · noch ~0:05“, danach „fertig · 0:03“. Jede Anfrage im Log: „SYSTEMPROMPT enthält den Absatz“. | belegt |
| A2 (1) | Bereich zu, zwei laufende Skripte, Fenster 1600, 1457, 1456, 1440 px; je DOM-Messung (Breite Container `main`, Beschriftung sichtbar, Überlappung aller Blätter der Kopfzeile, Überlauf der Kopfzeile) | `a2-fenster-1600-kopf.png`, `a2-fenster-1457-kopf.png`, `a2-fenster-1457.png`, `a2-fenster-1456-kopf.png`, `a2-fenster-1440-kopf.png` | 1201 bis 1400: „Aktivität n“ mit Namen, nichts überlappt; bis 1200 nur Symbol und Zahl | `main` 1344 und 1201: „2 Aktivität“, Beschriftung sichtbar; `main` 1200 und 1184: nur Symbol und „2“. Bei allen vier Breiten 0 Überlappungen, Überlauf 0. Die Grenze 1400 selbst ist nicht gemessen (Bildschirm 1600 px, Seitenleiste 256 px). | belegt |
| A3 (3) | Zwei Karten „Zehn Schritte zählen“ aufklappen (eine laufend, eine fertig), Reiter „Scratchpad“, zurück zu „Aktivität“; nach dem Ende der Skripte im Leerlauf wiederholt; `aria-expanded` aller Karten gelesen | `a3-1-aufgeklappt.png`, `a3-2-scratchpad.png`, `a3-3-zurueck.png`, `a3-4-zurueck-leerlauf.png` | Karte noch aufgeklappt | Vor und nach dem Wechsel dieselben zwei Karten `aria-expanded="true"`, im Lauf und im Leerlauf. Die Liste ist nach dem Zurückwechseln sofort gefüllt. | belegt |
| A4 (17) | Session mit Terminal-Dock und Bereich Aktivität, dann „Probe-Sprint“ in der Seitenleiste; DOM: sichtbare `.terminal-dock`, `.xterm`, `.activity-area`, `.activity-card` | `a4-1-vorhaben-mit-dock-und-aktivitaet.png`, `a4-2-sprint-ansicht.png`, `a4-3-sprint-knopf-geklickt.png` | kein Dock, kein Bereich Aktivität dieser Session | Vorher Dock (1 xterm), Bereich und 8 Karten; in der Sprint-Ansicht 0 von allem. Nebenbefund: Der Knopf `>_` im Kopf der Sprint-Ansicht steht auf gedrückt (`aria-pressed="true"`, `--active`), obwohl es dort kein Dock gibt; ein Klick schaltet nur den Zustand um (kein Dock erscheint), und dieser gilt nach der Rückkehr in die Session. | belegt, Nebenbefund |
| A5 (5) | Szenario `bg`, Wartezeile alle 0,5 s gelesen | `wartezeile.txt`, `a5-1-zwei-skripte-fortschritt.png` | „· n Skripte“ in der Wartezeile | „Zehn Schritte zählen … · 2 Skripte · 0:08 [Balken] 3/10 · noch ~0:10“ | belegt |
| A5 (7) | dieselbe Messung, bis 10/10 | `wartezeile.txt`, `a5-2-zehn-von-zehn.png` | Restdauer springt zwischen zwei Ausgaben nicht; 10/10 voll, ohne Rest | Zwischen zwei Ausgaben fällt die Restdauer nur (etwa 3/10: ~0:15 → ~0:10), neu gerechnet wird sie nur mit einer neuen Ausgabe. Bei 10/10 „10/10“, Balken `run-meter__bar--measured`, `aria-valuenow="100"`, keine Restdauer. | belegt |
| A5 (2) | Szenario `bg`, laufende Karte „Zehn Schritte zählen“ oben aufgeklappt (ihre Ausgabe wächst alle 3 s um eine Zeile), Liste oben, Sprung per Klick auf die Chat-Zeile „Sechs Teile laufen lassen“ der vorigen Runde (Ziel sichtbar unter der wachsenden Karte); während der 1,6 s des Sprungs alle 50 ms Lage des Ziels (`.activity-card--flash`), `scrollTop` der Liste, Höhe und Lage der wachsenden Karte | `a5-3-sprung-wachsende-karte.png`, Messwerte unten | Solange der Sprung gilt, bleibt das Ziel stehen, wenn eine Karte darüber wächst (Liste korrigiert die Lage) | Drei Treffer innerhalb des Sprungs: Karte darüber wächst 193→212, 231→250, 269→288 px; das Ziel rutscht jedes Mal um dieselben 19 px (664→683, 702→721, 740→759), `scrollTop` bleibt 0. Die Korrektur greift nicht. Ursache im Code: `shouldAdjustScrollPositionOnItemSizeChange` ist in `@tanstack/virtual-core` 3.17.11 eine Eigenschaft der Instanz (`index.d.ts` Zeile 118, gelesen in `resizeItem`), keine Option; `VirtualPanelList.tsx` gibt sie im Options-Objekt an `useVirtualizer` (per Spread, daher kein Typfehler), dort wird sie nie gelesen. | verfehlt |
| Befund 4 | — | — | — | durch Test belegt, in der App offen (braucht Claude) | offen |

## Messwerte A5 (2)

Je Sprung: Millisekunde nach dem Klick, dann `Ziel oben, Ziel unten, scrollTop, Höhe wachsende Karte, Lage wachsende Karte`
(Liste ab y = 44, Höhe 856). Nach 1,25 bis 1,5 s endet der Sprung (kein Ziel mehr markiert).

```text
[0, 664,752,0,193,66]  [1100, 683,771,0,212,66]
[0, 702,790,0,231,66]  [1000, 721,809,0,250,66]
[0, 740,828,0,269,66]  [1050, 759,847,0,288,66]
```

Gegenprobe der Messung: Liegt die wachsende Karte ganz über der Ansicht (oben −333 px), korrigiert schon der Standard der
Bibliothek (`scrollTop` 399→418 bei 19 px Wachstum, Ziel bleibt bei 811). Trennscharf ist nur der Fall oben, in dem die
Karte über dem Ziel sichtbar ist.

## Probelauf 2

Nach Fix-Runde 3, gleicher Aufbau wie oben (`pnpm tauri dev`, Vite 1452 mit `--strictPort`, Xvfb :52, Attrappe auf
`127.0.0.1:1455`, Wegwerf-`HOME` und -Datenbank, kein Claude). Wiederholt sind nur A5 (2) und A4 (Knopf `>_`). Vor der
Messung sechs Runden: `bg`, `bg`, `fg`, `fg`, `bg`, dann die Messrunde `bg` (danach eine zweite Messrunde `bg`).

| Kriterium | Weg | Beleg | Erwartet | Tatsächlich | Urteil |
|---|---|---|---|---|---|
| A5 (2) | Laufende Karte „Zehn Schritte zählen“ oben aufgeklappt (wächst alle 3 s um eine Zeile), Liste oben, Sprung per Klick auf die Chat-Zeile „Sechs Teile laufen lassen“ der vorigen Runde (Ziel: deren fertige Karte, sichtbar unter den laufenden Karten); während des Sprungs alle 50 ms Lage des Ziels, `scrollTop`, Höhe und Lage der wachsenden Karte; zwei Runden mit je acht bis zehn Sprüngen | `p2-a5-2-sprung-ziel-bleibt.png` (Bereich mitten im Sprung: Ziel markiert, Karte oben um 19 px hinausgeschoben), Messwerte unten | Ziel bleibt stehen (±1 px), `scrollTop` wächst um das Wachstum der Karte darüber | Sechs Treffer im Sprung: Karte wächst je 18 bis 19 px, das Ziel bleibt auf den Pixel stehen (442, 461, 499, 423, 461, 499), `scrollTop` wächst um genau das Wachstum (0→19, 0→19, 0→18 je Runde). | belegt |
| A4 (Knopf) | Session mit offenem Dock (1 Terminal), dann „Probe-Sprint“, dort Strg+Ö (XTEST, Taste auf :52 als `odiaeresis` belegt), zurück in die Session; Gegenprobe Strg+Ö in der Session (zweimal) | `p2-a4-1-session-mit-dock.png`, `p2-a4-2-sprint-ohne-knopf.png`, `p2-a4-4-zurueck-in-session.png`, `p2-a4-5-gegenprobe-strg-oe-in-session.png` | Kein Knopf `>_` in der Sprint-Ansicht; Strg+Ö ändert dort nichts; nach der Rückkehr Dock wie vorher | Sprint-Ansicht: 0 Knöpfe „Terminal ein-/ausblenden“, Kopf „Sprint Probe-Sprint Ablauf ⇄ Anbieter umstellen …“, 0 Dock, 0 xterm; nach Strg+Ö unverändert (Bild gleich). Zurück in der Session: Dock 1, xterm 1, Knopf `>_1` gedrückt, wie vorher. Gegenprobe: In der Session schließt Strg+Ö das Dock und öffnet es wieder, die Taste kommt also an. | belegt |

## Messwerte A5 (2), Probelauf 2

Je Sprung: Millisekunde nach dem Klick, dann `Ziel oben, Ziel unten, scrollTop, Höhe wachsende Karte, Lage wachsende Karte`
(Liste ab y = 44, Höhe 856). Nur die Sprünge mit Wachstum während des Sprungs; in den übrigen fiel keine neue Zeile in die
1,35 bis 1,5 s.

```text
Runde 1  [0, 442,530,0,231,66]  [1400, 442,530,19,250,47]
Runde 1  [0, 461,549,0,250,66]  [100,  461,549,19,269,47]
Runde 1  [0, 499,587,0,288,66]  [150,  499,587,18,306,48]
Runde 2  [0, 423,511,0,212,66]  [300,  423,511,19,231,47]
Runde 2  [0, 461,549,0,250,66]  [500,  461,549,19,269,47]
Runde 2  [0, 499,587,0,288,66]  [1100, 499,587,18,306,48]
```

Vergleich mit dem ersten Lauf: Dort rutschte das Ziel jedes Mal mit (664→683, 702→721, 740→759), `scrollTop` blieb 0.
Die Lage ist dieselbe (wachsende Karte oben sichtbar, Ziel sichtbar darunter, Liste oben), die Höhe des Ziels nicht: Im
ersten Lauf lag zwischen beiden eine aufgeklappte fertige Karte (aus A3). Ein Sprung am Ende von Runde 1 fiel auf das Ende
des Skripts: Die Karte wechselt nach „Fertig“ und ordnet die Liste um (Ziel 517→472); das ist kein Wachstum und zählt
nicht.
