// Anbieter einer Session (ADR 083): mit Endpunkt der Endpunkt, sonst Claude oder Codex nach der
// Betriebsart. Importiert nur Typen: `pnpm selftest` fährt `provider.selftest.ts` direkt mit Node.
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointChoice } from '@/lib/bindings/EndpointChoice';
import type { EndpointModel } from '@/lib/bindings/EndpointModel';
import type { OperatingMode } from '@/lib/bindings/OperatingMode';

export type Provider = OperatingMode | 'endpoint';

/** Eine Session mit Endpunkt läuft in jeder Betriebsart auf dem eigenen Agenten. */
export function providerOf(mode: OperatingMode, endpoint: EndpointChoice | null): Provider {
  return endpoint === null ? mode : 'endpoint';
}

/** Der Endpunkt der Wahl; `null` ohne Wahl oder wenn er (etwa an einem Gast) unbekannt ist. */
export function endpointOf(
  endpoints: readonly Endpoint[],
  choice: EndpointChoice | null,
): Endpoint | null {
  return choice === null
    ? null
    : (endpoints.find((endpoint: Endpoint) => endpoint.id === choice.endpointId) ?? null);
}

/** Kurzer Name des Agenten für Kasten und Arbeitsanzeige: Claude, Codex oder der Name des Endpunkts. */
export function agentNameOf(
  mode: OperatingMode,
  endpoint: EndpointChoice | null,
  endpoints: readonly Endpoint[],
): string {
  if (endpoint !== null) {
    return endpointOf(endpoints, endpoint)?.name ?? 'Endpunkt';
  }
  return mode === 'codex' ? 'Codex' : 'Claude';
}

const PROVIDER_NAME: Readonly<Record<Provider, string>> = {
  claude: 'Claude',
  endpoint: 'Endpunkt',
  codex: 'Codex',
};

/** Titel der Anbieter-Marke: „Claude: Opus“. Gleicht `name` dem Namen des Anbieters, fällt er weg
 *  (statt „Claude: Claude · Opus“); `detail` steht eine Zeile darunter. */
export function providerTitle(
  provider: Provider,
  name: string | undefined,
  model: string | undefined,
  detail?: string,
): string {
  const label: string = [name === PROVIDER_NAME[provider] ? undefined : name, model]
    .filter((part) => part !== undefined)
    .join(' · ');
  return `${PROVIDER_NAME[provider]}${label === '' ? '' : `: ${label}`}${detail === undefined ? '' : `\n${detail}`}`;
}

/** Modelle ohne Werkzeuge taugen nicht für den Agenten und stehen in keinem Menü (A8). */
export function offeredModels(endpoint: Endpoint): EndpointModel[] {
  return endpoint.models.filter((model: EndpointModel) => model.hasTools);
}

/** Die Endpunkte, die ein Menü anbietet: nur solche mit mindestens einem angebotenen Modell. */
export function offeredEndpoints(endpoints: readonly Endpoint[]): Endpoint[] {
  return endpoints.filter((endpoint: Endpoint) => offeredModels(endpoint).length > 0);
}

/** Die Endpunkte, zwischen deren Modellen eine bestehende Session wechseln darf: vor dem ersten Start
 *  alle, danach nur der eigene, eine Session ohne Endpunkt keinen (V4). */
export function switchableEndpoints(
  endpoints: readonly Endpoint[],
  endpoint: EndpointChoice | null,
  isNew: boolean,
): Endpoint[] {
  const offered: Endpoint[] = offeredEndpoints(endpoints);
  if (isNew) {
    return offered;
  }
  return endpoint === null
    ? []
    : offered.filter((candidate: Endpoint) => candidate.id === endpoint.endpointId);
}

/** `<Endpunktname>/<Modell>` (A6). */
export function endpointModelLabel(endpointName: string, model: string): string {
  return `${endpointName}/${model}`;
}

/** Liest `<Endpunktname>/<Modell>` (A6): getrennt am ersten „/“, der Name ohne Beachtung der
 *  Schreibweise; `null`, wenn kein Endpunkt so heißt oder er das Modell nicht anbietet. */
export function parseEndpointModelLabel(
  label: string,
  endpoints: readonly Endpoint[],
): EndpointChoice | null {
  const slash: number = label.indexOf('/');
  if (slash < 0) {
    return null;
  }
  const name: string = label.slice(0, slash).trim().toLowerCase();
  const model: string = label.slice(slash + 1).trim();
  const endpoint: Endpoint | undefined = endpoints.find(
    (candidate: Endpoint) => candidate.name.toLowerCase() === name,
  );
  if (
    endpoint === undefined ||
    !offeredModels(endpoint).some((offered: EndpointModel) => offered.id === model)
  ) {
    return null;
  }
  return { endpointId: endpoint.id, model };
}
