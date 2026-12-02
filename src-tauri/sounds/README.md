# Töne des Tonsignals

`bell.wav`, `drop.wav`, `knock.wav`, `chirp.wav`, `gong.wav` (Glocke, Tropfen, Klopfen, Zirpen, Gong): die eingebauten
Töne des Tonsignals ([ADR 088](../../docs/decisions/088-tonsignal.md)). Mono, 16 Bit, 48 kHz, unter 1 s, mit kurzem
Ein- und Ausblenden, Spitzenpegel −3 dBFS. Der Kern bettet sie mit `include_bytes!` ein (`src-tauri/src/sounds/mod.rs`).

Herkunft und Lizenz: selbst erzeugt von `scripts/sounds.ts` (`node scripts/sounds.ts`), aus Sinusschwingungen und einem
festen Rauschen, ohne fremdes Material; jeder Lauf liefert dieselben Bytes. Die Töne stehen unter CC0 (gemeinfrei,
<https://creativecommons.org/publicdomain/zero/1.0/>). Ändert sich das Skript, werden die Dateien neu erzeugt und
mit eingecheckt.
