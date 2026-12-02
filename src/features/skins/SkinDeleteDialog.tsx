import { useState } from 'react';
import type { ReactElement } from 'react';
import { Dialog } from '@/components/Dialog';
import type { SkinPack } from '@/lib/bindings/SkinPack';
import { commandErrorText } from '@/lib/errors';
// Dieselbe Rückfrage wie beim Löschen eines Endpunkts.
import '@/features/agenttypes/AgentTypeDeleteDialog.css';

const TITLE_ID = 'skin-delete-title';

interface SkinDeleteDialogProps {
  pack: SkinPack;
  /** „Theme“ oder „Klangthema“. */
  noun: string;
  /** Hebt zuerst die Wahl auf, wenn das Paket aktiv ist; wirft bei einem Fehler. */
  onBeforeDelete: () => Promise<void>;
  /** Löscht Zeile und Ordner. */
  onDelete: () => Promise<void>;
  onClose: () => void;
}

/** „Theme löschen?“ (oder „Klangthema“) nennt die Folge. Der Fokus beginnt bei „Abbrechen“. */
export function SkinDeleteDialog({
  pack,
  noun,
  onBeforeDelete,
  onDelete,
  onClose,
}: SkinDeleteDialogProps): ReactElement {
  const [isDeleting, setIsDeleting] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  function remove(): void {
    setIsDeleting(true);
    setError(null);
    onBeforeDelete()
      .then(onDelete)
      .then(onClose)
      .catch((reason: unknown) => {
        console.error(`${noun} nicht gelöscht`, reason);
        setError(`Das ${noun} wurde nicht gelöscht: ${commandErrorText(reason)}`);
        setIsDeleting(false);
      });
  }

  return (
    <Dialog labelledBy={TITLE_ID} className="agent-type-delete" onClose={onClose}>
      <div className="agent-type-delete__header">
        <h3 id={TITLE_ID} className="agent-type-delete__title">
          {noun} „{pack.name}“ löschen?
        </h3>
      </div>
      <div className="agent-type-delete__body">
        <p className="agent-type-delete__text">
          {pack.data.kind === 'sound'
            ? 'Das Klangthema samt seinen Tondateien wird endgültig gelöscht. Ist es aktiv, klingen danach wieder die eingebauten Töne.'
            : 'Das Theme samt seinen Bildern und dem Symbol wird endgültig gelöscht. Ist es aktiv, gelten danach wieder die eingebauten Farben.'}
        </p>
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
          title="Schließen, ohne zu löschen"
          aria-label="Abbrechen"
          onClick={onClose}
        >
          Abbrechen
        </button>
        <button
          type="button"
          className="settings-view__button agent-type-delete__danger"
          title={`${noun} „${pack.name}“ löschen`}
          aria-label={`${noun} „${pack.name}“ löschen`}
          disabled={isDeleting}
          onClick={remove}
        >
          Löschen
        </button>
      </div>
    </Dialog>
  );
}
