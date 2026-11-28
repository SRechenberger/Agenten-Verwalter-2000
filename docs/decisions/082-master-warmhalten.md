# 082 — Master warmhalten: Ping an den Prompt-Cache

**Status:** umgesetzt (Taiga 142, Task 319; keine Migration) · **Datum:** 2026-11-28

## Kontext

Der Master einer Umsetzung ruht oft Stunden zwischen zwei Stationen. Sein Verlauf liegt im Prompt-Cache ([ADR 033](033-warnhinweise.md)), der nach einer Stunde ohne Anfrage verfällt; der nächste echte Zug schreibt ihn dann neu zum vollen Preis. Eine Nebenfrage ([ADR 044](044-nebenfragen.md)) liest den Cache und verlängert damit seine Haltedauer.

## Entscheidung

- **H1 Regel (`next_ping_at`, reine Regel mit Fakten wie `compact::wanted`):** Ein Ping ist 55 Minuten (feste Konstante) nach der letzten Anfrage fällig (`prompt_cache.anchor_at` oder der letzte Versuch, je nachdem, was später war), wenn alle gelten: Master einer unfertigen Umsetzung; Betriebsart Claude; kein laufender Zug und Status `completed` oder `waiting`; `compacted_at` nicht gesetzt; die Haltedauer ist nicht die 5-Minuten-Dauer; das Vorhaben ist nicht pausiert (`Registry::project_is_paused`, [ADR 068](068-globale-warteschlange.md)); die Zeit seit `last_activity_at` ist kleiner als die Ruhezeit; die Einstellung ist nicht leer; der Cache ist noch warm (`now < prompt_cache.anchor_at + ttl_ms`, der Anker ist die letzte erfolgreiche Anfrage). Sonst gibt es keinen Ping. Grund der letzten Bedingung: Ein Ping auf einen verfallenen Cache schriebe den ganzen Verlauf neu (etwa 2× statt 0,1×) und spart nichts, denn der nächste echte Zug hätte genau einmal geschrieben; „warmhalten“ ist kein „neu aufwärmen“.
- **H2 Ping (`run_ping`):** über dieselben Argumente wie die Nebenfrage (`common_args`, `--resume <id> --fork-session --no-session-persistence`), Modell aus `state.model`, ohne Eintrag in `state.side` (zählt nicht zur Grenze der Nebenfragen, erscheint nicht im Fenster) und ohne Platz der Warteschlange. Der Text bittet um ein Wort und um keine Werkzeuge. Scheitert der Ping, steht eine Zeile im Protokoll der Session, nichts im Chat; einen zweiten Versuch gibt es nicht: `warm_ping_at` hält den Versuch (nur im Speicher) und verschiebt den nächsten fälligen Zeitpunkt, der dann hinter dem Ende der Haltedauer liegt (Anker T, Versuch T+55, T+110 ist zu spät), bis der nächste Zug einen neuen Anker setzt. Dasselbe gilt nach einer Pause der App über das Ende der Haltedauer hinaus.
- **H3 Tacho und Anzeige:** Die Zeile `ping-<uuid>` in `token_usage` zählt wie die einer Nebenfrage bei der Session des Masters, danach `tempo::notify_changed`. `prompt_cache.anchor_at` wird neu gesetzt, damit die Anzeige der Session stimmt; `ttl_ms` bleibt, und nach einem Compact bleibt auch der Anker.
- **H4 Einstellung (W4):** `master_warm_hours`, 1 bis 24, Standard 8, leer = Aus; Zeile „Master warmhalten bis … Stunden Ruhe“ unter „Master zusammenfassen ab … Tokens“. Gilt für die ganze App.
- **H5 Takt:** Die Prüfung läuft im Takt des Reapers (alle 15 Sekunden, `warm_tick` neben `quota_tick`), je Session ohne eigenen Faden; nur der Ping selbst läuft in einem Thread.
- **H6 Nachweis (W3):** Die Probe `warm-probe --measure` (Standard 65 Minuten, zwei kleine Sessions gegen die echte Kommandozeile) legt jede Session mit einem frischen `zug0` an und setzt sie gleich mit `zug1` (`--resume`) fort, dem Maßstab (siehe Grenzen). Sie schickt einer Session nach `n − 10` Minuten einen Ping über `run_ping` und beiden nach `n` Minuten einen echten Zug (`run_turn`); sie druckt `cache_read_input_tokens` und `cache_creation_input_tokens` dieses Zuges. Erwartet: Mit Ping liest der Zug den Cache (mindestens 90 % des Präfixes), ohne Ping schreibt er ihn neu. Die Zahlen des Probelaufs stehen unter `docs/design/2026-11-27_master-warmhalten/umsetzung/`.

## Grenzen

- **Rechte-Modus (gemessen, `docs/design/2026-11-27_master-warmhalten/umsetzung/diagnose.txt`):** Der Ping läuft in `dontAsk` und ohne Fallback-Modell, der Hauptprozess im Modus der Session. Der Modus ändert den Präfix nicht. Ein Ping in `auto` las 30012 Token aus dem Eintrag, den der Ping in `dontAsk` eben geschrieben hatte (B gegen A). Beide unterscheiden sich nur im neuen Zug am Ende, und den liest kein späterer Zug. Nach einem Zug mit `--resume` liest der Ping so viel wie der nächste echte Zug (je 30693 Token, 99 %). Ungemessen bleiben der Plan-Modus (siehe ADR 044) und das Fallback-Modell.
- **Erste Ruhe eines nie fortgesetzten Masters:** Den Präfix des ersten Zugs einer frischen Session liest kein späterer Aufruf. Ein Ping liest dort nur bis zum Ende des System-Prompts (25872 Token), und auch ein sofortiger echter Zug mit `--resume` liest nicht mehr (D, 25872). Beim ersten Resume bilden Fork und Resume den Verlauf zudem verschieden ab, und der nächste Zug liest nicht, was der Ping geschrieben hat. Der Ping schreibt dort also ohne Nutzen. In der App beendet der Reaper den ruhenden Hauptprozess nach 30 Minuten, der nächste Zug beginnt also ohnehin mit `--resume`. Der Ping hält deshalb jede Ruhe, nachdem der Master einmal fortgesetzt wurde, aber nicht seine erste. Die Probe misst darum erst ab einem fortgesetzten Zug.
- **Ungemessen:** Hauptprozesse über stream-json mit mehreren Zügen. Probe und Diagnose messen nur Prozesse mit einem Zug.
- **Weg nach oben:** ein Ping ohne Fork (`--resume <id> --no-session-persistence`, J in der Diagnose). Er las nach einem Resume 99,9 % und ließ das Transkript unverändert. Ob er die erste Ruhe hält, ist ungemessen. Er trüge dieselbe Session-ID wie ein noch laufender Hauptprozess, also müsste er warten, bis keiner mehr läuft.
- Ein Ping kostet jedes Mal einen Lesezugriff auf den ganzen Verlauf. Darum gibt es die Ruhezeit.
- Gelesen wird nur, was der Anker meldet: Ein Ping nach einem Neustart der App ohne Anker bleibt aus, bis der nächste Zug einen setzt.

## Verworfen

- Ein Ping über den Hauptprozess: Er wäre ein Zug im Chat und zählte als Aktivität.
- Ein eigener Faden je Session: Der Reaper tickt ohnehin.
