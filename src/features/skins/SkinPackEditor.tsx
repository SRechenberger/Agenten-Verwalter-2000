import type { ReactElement } from 'react';
import { CommitField } from './CommitField';
import { nameError } from './limits';
import { StyleEditor } from './StyleEditor';
import { useSkinPack } from './useSkinPack';
import { useSkinsStore } from '@/stores/skins';
import './SkinPackEditor.css';

interface SkinPackEditorProps {
  packId: string;
}

/** Die Unteransicht der Einstellungen: ein Theme bearbeiten, mit „← Themes“ zurück zur Liste. Änderungen speichern sofort. */
export function SkinPackEditor({ packId }: SkinPackEditorProps): ReactElement {
  const setEditingPackId = useSkinsStore((state) => state.setEditingPackId);
  const { pack, loadError, actions } = useSkinPack(packId);

  const backButton: ReactElement = (
    <button
      type="button"
      className="settings-view__button"
      title="Zurück zur Liste der Themes"
      aria-label="Zurück zu den Themes"
      onClick={(): void => {
        setEditingPackId(null);
      }}
    >
      ← Themes
    </button>
  );

  let body: ReactElement;
  if (loadError !== null) {
    body = (
      <p className="skin-pack-editor__error" role="alert">
        {loadError}
      </p>
    );
  } else if (pack === null) {
    body = <p className="skin-pack-editor__hint">Theme wird geladen …</p>;
  } else {
    body = (
      <>
        <CommitField
          label="Name"
          value={pack.name}
          validate={(raw: string): string | null => nameError(raw, 'Der Name eines Themes')}
          onCommit={(raw: string): Promise<string | null> => actions.rename(raw.trim())}
        />
        <StyleEditor pack={pack} actions={actions} />
      </>
    );
  }
  return (
    <div className="skin-pack-editor">
      <div className="skin-pack-editor__back">{backButton}</div>
      {body}
    </div>
  );
}
