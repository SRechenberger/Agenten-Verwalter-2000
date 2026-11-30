import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointKind } from '@/lib/bindings/EndpointKind';
import type { EndpointModel } from '@/lib/bindings/EndpointModel';
import type { ModelQuery } from '@/lib/bindings/ModelQuery';
import type { QueriedModel } from '@/lib/bindings/QueriedModel';
import {
  NO_TOOLS_HINT,
  STALE_HINT,
  WARN_BELOW_TOKENS,
  smallWindowHint,
  unknownWindowHint,
} from './endpointTexts.ts';

// Die Zeilen der Modelltabelle im Dialog: Auswahl, Fenster als Text (der Nutzer tippt es), Fähigkeiten.
// Die Regeln hier sind die der Oberfläche; die Regeln des Speicherns prüft der Core.

export interface ModelRow {
  id: string;
  isSelected: boolean;
  /** Text im Feld; leer, solange das Fenster unbekannt ist. */
  contextWindow: string;
  hasVision: boolean;
  hasTools: boolean;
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
    isReported: false,
    isStale: false,
  }));
}

/** Die Spalte „Hinweis“ folgt der Zeile, wie sie gerade steht, ob gespeichert, abgefragt oder von Hand
 *  geändert: verschwunden, das Fenster im Feld (unbekannt oder unter der Schwelle, A9) und A8 an jeder
 *  Zeile ohne Werkzeuge. */
export function hintOf(row: ModelRow, kind: EndpointKind): string | null {
  const sentences: string[] = row.isStale ? [STALE_HINT] : [];
  const window: number | null = parseWindow(row.contextWindow);
  if (window === null) {
    sentences.push(unknownWindowHint(kind));
  } else if (window < WARN_BELOW_TOKENS) {
    sentences.push(smallWindowHint(window));
  }
  if (!row.hasTools) {
    sentences.push(NO_TOOLS_HINT);
  }
  return sentences.length === 0 ? null : sentences.join(' ');
}

/** Fragt der Nutzer ab, ersetzt die Antwort die Zeilen: Was schon gewählt war, bleibt mit seinen Werten
 *  gewählt (der Nutzer hat sie vielleicht von Hand gesetzt), auch wenn der Server keine Werkzeuge meldet
 *  (A8: sichtbar, für Sessions nicht angeboten, nie still abgewählt); neu Gemeldetes ist nicht vorgewählt.
 *  Alles andere kommt aus der Antwort. Ein gewähltes Modell, das der Server nicht mehr nennt, bleibt als
 *  „unbekannt“ stehen. */
export function mergeQuery(current: readonly ModelRow[], query: ModelQuery): ModelRow[] {
  const known = new Map<string, ModelRow>(current.map((row: ModelRow) => [row.id, row]));
  const fresh: ModelRow[] = query.models.map((model: QueriedModel): ModelRow => {
    const before: ModelRow | undefined = known.get(model.id);
    const isReported: boolean = model.hasTools !== null;
    return {
      id: model.id,
      isSelected: before?.isSelected === true,
      contextWindow:
        before?.isSelected === true
          ? before.contextWindow
          : model.contextWindow === null
            ? ''
            : String(model.contextWindow),
      hasVision: model.hasVision ?? (before?.isSelected === true ? before.hasVision : false),
      hasTools: model.hasTools ?? (before?.isSelected === true ? before.hasTools : true),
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
