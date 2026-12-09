// Anbieter einer Station (ADR 083, Abschnitt „Stationen“; ADR 048, Nachtrag): was die Stationskarte als
// Modell anbietet und beschriftet, wer von „Anbieter umstellen …“ erfasst wird und wann „Mit Claude
// wiederholen“ steht. Spiegelt `is_switchable` und `plan_retry` im Core, der beim Befehl noch einmal prüft.
// Reine Regeln, nur Typ-Importe (`pnpm selftest` fährt den Selbsttest direkt mit Node).
import type { Endpoint } from '../../lib/bindings/Endpoint.ts';
import type { EndpointChoice } from '../../lib/bindings/EndpointChoice.ts';
import type { ModelId } from '../../lib/bindings/ModelId.ts';
import type { OperatingMode } from '../../lib/bindings/OperatingMode.ts';
import type { SessionSummary } from '../../lib/bindings/SessionSummary.ts';
import { agentNameOf, providerOf, type Provider } from '../../lib/provider.ts';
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

/** Das Endpunkt-Modell, auf dem die Station läuft oder laufen wird: vor dem Start das aufgelöste der Station,
 *  danach das ihrer Session; `null` ohne Endpunkt. Karte und Zeitleiste lesen es hier. */
export function stationEndpointOf(
  station: Pick<StationView, 'sessionId' | 'agentEndpoint'>,
  session: Pick<SessionSummary, 'endpoint'> | null,
): EndpointChoice | null {
  return station.sessionId === null ? station.agentEndpoint : (session?.endpoint ?? null);
}

/** Kommt das Endpunkt-Modell vom Typ (Station ohne Session, selbst ohne Wahl, Herkunft Typ), steht „Standard“
 *  gedrückt und heißt „Standard: <Beschriftung>“ statt des Modells der Regel (Taiga 366): die Beschriftung des
 *  Endpunkt-Modells; sonst `null`. */
export function typeEndpointLabel(
  station: Pick<StationView, 'sessionId' | 'endpoint' | 'agentEndpoint' | 'agentEndpointFrom'>,
  endpoints: readonly Endpoint[],
): string | null {
  if (
    station.sessionId !== null ||
    station.endpoint !== null ||
    station.agentEndpoint === null ||
    station.agentEndpointFrom !== 'type'
  ) {
    return null;
  }
  return choiceLabel(endpoints, station.agentEndpoint);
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
    station.report !== null ||
    station.state === 'discarded'
  ) {
    return false;
  }
  if (station.sessionId === null) {
    return station.startError !== null;
  }
  return station.state === 'error' || station.state === 'waitsForYou';
}

/** `onEndpoint` für `canRetryWithClaude`, wie `plan_retry` im Core: mit geladener Session nur deren Endpunkt
 *  (lief sie auf Claude, nie der von Station oder Typ), ohne Session (Startfehler) das Endpunkt-Modell von
 *  Station oder Typ oder der Standard-Endpunkt; solange die Session noch nicht geladen ist, das der Station. */
export function retriesFromEndpoint(
  station: Pick<StationView, 'sessionId' | 'agentEndpoint'>,
  session: Pick<SessionSummary, 'endpoint'> | null,
  defaultEndpoint: EndpointChoice | null,
): boolean {
  if (station.sessionId === null) {
    return station.agentEndpoint !== null || defaultEndpoint !== null;
  }
  return session === null ? station.agentEndpoint !== null : session.endpoint !== null;
}

/** „✳ Mit Claude wiederholen“, in der Betriebsart Codex „◎ Mit Codex wiederholen“: Der Knopf nennt, was
 *  startet. Die Wiederholung läuft nach der Betriebsart, nie auf einem Endpunkt (V7a). */
export function retryButtonText(mode: OperatingMode): string {
  return mode === 'codex' ? '◎ Mit Codex wiederholen' : '✳ Mit Claude wiederholen';
}

export function retryTitle(mode: OperatingMode): string {
  const name: string = mode === 'codex' ? 'Codex' : 'Claude';
  return `Startet die Station neu als ${name}-Session mit demselben Auftrag. Die erste Nachricht nennt Endpunkt, Modell, Nummer und Ausgang der alten Session, ihre Änderungen (Commits und Dateien) und ihre Kurzfassung; die alte Session bleibt zum Nachlesen. Ohne alte Session (Startfehler) gibt es keine Übergabe.`;
}

export interface StationMark {
  provider: Provider;
  /** Claude, Codex oder der Name des Endpunkts. */
  name: string;
  /** Das Modell der Session; bei Claude die Kennung, die der Aufrufer benennt (`claudeModel`). */
  model: string | null;
  claudeModel: ModelId | null;
}

/** Die Anbieter-Marke an der Karte nach dem Start (A13, A14, V5): dieselbe wie Leiste und Kopf. Ohne Session
 *  oder ohne einen angelegten Endpunkt (`showsMark` falsch) keine. */
export function stationMarkOf(
  session: Pick<SessionSummary, 'endpoint' | 'model' | 'codexModel'> | null,
  mode: OperatingMode,
  endpoints: readonly Endpoint[],
  showsMark: boolean,
): StationMark | null {
  if (session === null || !showsMark) {
    return null;
  }
  const provider: Provider = providerOf(mode, session.endpoint);
  const name: string = agentNameOf(mode, session.endpoint, endpoints);
  if (session.endpoint !== null) {
    return { provider, name, model: session.endpoint.model, claudeModel: null };
  }
  if (provider === 'codex') {
    return { provider, name, model: session.codexModel ?? 'Standardmodell', claudeModel: null };
  }
  return { provider, name, model: null, claudeModel: session.model };
}
