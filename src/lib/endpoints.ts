import { invoke } from '@tauri-apps/api/core';
import { listen, type Event, type UnlistenFn } from '@tauri-apps/api/event';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointInput } from '@/lib/bindings/EndpointInput';
import type { EndpointKind } from '@/lib/bindings/EndpointKind';
import type { ModelQuery } from '@/lib/bindings/ModelQuery';

const ENDPOINTS_CHANGED_EVENT = 'endpoints://changed';

// Die Zahlen des Core (`endpoints::validate`) für die Zähler im Dialog; geprüft wird beim Speichern im Core.
export const MAX_NAME_CHARS = 40;

/** Alle Endpunkte in der Reihenfolge, in der sie angelegt wurden.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `database` */
export function listEndpoints(): Promise<Endpoint[]> {
  return invoke<Endpoint[]>('endpoint_list');
}

/** Legt einen Endpunkt an.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `endpoint` (ein Satz zur verletzten Regel), `database` */
export function createEndpoint(input: EndpointInput): Promise<Endpoint> {
  return invoke<Endpoint>('endpoint_create', { input });
}

/** Ändert den Endpunkt; ein anderer Name benennt ihn um.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `endpoint`, `internal` (unbekannter Endpunkt), `database` */
export function updateEndpoint(id: string, input: EndpointInput): Promise<Endpoint> {
  return invoke<Endpoint>('endpoint_update', { id, input });
}

/** Löscht den Endpunkt, ohne Prüfung auf Verwender (die gibt es erst, wenn Sessions Endpunkte nutzen).
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `internal` (unbekannter Endpunkt), `database` */
export async function deleteEndpoint(id: string): Promise<void> {
  await invoke('endpoint_delete', { id });
}

/** Fragt den Server nach seinen Modellen, ohne zu speichern (Zeitlimit 5 s). Ein Fehler steht als Satz in
 *  `error`, nicht als Ausnahme. Der Schlüssel bleibt im Core: nur der Name der Variable geht hin.
 *  @throws {import('@/lib/bindings/CommandError').CommandError} `internal` */
export function queryEndpointModels(
  kind: EndpointKind,
  baseUrl: string,
  keyVariable: string | null,
): Promise<ModelQuery> {
  return invoke<ModelQuery>('endpoint_query_models', { kind, baseUrl, keyVariable });
}

/** Meldet nach jeder Änderung die ganze Liste. */
export function onEndpointsChanged(callback: (endpoints: Endpoint[]) => void): Promise<UnlistenFn> {
  return listen<Endpoint[]>(ENDPOINTS_CHANGED_EVENT, (event: Event<Endpoint[]>) => {
    callback(event.payload);
  });
}
