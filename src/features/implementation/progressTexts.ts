// Texte von Fortschritt und Plan-Änderung ohne Abhängigkeit von der Oberfläche, damit ein Selbsttest sie
// unter Node lädt (`progressTexts.selftest.ts`); `implementationTexts.ts` führt sie weiter.
import type { ImplementationView } from '@/lib/bindings/ImplementationView';

/** „6 von 16 fertig“; ist alles fertig, „· Umsetzung fertig“ dahinter, nicht bei einer abgebrochenen. */
export function progressLine(
  implementation: Pick<
    ImplementationView,
    'stationsDone' | 'stationsTotal' | 'finishedAt' | 'cancelledAt'
  >,
): string {
  const done: string = `${String(implementation.stationsDone)} von ${String(implementation.stationsTotal)} fertig`;
  return implementation.finishedAt === null || implementation.cancelledAt !== null
    ? done
    : `${done} · Umsetzung fertig`;
}

/**
 * Zeile der Marke auf der Linie. Eine Änderung, die im Sprint sofort wirkte (`atOnce`), nennt das statt
 * „von dir übernommen“: Der Benutzer hat sie nicht übernommen.
 */
export function changeMarkerText(sessionNumber: number, atOnce: boolean = false): string {
  const origin: string = sessionNumber === 0 ? '' : ` · aus #${String(sessionNumber)}`;
  return `Plan geändert${origin} · ${atOnce ? 'im Sprint sofort übernommen' : 'von dir übernommen'}`;
}
