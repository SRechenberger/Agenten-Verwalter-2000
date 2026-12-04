import { invoke } from '@tauri-apps/api/core';
import type { SoundSource } from '@/lib/bindings/SoundSource';

/** Spielt einen Ton im Kern auf dem Standard-Ausgabegerät dieses Rechners (ADR 088, 089) und kehrt zurück, sobald der
 *  Strom läuft. `volume` 0 bis 1. Die einzige Stelle, die `sound_play` aufruft. Liefert den Satz, wenn die Datei eines
 *  Klangthemas nicht spielte und der Standardton der Art klang, sonst `null`.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `internal` (Gerät lässt sich nicht öffnen) */
export async function playSound(source: SoundSource, volume: number): Promise<string | null> {
  return invoke<string | null>('sound_play', { source, volume });
}
