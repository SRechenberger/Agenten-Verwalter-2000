import { useEffect, useId, useRef, useState } from 'react';
import type { ReactElement, ReactNode } from 'react';
import { Dialog } from '@/components/Dialog';
import {
  CANCEL_LABEL,
  CANCEL_TITLE,
  DIALOG_CREATE_TITLE,
  DISCARD_LABEL,
  DISCARD_TEXT,
  DISCARD_TITLE,
  KEEP_EDITING_LABEL,
  KEEP_EDITING_TITLE,
  KEY_HINT,
  KEY_LABEL,
  KEY_PLACEHOLDER,
  KIND_HINT,
  KIND_LABEL,
  KINDS,
  MAX_AGENTS_HINT,
  MAX_AGENTS_LABEL,
  MAX_AGENTS_PLACEHOLDER,
  MISSING_WINDOW,
  MODELS_EMPTY,
  MODELS_NOTE,
  NAME_HINT,
  NAME_LABEL,
  NAME_PLACEHOLDER,
  OLLAMA_NOTE,
  QUERY_LABEL,
  QUERY_TITLE,
  QUERYING_LABEL,
  SAVE_LABEL,
  SAVE_TITLE,
  SAVING_LABEL,
  SMALL_WINDOW_HINT,
  STALE_HINT,
  URL_HINT,
  URL_LABEL,
  WINDOW_PLACEHOLDER,
  defaultUrl,
  dialogEditTitle,
  kindLabel,
  queryFailedText,
  queryResultText,
  saveFailedText,
} from '@/features/endpoints/endpointTexts';
import {
  hintOf,
  isSmallWindow,
  mergeQuery,
  reportsCapabilities,
  rowsOfEndpoint,
  selectedModels,
} from '@/features/endpoints/modelRows';
import type { ModelRow } from '@/features/endpoints/modelRows';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointInput } from '@/lib/bindings/EndpointInput';
import type { EndpointKind } from '@/lib/bindings/EndpointKind';
import type { EndpointModel } from '@/lib/bindings/EndpointModel';
import type { ModelQuery } from '@/lib/bindings/ModelQuery';
import {
  MAX_NAME_CHARS,
  createEndpoint,
  queryEndpointModels,
  updateEndpoint,
} from '@/lib/endpoints';
import { commandErrorText } from '@/lib/errors';
// Kopf, Felder, Rückfrage und Fuß wie im Dialog der Agententypen.
import '@/features/agenttypes/AgentTypeDialog.css';
import './EndpointDialog.css';

const TITLE_ID = 'endpoint-dialog-title';

interface Draft {
  name: string;
  kind: EndpointKind;
  baseUrl: string;
  keyVariable: string;
  maxAgents: string;
}

interface FieldProps {
  label: string;
  htmlFor: string;
  hint?: string;
  children: ReactNode;
}

function Field({ label, htmlFor, hint, children }: FieldProps): ReactElement {
  return (
    <div className="agent-type-dialog__field">
      <label className="agent-type-dialog__label" htmlFor={htmlFor}>
        {label}
      </label>
      {children}
      {hint !== undefined && <span className="agent-type-dialog__hint">{hint}</span>}
    </div>
  );
}

function draftOf(endpoint: Endpoint | null): Draft {
  return {
    name: endpoint?.name ?? '',
    kind: endpoint?.kind ?? 'vllm',
    baseUrl: endpoint?.baseUrl ?? defaultUrl('vllm'),
    keyVariable: endpoint?.keyVariable ?? '',
    maxAgents: endpoint?.maxAgents === null || endpoint === null ? '' : String(endpoint.maxAgents),
  };
}

/** Ganze Zahl ≥ 1 oder leer (= unbegrenzt); `undefined` bei allem anderen. */
function parseMaxAgents(text: string): number | null | undefined {
  const trimmed: string = text.trim();
  if (trimmed === '') {
    return null;
  }
  const value: number = Number(trimmed);
  return /^\d+$/.test(trimmed) && Number.isSafeInteger(value) && value >= 1 ? value : undefined;
}

