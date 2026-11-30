import { useState } from 'react';
import type { ReactElement } from 'react';
import { Dialog } from '@/components/Dialog';
import {
  CANCEL_LABEL,
  DELETE_CANCEL_TITLE,
  DELETE_LABEL,
  DELETE_TEXT,
  deleteAriaLabel,
  deleteFailedText,
  deleteTitle,
} from '@/features/endpoints/endpointTexts';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import { deleteEndpoint } from '@/lib/endpoints';
import { commandErrorText } from '@/lib/errors';
// Dieselbe Rückfrage wie beim Löschen eines Agententyps.
import '@/features/agenttypes/AgentTypeDeleteDialog.css';
import './EndpointDialog.css';

const TITLE_ID = 'endpoint-delete-title';

interface EndpointDeleteDialogProps {
  endpoint: Endpoint;
  onClose: () => void;
}

/** „Endpunkt löschen?“ nennt die Folge. Der Fokus beginnt bei „Abbrechen“. */
export function EndpointDeleteDialog({
  endpoint,
  onClose,
}: EndpointDeleteDialogProps): ReactElement {
  const [isDeleting, setIsDeleting] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  function remove(): void {
    setIsDeleting(true);
    setError(null);
    deleteEndpoint(endpoint.id)
      .then(onClose)
      .catch((reason: unknown) => {
        console.error('Endpunkt nicht gelöscht', reason);
        setError(deleteFailedText(commandErrorText(reason)));
        setIsDeleting(false);
      });
  }

  return (
    <Dialog labelledBy={TITLE_ID} className="agent-type-delete endpoint-delete" onClose={onClose}>
      <div className="agent-type-delete__header">
        <h3 id={TITLE_ID} className="agent-type-delete__title">
          {deleteTitle(endpoint)}
        </h3>
      </div>
      <div className="agent-type-delete__body">
        <p className="agent-type-delete__text">{DELETE_TEXT}</p>
        {error !== null && (
          <p className="agent-type-delete__error" role="alert">
            {error}
          </p>
        )}
      </div>
      <div className="agent-type-delete__footer">
        <button
          type="button"
          className="settings-view__button"
          title={DELETE_CANCEL_TITLE}
          aria-label={CANCEL_LABEL}
          onClick={onClose}
        >
          {CANCEL_LABEL}
        </button>
        <button
          type="button"
          className="settings-view__button agent-type-delete__danger"
          title={deleteAriaLabel(endpoint)}
          aria-label={deleteAriaLabel(endpoint)}
          disabled={isDeleting}
          onClick={remove}
        >
          {DELETE_LABEL}
        </button>
      </div>
    </Dialog>
  );
}
