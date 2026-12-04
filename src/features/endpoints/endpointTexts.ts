import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointKind } from '@/lib/bindings/EndpointKind';

export const LIST_INTRO =
  'OpenAI-kompatible Server: vLLM, Ollama, LM Studio oder ein anderer. Hier legst du sie an und wählst ihre Modelle; eine Session mit einem Endpunkt-Modell läuft in beiden Betriebsarten auf dem eigenen Agenten des Verwalters.';
export const LOADING_TEXT = 'Endpunkte werden geladen …';
export const EMPTY_TEXT = 'Noch kein Endpunkt angelegt.';
export const CREATE_LABEL = '＋ Endpunkt';
export const EDIT_LABEL = 'Bearbeiten';
export const DELETE_LABEL = 'Löschen';
export const CANCEL_LABEL = 'Abbrechen';
export const SAVE_LABEL = 'Speichern';
export const SAVING_LABEL = 'Speichert …';
export const DIALOG_CREATE_TITLE = 'Neuer Endpunkt';
export const KEEP_EDITING_LABEL = 'Weiter bearbeiten';
export const DISCARD_LABEL = 'Verwerfen';
export const DISCARD_TEXT = 'Ungespeicherte Änderungen verwerfen?';
export const CANCEL_TITLE = 'Dialog schließen, ohne zu speichern';
export const SAVE_TITLE = 'Endpunkt mit den gewählten Modellen speichern';
export const KEEP_EDITING_TITLE = 'Zurück in den Dialog, die Änderungen bleiben';
export const DISCARD_TITLE = 'Änderungen verwerfen und den Dialog schließen';
export const DELETE_CANCEL_TITLE = 'Schließen, ohne zu löschen';

export const NAME_LABEL = 'Name';
export const NAME_PLACEHOLDER = 'z. B. GPU-Server';
export const NAME_HINT = 'Ohne „/“; „<Name>/<Modell>“ nennt später ein Modell dieses Endpunkts.';
export const KIND_LABEL = 'Art';
export const KIND_HINT = 'Bestimmt, wo der Verwalter Kontextfenster und Fähigkeiten liest.';
export const URL_LABEL = 'Adresse';
export const URL_HINT =
  'Ohne /v1. Gefragt wird /v1/models (bei LM Studio /api/v0/models) und später /v1/chat/completions.';
export const KEY_LABEL = 'Schlüssel aus Variable';
export const KEY_PLACEHOLDER = 'leer – ohne Schlüssel';
export const KEY_HINT =
  'Name einer Umgebungsvariable, nie der Schlüssel selbst. Der Wert wird nie angezeigt oder gespeichert. Eine neu gesetzte Variable gilt erst nach einem Neustart der App.';
export const MAX_AGENTS_LABEL = 'Gleichzeitige Agenten max.';
export const MAX_AGENTS_PLACEHOLDER = 'unbegrenzt';
export const MAX_AGENTS_HINT =
  'Leer = unbegrenzt. Wirkt ab der Grenze je Anbieter in den Einstellungen; weitere Sessions dieses Endpunkts warten dann in der Warteschlange.';

export const QUERY_LABEL = '⟳ Modelle abfragen';
export const QUERYING_LABEL = 'Fragt …';
export const QUERY_TITLE =
  'Fragt den Server nach seinen Modellen, ohne zu speichern (Zeitlimit 5 s)';
export const MODELS_NOTE =
  'Ein Modell zählt erst, wenn es gewählt ist und ein Kontextfenster hat. Fähigkeiten, die der Server nicht meldet, setzt du selbst; Standard „ja“ für Werkzeuge.';
export const MODELS_EMPTY = 'Keine Modelle abgefragt. „Modelle abfragen“ listet sie.';
export const OLLAMA_NOTE =
  'Ollama meldet Bilder und Werkzeuge selbst, die Häkchen sind daher gesperrt. Nicht geladene Modelle: Kontext aus num_ctx von /api/show, sonst trägst du ihn ein.';
export const STALE_HINT = 'Der Server nennt dieses Modell nicht mehr.';
/** A8: Ein Modell ohne Werkzeuge bleibt in der Liste, wird für Sessions aber nicht angeboten. */
export const NO_TOOLS_HINT = 'Ohne Werkzeuge: wird für Sessions nicht angeboten.';
/** Darunter warnt die Liste der Modelle (A9; im Core `endpoints::query::WARN_BELOW_TOKENS`). */
export const WARN_BELOW_TOKENS = 32_768;
/** Systemprompt samt Werkzeugen des eigenen Agenten (im Core `endpoints::AGENT_OVERHEAD_TOKENS`). */
const AGENT_OVERHEAD_TOKENS = 2_500;

