# Töne des Tonsignals

`bell.wav`, `drop.wav`, `knock.wav`, `chirp.wav`, `gong.wav` (Glocke, Tropfen, Klopfen, Zirpen, Gong): die eingebauten
Töne des Tonsignals ([ADR 088](../../docs/decisions/088-tonsignal.md)). Mono, 16 Bit, 48 kHz, unter 1 s, mit kurzem
Ein- und Ausblenden, Spitzenpegel −3 dBFS. Der Kern bettet sie mit `include_bytes!` ein (`src-tauri/src/sounds/mod.rs`).

Herkunft und Lizenz: selbst erzeugt von `scripts/sounds.ts` (`node scripts/sounds.ts`), aus Sinusschwingungen und einem
festen Rauschen, ohne fremdes Material; jeder Lauf liefert dieselben Bytes. Die Töne stehen unter CC0 (gemeinfrei,
<https://creativecommons.org/publicdomain/zero/1.0/>). Ändert sich das Skript, werden die Dateien neu erzeugt und
mit eingecheckt.

## Test-Töne der Klangthemen

`testdata/tone.ogg` (Vorbis, mono), `testdata/tone.mp3` (mit ID3v2-Kopf) und `testdata/tone-stereo.wav` (Stereo): je ein Sinus
von 0,3 s, unter 20 KB, nur für die Tests der Wiedergabe und des Imports (`src-tauri/src/sounds/mod.rs`, `src-tauri/src/skins/tests.rs`;
[ADR 089](../../docs/decisions/089-klangthemen.md)). Selbst erzeugt mit `ffmpeg` aus einem Sinus, ohne fremdes Material, CC0:

```sh
ffmpeg -f lavfi -i "sine=frequency=440:duration=0.3:sample_rate=22050" -ac 1 -c:a libvorbis -q:a 0 testdata/tone.ogg
ffmpeg -f lavfi -i "sine=frequency=660:duration=0.3:sample_rate=22050" -ac 1 -c:a libmp3lame -b:a 32k -id3v2_version 3 -write_id3v2 1 testdata/tone.mp3
ffmpeg -f lavfi -i "sine=frequency=880:duration=0.3:sample_rate=11025" -ac 2 -c:a pcm_s16le testdata/tone-stereo.wav
```

Längere Töne (über 5 s) erzeugt der Test selbst mit `hound` in einem Puffer.
