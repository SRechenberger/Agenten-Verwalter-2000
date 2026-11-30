import { useState } from 'react';
import type { ReactElement } from 'react';
import { EndpointDeleteDialog } from '@/features/endpoints/EndpointDeleteDialog';
import { EndpointDialog } from '@/features/endpoints/EndpointDialog';
import {
  CREATE_LABEL,
  DELETE_LABEL,
  EDIT_LABEL,
  EMPTY_TEXT,
  LIST_INTRO,
  LOADING_TEXT,
  deleteAriaLabel,
  editAriaLabel,
  kindLabel,
  metaText,
} from '@/features/endpoints/endpointTexts';
import { useEndpoints } from '@/features/endpoints/useEndpoints';
import { SettingRow } from '@/features/settings/SettingRow';
import type { Endpoint } from '@/lib/bindings/Endpoint';
// Liste und Knöpfe sehen aus wie die der Agententypen, eine Zeile darüber.
import '@/features/agenttypes/AgentTypesRow.css';
import './EndpointsRow.css';

type OpenDialog =
  { kind: 'edit'; endpoint: Endpoint | null } | { kind: 'delete'; endpoint: Endpoint };

/** Die Endpunkte (ADR 083): Liste in der Reihenfolge der Anlage, „＋ Endpunkt“ öffnet den Dialog. */
export function EndpointsRow(): ReactElement {
  const { endpoints, error } = useEndpoints();
  const [dialog, setDialog] = useState<OpenDialog | null>(null);

  function closeDialog(): void {
    setDialog(null);
  }

  function renderItem(endpoint: Endpoint): ReactElement {
    return (
      <li key={endpoint.id} className="agent-types__item">
        <span className="agent-types__name">
          {endpoint.name}
          <span className="endpoints__kind">{kindLabel(endpoint.kind)}</span>
        </span>
        <span className="agent-types__actions">
          <button
            type="button"
            className="settings-view__button endpoints__button"
            title="Endpunkt bearbeiten"
            aria-label={editAriaLabel(endpoint)}
            onClick={(): void => {
              setDialog({ kind: 'edit', endpoint });
            }}
          >
            {EDIT_LABEL}
          </button>
          <button
            type="button"
            className="settings-view__button agent-types__danger endpoints__button"
            title="Endpunkt löschen"
            aria-label={deleteAriaLabel(endpoint)}
            onClick={(): void => {
              setDialog({ kind: 'delete', endpoint });
            }}
          >
            {DELETE_LABEL}
          </button>
        </span>
        <span className="endpoints__meta" title={metaText(endpoint)}>
          {metaText(endpoint)}
        </span>
      </li>
    );
  }

  function renderList(): ReactElement | null {
    if (endpoints === null) {
      return error === null ? <span className="agent-types__muted">{LOADING_TEXT}</span> : null;
    }
    if (endpoints.length === 0) {
      return <span className="agent-types__muted">{EMPTY_TEXT}</span>;
    }
    return <ul className="agent-types__list endpoints__list">{endpoints.map(renderItem)}</ul>;
  }

  return (
    <>
      <SettingRow
        id="endpoints"
        isWide
        action={
          <button
            type="button"
            className="settings-view__button endpoints__button"
            title="Neuen Endpunkt anlegen"
            aria-label="Neuen Endpunkt anlegen"
            onClick={(): void => {
              setDialog({ kind: 'edit', endpoint: null });
            }}
          >
            {CREATE_LABEL}
          </button>
        }
      >
        <p className="agent-types__intro">{LIST_INTRO}</p>
        {error !== null && (
          <span className="agent-types__error" role="alert">
            {error}
          </span>
        )}
        {renderList()}
      </SettingRow>
      {dialog?.kind === 'edit' && (
        <EndpointDialog endpoint={dialog.endpoint} onClose={closeDialog} />
      )}
      {dialog?.kind === 'delete' && (
        <EndpointDeleteDialog endpoint={dialog.endpoint} onClose={closeDialog} />
      )}
    </>
  );
}
