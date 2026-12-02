// Erzeugt die fünf eingebauten Töne des Tonsignals (ADR 088) nach `src-tauri/sounds/<id>.wav`: mono, 16 Bit, 48 kHz, unter 1 s, Spitze −3 dBFS.
// Läuft mit `node` direkt: `node scripts/sounds.ts [<Ausgabeordner>]`. Die Töne sind selbst erzeugt (CC0), ohne Zufall: gleicher Lauf, gleiche Bytes.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const RATE = 48000;
const PEAK = 10 ** (-3 / 20);
const FADE_IN_S = 0.004;
const FADE_OUT_S = 0.03;

type Voice = (t: number) => number;

const TAU = 2 * Math.PI;

function render(seconds: number, voice: Voice): Float64Array {
  const out = new Float64Array(Math.round(seconds * RATE));
  for (let i = 0; i < out.length; i += 1) out[i] = voice(i / RATE);
  return out;
}

// Rauschen aus einem festen Zahlenfolge-Erzeuger, damit der Lauf wiederholbar bleibt.
function noise(): () => number {
  let state = 12345;
  return () => {
    state = (state * 1103515245 + 12345) % 2147483648;
    return state / 1073741824 - 1;
  };
}

const decay = (t: number, tau: number): number => Math.exp(-t / tau);

// Sinus, dessen Frequenz in `length` Sekunden linear von `from` nach `to` gleitet und dann bei `to` bleibt.
function sweep(t: number, from: number, to: number, length: number): number {
  const phase =
    t <= length
      ? from * t + ((to - from) * t * t) / (2 * length)
      : from * length + ((to - from) * length) / 2 + to * (t - length);
  return Math.sin(TAU * phase);
}

const bell: Voice = (t) =>
  [1, 2.76, 5.4, 8.93].reduce((sum, ratio, k) => sum + Math.sin(TAU * 880 * ratio * t) * decay(t, 0.28 / (1 + k * 0.7)) / (1 + k), 0);

const drop: Voice = (t) => sweep(t, 500, 1500, 0.09) * decay(t, 0.09);

const knock: Voice = (() => {
  const random = noise();
  const hit = (t: number): number => (Math.sin(TAU * 140 * t) + 0.3 * random() * decay(t, 0.004)) * decay(t, 0.035);
  return (t) => hit(t) + (t >= 0.2 ? 0.8 * hit(t - 0.2) : 0);
})();

const chirp: Voice = (t) => {
  const note = (u: number): number => (u >= 0 ? sweep(u, 2200, 3600, 0.06) * decay(u, 0.05) : 0);
  return note(t) + 0.8 * note(t - 0.11);
};

const gong: Voice = (t) =>
  [1, 1.5, 2.02, 2.76, 4.1].reduce((sum, ratio, k) => sum + Math.sin(TAU * 196 * ratio * t) * decay(t, 0.5 / (1 + k * 0.5)) / (1 + k * 0.6), 0) *
  Math.min(t / 0.012, 1);

const SOUNDS: Record<string, { seconds: number; voice: Voice }> = {
  bell: { seconds: 0.9, voice: bell },
  drop: { seconds: 0.35, voice: drop },
  knock: { seconds: 0.5, voice: knock },
  chirp: { seconds: 0.3, voice: chirp },
  gong: { seconds: 0.98, voice: gong },
};

function toWav(samples: Float64Array): Buffer {
  const fadeIn = Math.round(FADE_IN_S * RATE);
  const fadeOut = Math.round(FADE_OUT_S * RATE);
  const faded = samples.map((value, i) => value * Math.min(1, i / fadeIn, (samples.length - 1 - i) / fadeOut));
  const top = faded.reduce((max, value) => Math.max(max, Math.abs(value)), 0);
  const data = Buffer.alloc(faded.length * 2);
  faded.forEach((value, i) => data.writeInt16LE(Math.round((value / top) * PEAK * 32767), i * 2));
  const header = Buffer.alloc(44);
  header.write('RIFF', 0);
  header.writeUInt32LE(36 + data.length, 4);
  header.write('WAVEfmt ', 8);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20);
  header.writeUInt16LE(1, 22);
  header.writeUInt32LE(RATE, 24);
  header.writeUInt32LE(RATE * 2, 28);
  header.writeUInt16LE(2, 32);
  header.writeUInt16LE(16, 34);
  header.write('data', 36);
  header.writeUInt32LE(data.length, 40);
  return Buffer.concat([header, data]);
}

const outDir = process.argv[2] ?? join(import.meta.dirname, '..', 'src-tauri', 'sounds');
mkdirSync(outDir, { recursive: true });
for (const [id, { seconds, voice }] of Object.entries(SOUNDS)) {
  writeFileSync(join(outDir, `${id}.wav`), toWav(render(seconds, voice)));
  console.log(`${id}.wav`);
}