interface EndpointDialogProps {
  /** Der Endpunkt, der bearbeitet wird; `null` legt einen neuen an. */
  endpoint: Endpoint | null;
  onClose: () => void;
}

/** Dialog eines Endpunkts (Entwurf 200, Bild 2): Felder, „Modelle abfragen“ und die Tabelle der Modelle mit
 *  Auswahl, Kontextfenster und Fähigkeiten. Die Regeln beim Speichern prüft der Core und meldet einen Satz. */
export function EndpointDialog({ endpoint, onClose }: EndpointDialogProps): ReactElement {
  const initialDraft: Draft = draftOf(endpoint);
  const [draft, setDraft] = useState<Draft>(initialDraft);
  const [rows, setRows] = useState<ModelRow[]>(() => rowsOfEndpoint(endpoint));
  const [isDirty, setIsDirty] = useState<boolean>(false);
  const [isUrlEdited, setIsUrlEdited] = useState<boolean>(endpoint !== null);
  const [isQuerying, setIsQuerying] = useState<boolean>(false);
  const [queryNote, setQueryNote] = useState<string | null>(null);
  const [queryError, setQueryError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState<boolean>(false);
  const [isConfirming, setIsConfirming] = useState<boolean>(false);
  const keepEditingRef = useRef<HTMLButtonElement>(null);
  const nameId: string = useId();
  const urlId: string = useId();
  const keyId: string = useId();
  const agentsId: string = useId();

  // Die Rückfrage wählt die sichere Antwort vor, wie im Dialog der Agententypen.
  useEffect(() => {
    if (!isConfirming) {
      return undefined;
    }
    const frame: number = requestAnimationFrame(() => {
      keepEditingRef.current?.focus();
    });
    return (): void => {
      cancelAnimationFrame(frame);
    };
  }, [isConfirming]);

  function change(patch: Partial<Draft>): void {
    setDraft((current: Draft) => ({ ...current, ...patch }));
    setIsDirty(true);
    setSaveError(null);
  }

  function changeKind(kind: EndpointKind): void {
    // Die Adresse folgt der Art, solange der Nutzer sie nicht selbst angefasst hat.
    change(isUrlEdited ? { kind } : { kind, baseUrl: defaultUrl(kind) });
  }

  function changeRow(id: string, patch: Partial<ModelRow>): void {
    setRows((current: ModelRow[]) =>
      current.map((row: ModelRow) => (row.id === id ? { ...row, ...patch } : row)),
    );
    setIsDirty(true);
    setSaveError(null);
  }

  function requestClose(): void {
    if (isSaving) {
      return;
    }
    if (isConfirming) {
      setIsConfirming(false);
      return;
    }
    if (isDirty) {
      setIsConfirming(true);
      return;
    }
    onClose();
  }

  function query(): void {
    setIsQuerying(true);
    setQueryError(null);
    setQueryNote(null);
    const keyVariable: string = draft.keyVariable.trim();
    queryEndpointModels(draft.kind, draft.baseUrl, keyVariable === '' ? null : keyVariable)
      .then((answer: ModelQuery) => {
        if (answer.error !== null) {
          setQueryError(answer.error);
        } else {
          setRows((current: ModelRow[]) => mergeQuery(current, answer));
          setQueryNote(queryResultText(answer.models.length));
        }
        setIsQuerying(false);
      })
      .catch((reason: unknown) => {
        console.error('Modelle nicht abgefragt', reason);
        setQueryError(queryFailedText(commandErrorText(reason)));
        setIsQuerying(false);
      });
  }

  function save(): void {
    const models: EndpointModel[] | null = selectedModels(rows);
    const maxAgents: number | null | undefined = parseMaxAgents(draft.maxAgents);
    if (models === null) {
      setSaveError(MISSING_WINDOW);
      return;
    }
    if (maxAgents === undefined) {
      setSaveError(saveFailedText('Die Grenze der Agenten ist eine ganze Zahl ab 1, oder leer.'));
      return;
    }
    const keyVariable: string = draft.keyVariable.trim();
    const input: EndpointInput = {
      name: draft.name,
      kind: draft.kind,
      baseUrl: draft.baseUrl,
      keyVariable: keyVariable === '' ? null : keyVariable,
      maxAgents,
      models,
    };
    setIsConfirming(false);
    setSaveError(null);
    setIsSaving(true);
    (endpoint === null ? createEndpoint(input) : updateEndpoint(endpoint.id, input))
      .then(onClose)
      .catch((reason: unknown) => {
        console.error('Endpunkt nicht gespeichert', reason);
        setSaveError(saveFailedText(commandErrorText(reason)));
        setIsSaving(false);
      });
  }

  function renderRow(row: ModelRow): ReactElement {
    const hint: string | null = hintOf(row, STALE_HINT);
    const isSmall: boolean = row.isSelected && isSmallWindow(row.contextWindow);
    return (
      <tr key={row.id} className={row.isSelected ? undefined : 'endpoint-dialog__row--off'}>
        <td>
          <input
            type="checkbox"
            checked={row.isSelected}
            title={`Modell ${row.id} wählen`}
            aria-label={`Modell ${row.id} wählen`}
            onChange={(event): void => {
              changeRow(row.id, { isSelected: event.target.checked });
            }}
          />
        </td>
        <td className="endpoint-dialog__model">{row.id}</td>
        <td>
          <input
            className={`agent-type-dialog__input endpoint-dialog__window${isSmall ? ' endpoint-dialog__window--warn' : ''}`}
            value={row.contextWindow}
            placeholder={WINDOW_PLACEHOLDER}
            inputMode="numeric"
            autoComplete="off"
            spellCheck={false}
            title={isSmall ? SMALL_WINDOW_HINT : `Kontextfenster von ${row.id} in Tokens`}
            aria-label={`Kontextfenster von ${row.id}`}
            onChange={(event): void => {
              changeRow(row.id, { contextWindow: event.target.value });
            }}
          />
        </td>
        <td>
          <input
            type="checkbox"
            checked={row.hasVision}
            disabled={row.isReported}
            title={`${row.id} versteht Bilder`}
            aria-label={`${row.id} versteht Bilder`}
            onChange={(event): void => {
              changeRow(row.id, { hasVision: event.target.checked });
            }}
          />
        </td>
        <td>
          <input
            type="checkbox"
            checked={row.hasTools}
            disabled={row.isReported}
            title={`${row.id} kann Werkzeuge`}
            aria-label={`${row.id} kann Werkzeuge`}
            onChange={(event): void => {
              changeRow(row.id, { hasTools: event.target.checked });
            }}
          />
        </td>
        <td className="endpoint-dialog__hint">{hint}</td>
      </tr>
    );
  }

  return (
    <Dialog
      labelledBy={TITLE_ID}
      className="agent-type-dialog endpoint-dialog"
      onClose={requestClose}
    >
      <div className="agent-type-dialog__header">
        <h3 id={TITLE_ID} className="agent-type-dialog__title">
          {endpoint === null ? DIALOG_CREATE_TITLE : dialogEditTitle(endpoint)}
        </h3>
      </div>
      <div className="agent-type-dialog__body">
        <Field label={NAME_LABEL} htmlFor={nameId} hint={NAME_HINT}>
          <input
            id={nameId}
            className="agent-type-dialog__input"
            value={draft.name}
            maxLength={MAX_NAME_CHARS * 2}
            placeholder={NAME_PLACEHOLDER}
            autoComplete="off"
            spellCheck={false}
            onChange={(event): void => {
              change({ name: event.target.value });
            }}
          />
        </Field>
        <div className="agent-type-dialog__field">
          <span className="agent-type-dialog__label">{KIND_LABEL}</span>
          <div className="agent-type-dialog__pair" role="radiogroup" aria-label={KIND_LABEL}>
            {KINDS.map((kind: EndpointKind) => (
              <label key={kind} className="endpoint-dialog__kind">
                <input
                  type="radio"
                  name="endpoint-kind"
                  checked={draft.kind === kind}
                  onChange={(): void => {
                    changeKind(kind);
                  }}
                />
                {kindLabel(kind)}
              </label>
            ))}
          </div>
          <span className="agent-type-dialog__hint">{KIND_HINT}</span>
        </div>
        <Field label={URL_LABEL} htmlFor={urlId} hint={URL_HINT}>
          <input
            id={urlId}
            className="agent-type-dialog__input endpoint-dialog__mono"
            value={draft.baseUrl}
            placeholder="http://localhost:8000"
            autoComplete="off"
            spellCheck={false}
            onChange={(event): void => {
              setIsUrlEdited(true);
              change({ baseUrl: event.target.value });
            }}
          />
        </Field>
        <Field label={KEY_LABEL} htmlFor={keyId} hint={KEY_HINT}>
          <input
            id={keyId}
            className="agent-type-dialog__input endpoint-dialog__mono"
            value={draft.keyVariable}
            placeholder={KEY_PLACEHOLDER}
            autoComplete="off"
            spellCheck={false}
            onChange={(event): void => {
              change({ keyVariable: event.target.value });
            }}
          />
        </Field>
        <Field label={MAX_AGENTS_LABEL} htmlFor={agentsId} hint={MAX_AGENTS_HINT}>
          <input
            id={agentsId}
            className="agent-type-dialog__input endpoint-dialog__agents"
            value={draft.maxAgents}
            placeholder={MAX_AGENTS_PLACEHOLDER}
            inputMode="numeric"
            autoComplete="off"
            onChange={(event): void => {
              change({ maxAgents: event.target.value });
            }}
          />
        </Field>
        <div className="endpoint-dialog__query">
          <button
            type="button"
            className="settings-view__button"
            title={QUERY_TITLE}
            aria-label="Modelle abfragen"
            disabled={isQuerying}
            onClick={query}
          >
            {isQuerying ? QUERYING_LABEL : QUERY_LABEL}
          </button>
          {queryNote !== null && <span className="agent-type-dialog__hint">{queryNote}</span>}
        </div>
        {queryError !== null && (
          <div className="endpoint-dialog__banner" role="alert">
            {queryError}
          </div>
        )}
        {rows.length === 0 ? (
          <span className="agent-type-dialog__hint">{MODELS_EMPTY}</span>
        ) : (
          <table className="endpoint-dialog__table">
            <thead>
              <tr>
                <th />
                <th>Modell</th>
                <th>Kontext</th>
                <th>Bilder</th>
                <th>Werkzeuge</th>
                <th>Hinweis</th>
              </tr>
            </thead>
            <tbody>{rows.map(renderRow)}</tbody>
          </table>
        )}
        <span className="agent-type-dialog__hint">
          {reportsCapabilities(draft.kind) ? OLLAMA_NOTE : MODELS_NOTE}
        </span>
      </div>
      {isConfirming && (
        <div className="agent-type-dialog__confirm" role="alert">
          <span className="agent-type-dialog__confirm-text">{DISCARD_TEXT}</span>
          <button
            ref={keepEditingRef}
            type="button"
            className="settings-view__button"
            title={KEEP_EDITING_TITLE}
            aria-label={KEEP_EDITING_LABEL}
            onClick={(): void => {
              setIsConfirming(false);
            }}
          >
            {KEEP_EDITING_LABEL}
          </button>
          <button
            type="button"
            className="settings-view__button agent-type-dialog__danger"
            title={DISCARD_TITLE}
            aria-label={DISCARD_LABEL}
            onClick={onClose}
          >
            {DISCARD_LABEL}
          </button>
        </div>
      )}
      <div className="agent-type-dialog__footer">
        <span className="agent-type-dialog__message" role="alert">
          {saveError}
        </span>
        <button
          type="button"
          className="settings-view__button"
          title={CANCEL_TITLE}
          aria-label={CANCEL_LABEL}
          onClick={onClose}
          disabled={isSaving}
        >
          {CANCEL_LABEL}
        </button>
        <button
          type="button"
          className="settings-view__button agent-type-dialog__primary"
          title={SAVE_TITLE}
          aria-label={SAVE_LABEL}
          onClick={save}
          disabled={isSaving}
        >
          {isSaving ? SAVING_LABEL : SAVE_LABEL}
        </button>
      </div>
    </Dialog>
  );
}
