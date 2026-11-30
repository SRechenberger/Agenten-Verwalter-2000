// Anbieter einer Station (ADR 083, Abschnitt „Stationen“; ADR 048, Nachtrag): was die Stationskarte als
// Modell anbietet und beschriftet, wer von „Anbieter umstellen …“ erfasst wird und wann „Mit Claude
// wiederholen“ steht. Spiegelt `is_switchable` und `plan_retry` im Core, der beim Befehl noch einmal prüft.
// Reine Regeln, nur Typ-Importe (`pnpm selftest` fährt den Selbsttest direkt mit Node).
import type { Endpoint } from '../../lib/bindings/Endpoint.ts';
import type { EndpointChoice } from '../../lib/bindings/EndpointChoice.ts';
import type { ImplementationView } from '../../lib/bindings/ImplementationView.ts';
import type { PhaseView } from '../../lib/bindings/PhaseView.ts';
import type { StationView } from '../../lib/bindings/StationView.ts';

/** `<Endpunktname>/<Modell>`, wie die Werkzeuge es nennen (A6); ohne Endpunkt nur das Modell. */
export function choiceLabel(endpoints: readonly Endpoint[], choice: EndpointChoice): string {
  const endpoint: Endpoint | undefined = endpoints.find(
    (candidate: Endpoint) => candidate.id === choice.endpointId,
  );
  return endpoint === undefined ? choice.model : `${endpoint.name}/${choice.model}`;
}

type SwitchableStation = Pick<
  StationView,
  'kind' | 'byUser' | 'sessionId' | 'startedAt' | 'completedAt' | 'report' | 'state'
>;

/** Eine Agenten- oder Sprint-Station, die weder begonnen noch gemeldet noch fertig ist. Befehls-, Nachrichten-
 *  und eigene Stationen sind gesperrt. */
export function isSwitchable(station: SwitchableStation): boolean {
  return (
    (station.kind === 'agent' || station.kind === 'project') &&
    !station.byUser &&
    station.sessionId === null &&
    station.startedAt === null &&
    station.completedAt === null &&
    station.report === null &&
    station.state !== 'starting'
  );
}

export interface SwitchPreview {
  /** Stationen, die „Anbieter umstellen“ anfasst, als `planId`. */
  switching: string[];
  /** Stationen im Umfang, die bleiben (begonnen, gemeldet, fertig oder gesperrt), als `planId`. */
  kept: string[];
}

/** Wer im Umfang umgestellt wird und wer bleibt; `lane` ist der Schlüssel einer Lane, `null` die ganze Umsetzung. */
export function switchPreview(
  implementation: Pick<ImplementationView, 'phases'>,
  lane: string | null,
): SwitchPreview {
  const preview: SwitchPreview = { switching: [], kept: [] };
  for (const phase of implementation.phases as readonly PhaseView[]) {
    if (lane !== null && phase.key !== lane) {
      continue;
    }
    for (const station of phase.stations) {
      (isSwitchable(station) ? preview.switching : preview.kept).push(station.planId);
    }
  }
  return preview;
}

type RetryableStation = Pick<
  StationView,
  'kind' | 'byUser' | 'sessionId' | 'completedAt' | 'report' | 'state' | 'startError'
>;

/** „Mit Claude wiederholen“ steht an einer Agenten-Station, die auf einem Endpunkt lief (oder laufen sollte)
 *  und weder gemeldet noch fertig ist: bei Fehler, bei Zugende ohne Meldung oder ohne Session mit
 *  Startfehler. `onEndpoint`: die Session lief auf einem Endpunkt, bei einem Startfehler: die Station
 *  sollte auf einem laufen. */
export function canRetryWithClaude(station: RetryableStation, onEndpoint: boolean): boolean {
  if (
    !onEndpoint ||
    station.kind !== 'agent' ||
    station.byUser ||
    station.completedAt !== null ||
    station.report !== null
  ) {
    return false;
  }
  if (station.sessionId === null) {
    return station.startError !== null;
  }
  return station.state === 'error' || station.state === 'waitsForYou';
}
