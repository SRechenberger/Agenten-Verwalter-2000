import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointKind } from '@/lib/bindings/EndpointKind';
import type { EndpointModel } from '@/lib/bindings/EndpointModel';
import type { ModelQuery } from '@/lib/bindings/ModelQuery';
import type { QueriedModel } from '@/lib/bindings/QueriedModel';
import { NO_TOOLS_HINT } from './endpointTexts.ts';

/** Darunter warnt die Liste der Modelle (A9; im Core `endpoints::query::WARN_BELOW_TOKENS`). */
const WARN_BELOW_TOKENS = 32_768;

// Die Zeilen der Modelltabelle im Dialog: Auswahl, Fenster als Text (der Nutzer tippt es), Fähigkeiten.
// Die Regeln hier sind die der Oberfläche; die Regeln des Speicherns prüft der Core.

export interface ModelRow {
  id: string;
  isSelected: boolean;
  /** Text im Feld; leer, solange das Fenster unbekannt ist. */
  contextWindow: string;
  hasVision: boolean;
  hasTools: boolean;
  /** Hinweis aus der Abfrage; leer für ein gespeichertes Modell, das der Server nicht mehr nennt. */
  warning: string | null;
  /** Der Server hat die Fähigkeit selbst gemeldet: die Häkchen sind gesperrt (Ollama). */
  isReported: boolean;
  /** Der Server kennt das Modell nicht mehr, es steht nur noch im Endpunkt. */
  isStale: boolean;
}

/** Eine Zahl > 0 aus dem Feld, sonst `null`. */
export function parseWindow(text: string): number | null {
  const digits: string = text.replace(/[\s.']/g, '');
  if (!/^\d+$/.test(digits)) {
    return null;
  }
  const value: number = Number(digits);
  return Number.isSafeInteger(value) && value > 0 && value <= 4_294_967_295 ? value : null;
}

/** Die gespeicherten Modelle eines Endpunkts, alle ausgewählt. */
export function rowsOfEndpoint(endpoint: Endpoint | null): ModelRow[] {
  return (endpoint?.models ?? []).map((model: EndpointModel): ModelRow => ({
    id: model.id,
    isSelected: true,
    contextWindow: String(model.contextWindow),
    hasVision: model.hasVision,
    hasTools: model.hasTools,
    warning: null,
    isReported: false,
    isStale: false,
  }));
}

/** Ein Modell, das der Server meldet, steht ohne Werkzeuge und ohne Häkchen da. */
export function isNoTools(model: QueriedModel): boolean {
  return model.hasTools === false;
}

/** Die Spalte „Hinweis“: der Satz der Abfrage (oder `staleHint` für ein verschwundenes Modell), dazu A8 an
 *  jeder Zeile ohne Werkzeuge, auch gespeichert oder von Hand abgewählt. */
export function hintOf(row: ModelRow, staleHint: string): string | null {
  const base: string | null = row.isStale ? staleHint : row.warning;
  // Meldet der Server die Werkzeuge selbst (Ollama), nennt sein Satz A8 schon.
  if (row.hasTools || row.isReported) {
    return base;
  }
  return base === null ? NO_TOOLS_HINT : `${base} ${NO_TOOLS_HINT}`;
}

/** Fragt der Nutzer ab, ersetzt die Antwort die Zeilen: Was schon gewählt war, bleibt mit seinen Werten
 *  gewählt (der Nutzer hat sie vielleicht von Hand gesetzt); alles andere kommt aus der Antwort. Ein
 *  gewähltes Modell, das der Server nicht mehr nennt, bleibt als „unbekannt“ stehen. */
export function mergeQuery(current: readonly ModelRow[], query: ModelQuery): ModelRow[] {
  const known = new Map<string, ModelRow>(current.map((row: ModelRow) => [row.id, row]));
  const fresh: ModelRow[] = query.models.map((model: QueriedModel): ModelRow => {
    const before: ModelRow | undefined = known.get(model.id);
    const isReported: boolean = model.hasTools !== null;
    return {
      id: model.id,
      isSelected: before?.isSelected === true && !isNoTools(model),
      contextWindow:
        before?.isSelected === true
          ? before.contextWindow
          : model.contextWindow === null
            ? ''
            : String(model.contextWindow),
      hasVision: model.hasVision ?? (before?.isSelected === true ? before.hasVision : false),
      hasTools: model.hasTools ?? (before?.isSelected === true ? before.hasTools : true),
      warning: model.warning,
      isReported,
      isStale: false,
    };
  });
  const names = new Set<string>(query.models.map((model: QueriedModel) => model.id));
  const stale: ModelRow[] = current
    .filter((row: ModelRow) => row.isSelected && !names.has(row.id))
    .map((row: ModelRow): ModelRow => ({ ...row, isStale: true, isReported: false }));
  return [...fresh, ...stale];
}

/** Die ausgewählten Zeilen als Modelle; `null`, wenn ein Fenster fehlt oder unlesbar ist. */
export function selectedModels(rows: readonly ModelRow[]): EndpointModel[] | null {
  const models: EndpointModel[] = [];
  for (const row of rows.filter((candidate: ModelRow) => candidate.isSelected)) {
    const contextWindow: number | null = parseWindow(row.contextWindow);
    if (contextWindow === null) {
      return null;
    }
    models.push({
      id: row.id,
      contextWindow,
      hasVision: row.hasVision,
      hasTools: row.hasTools,
    });
  }
  return models;
}

/** Ein Fenster unter der Schwelle warnt; ohne Fenster gibt es nichts zu vergleichen. */
export function isSmallWindow(text: string): boolean {
  const value: number | null = parseWindow(text);
  return value !== null && value < WARN_BELOW_TOKENS;
}

/** Die Art bestimmt, ob Bilder und Werkzeuge der Server meldet (gesperrte Häkchen) oder der Nutzer setzt. */
export function reportsCapabilities(kind: EndpointKind): boolean {
  return kind === 'ollama';
}
