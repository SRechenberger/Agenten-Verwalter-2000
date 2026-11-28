# 082 — Master warmhalten: Ping an den Prompt-Cache

**Status:** umgesetzt (Taiga 142, Task 319; keine Migration) · **Datum:** 2026-11-28

## Kontext

Der Master einer Umsetzung ruht oft Stunden zwischen zwei Stationen. Sein Verlauf liegt im Prompt-Cache ([ADR 033](033-warnhinweise.md)), der nach einer Stunde ohne Anfrage verfällt; der nächste echte Zug schreibt ihn dann neu zum vollen Preis. Eine Nebenfrage ([ADR 044](044-nebenfragen.md)) liest den Cache und verlängert damit seine Haltedauer.

## Entscheidung

- **H1 Regel (`next_ping_at`, reine Regel mit Fakten wie `compact::wanted`):** Ein Ping ist 55 Minuten (feste Konstante) nach der letzten Anfrage fällig (`prompt_cache.anchor_at` oder der letzte Versuch, je nachdem, was später war), wenn alle gelten: Master einer unfertigen Umsetzung; Betriebsart Claude; kein laufender Zug und Status `completed` oder `waiting`; `compacted_at` nicht gesetzt; die Haltedauer ist nicht die 5-Minuten-Dauer; das Vorhaben ist nicht pausiert (`Registry::project_is_paused`, [ADR 068](068-globale-warteschlange.md)); die Zeit seit `last_activity_at` ist kleiner als die Ruhezeit; die Einstellung ist nicht leer. Sonst gibt es keinen Ping. Auch ein überfälliger Ping nach einer Pause der App hält die Ruhezeit ein.
- **H2 Ping (`run_ping`):** über dieselben Argumente wie die Nebenfrage (`common_args`, `--resume <id> --fork-session --no-session-persistence`), Modell aus `state.model`, ohne Eintrag in `state.side` (zählt nicht zur Grenze der Nebenfragen, erscheint nicht im Fenster) und ohne Platz der Warteschlange. Der Text bittet um ein Wort und um keine Werkzeuge. Scheitert der Ping, steht eine Zeile im Protokoll der Session, nichts im Chat; einen zweiten Versuch gibt es erst zum nächsten fälligen Zeitpunkt (`warm_ping_at` hält den Versuch, nur im Speicher).
- **H3 Tacho und Anzeige:** Die Zeile `ping-<uuid>` in `token_usage` zählt wie die einer Nebenfrage bei der Session des Masters, danach `tempo::notify_changed`. `prompt_cache.anchor_at` wird neu gesetzt, damit die Anzeige der Session stimmt; `ttl_ms` bleibt, und nach einem Compact bleibt auch der Anker.
- **H4 Einstellung (W4):** `master_warm_hours`, 1 bis 24, Standard 8, leer = Aus; Zeile „Master warmhalten bis … Stunden Ruhe“ unter „Master zusammenfassen ab … Tokens“. Gilt für die ganze App.
- **H5 Takt:** Die Prüfung läuft im Takt des Reapers (alle 15 Sekunden, `warm_tick` neben `quota_tick`), je Session ohne eigenen Faden; nur der Ping selbst läuft in einem Thread.
- **H6 Nachweis (W3):** Die Probe `warm-probe --measure` (Standard 65 Minuten, zwei kleine Sessions gegen die echte Kommandozeile) schickt einer Session nach `n − 10` Minuten einen Ping über `run_ping` und beiden nach `n` Minuten einen echten Zug (`run_turn`); sie druckt `cache_read_input_tokens` und `cache_creation_input_tokens` dieses Zuges. Erwartet: Mit Ping liest der Zug den Cache (mindestens 90 % des Präfixes), ohne Ping schreibt er ihn neu. Die Zahlen des Probelaufs stehen unter `docs/design/2026-11-27_master-warmhalten/umsetzung/`.

## Grenzen

- Der Ping läuft im Rechte-Modus `dontAsk` und ohne Fallback-Modell. Ändert eines davon den Präfix der Anfrage gegenüber dem Hauptprozess (Plan-Modus, siehe ADR 044), liest der Ping einen anderen Cache und hält den des Masters nicht warm; dann zeigt die Messung es, die Regel ändert sich nicht.
- Ein Ping kostet jedes Mal einen Lesezugriff auf den ganzen Verlauf. Darum gibt es die Ruhezeit.
- Gelesen wird nur, was der Anker meldet: Ein Ping nach einem Neustart der App ohne Anker bleibt aus, bis der nächste Zug einen setzt.

## Verworfen

- Ein Ping über den Hauptprozess: Er wäre ein Zug im Chat und zählte als Aktivität.
- Ein eigener Faden je Session: Der Reaper tickt ohnehin.