/** Tausender mit Leerzeichen getrennt, wie im Tooltip: „32 768“. */
export function grouped(value: number): string {
  return String(value).replace(/\B(?=(\d{3})+(?!\d))/g, ' ');
}

/** A9, dieselben Sätze wie im Core (`endpoints::query::warning`). */
export function unknownWindowHint(kind: EndpointKind): string {
  return kind === 'ollama'
    ? 'Kontextfenster unbekannt, Ollama nutzt dann seinen Standard (4k unter 24 GiB).'
    : 'Kontextfenster unbekannt; trage es ein.';
}

export function smallWindowHint(window: number): string {
  return `Kontextfenster ${grouped(window)} unter ${grouped(WARN_BELOW_TOKENS)}: der Systemprompt des eigenen Agenten samt Werkzeugen braucht davon rund ${grouped(AGENT_OVERHEAD_TOKENS)} Tokens.`;
}
export const WINDOW_PLACEHOLDER = 'eintragen';
export const SMALL_WINDOW_HINT = 'Unter 32 768 Tokens: zu klein für den Agenten samt Werkzeugen.';
export const MISSING_WINDOW =
  'Ein gewähltes Modell braucht ein Kontextfenster über 0 (ganze Zahl).';

const KIND_LABELS: Record<EndpointKind, string> = {
  vllm: 'vLLM',
  ollama: 'Ollama',
  lmStudio: 'LM Studio',
  other: 'Anderer Server',
};

export const KINDS: readonly EndpointKind[] = ['vllm', 'ollama', 'lmStudio', 'other'];

export function kindLabel(kind: EndpointKind): string {
  return KIND_LABELS[kind];
}

/** Der Hover einer Endpunkt-Marke (ADR 083, Entwurf 200): Art und Adresse, „vLLM · http://gpu-server:8000“, nie ein
 *  Schlüssel. */
export function endpointDetail(endpoint: Pick<Endpoint, 'kind' | 'baseUrl'>): string {
  return `${kindLabel(endpoint.kind)} · ${endpoint.baseUrl}`;
}

/** Vorbelegung der Adresse beim Anlegen, bis der Nutzer sie ändert. */
export function defaultUrl(kind: EndpointKind): string {
  switch (kind) {
    case 'vllm':
      return 'http://localhost:8000';
    case 'ollama':
      return 'http://localhost:11434';
    case 'lmStudio':
      return 'http://localhost:1234';
    case 'other':
      return '';
  }
}

export function editAriaLabel(endpoint: Endpoint): string {
  return `Endpunkt ${endpoint.name} bearbeiten`;
}

export function deleteAriaLabel(endpoint: Endpoint): string {
  return `Endpunkt ${endpoint.name} löschen`;
}

export function dialogEditTitle(endpoint: Endpoint): string {
  return `Endpunkt „${endpoint.name}“`;
}

export function deleteTitle(endpoint: Endpoint): string {
  return `Endpunkt „${endpoint.name}“ löschen?`;
}

export const DELETE_TEXT =
  'Der Endpunkt und die Auswahl seiner Modelle werden entfernt. Der Server selbst bleibt unberührt.';

export function deleteFailedText(reason: string): string {
  return `Nicht gelöscht: ${reason}`;
}

export function saveFailedText(reason: string): string {
  return `Nicht gespeichert: ${reason}`;
}

export function queryFailedText(reason: string): string {
  return `Abfrage nicht möglich: ${reason}`;
}

/** „vor 3 Modellen“ gibt es nicht: Anzahl der Modelle in der Abfrage. */
export function queryResultText(count: number): string {
  return count === 1 ? '1 Modell' : `${String(count)} Modelle`;
}

/** Die Zeile eines Endpunkts: Adresse, Schlüssel, Grenze, Modelle. */
export function metaText(endpoint: Endpoint): string {
  const key: string =
    endpoint.keyVariable === null ? 'ohne Schlüssel' : `Schlüssel ${endpoint.keyVariable}`;
  const agents: string =
    endpoint.maxAgents === null
      ? 'unbegrenzt'
      : `max. ${String(endpoint.maxAgents)} ${endpoint.maxAgents === 1 ? 'Agent' : 'Agenten'}`;
  const count: number = endpoint.models.length;
  const models: string = count === 1 ? '1 Modell' : `${String(count)} Modelle`;
  return `${endpoint.baseUrl} · ${key} · ${agents} · ${models}`;
}
