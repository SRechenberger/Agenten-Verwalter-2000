import { open, save } from '@tauri-apps/plugin-dialog';
import { useState } from 'react';
import type { ReactElement } from 'react';
import type { ColorScheme } from '@/lib/bindings/ColorScheme';
import type { SkinPack } from '@/lib/bindings/SkinPack';
import type { StyleColors } from '@/lib/bindings/StyleColors';
import type { StyleData } from '@/lib/bindings/StyleData';
import { commandErrorText } from '@/lib/errors';
import { deleteSkin, exportSkin } from '@/lib/skins';
import { useSkinsStore } from '@/stores/skins';
import { SkinDeleteDialog } from './SkinDeleteDialog';
import { styleOf } from './styleOf';
import './SkinPackList.css';

const ZIP_FILTERS = [{ name: 'ZIP', extensions: ['zip'] }];
/** Zeichen, die ein Windows-Dateiname nicht trägt. */
const FORBIDDEN_FILE_CHARS = /[\\/:*?"<>|]/g;
const RADIO_NAME = 'skin-style';

interface SkinPackListProps {
  packs: readonly SkinPack[] | null;
  loadError: string | null;
  /** Die ID des aktiven Themes; `null` = Standard. */
  activeId: string | null;
  colorScheme: ColorScheme;
  /** Wählt das Theme (`null` = Standard) und liefert, ob es gespeichert wurde. */
  onActivate: (id: string | null) => Promise<boolean>;
  /** Der Satz zu einem Anlegen oder Importieren, der unter der Liste steht. */
  onCreate: () => Promise<string | null>;
  onImport: (path: string) => Promise<string | null>;
}

/** Hell oder dunkel, wie das Farbschema es gerade auflöst (bei „System“ nach dem Betriebssystem). */
function isDark(colorScheme: ColorScheme): boolean {
  if (colorScheme === 'system') {
    return window.matchMedia('(prefers-color-scheme: dark)').matches;
  }
  return colorScheme === 'dark';
}

/** Die Liste der Themes: „Standard“ oben, darunter die Themes nach Name; Anlegen und Importieren stehen im Kopf der Zeile. */
export function SkinPackList({
  packs,
  loadError,
  activeId,
  colorScheme,
  onActivate,
  onCreate,
  onImport,
}: SkinPackListProps): ReactElement {
  const setEditingPackId = useSkinsStore((state) => state.setEditingPackId);
  const [toDelete, setToDelete] = useState<SkinPack | null>(null);
  /** Ein Satz zu Anlegen, Export und Import (Erfolg oder Ablehnung) unter der Liste. */
  const [notice, setNotice] = useState<string | null>(null);
  const [noticeIsError, setNoticeIsError] = useState<boolean>(false);

  function say(text: string, isError: boolean): void {
    setNotice(text);
    setNoticeIsError(isError);
  }

  function exportPack(pack: SkinPack): void {
    setNotice(null);
    save({
      defaultPath: `${pack.name.replace(FORBIDDEN_FILE_CHARS, '-')}.zip`,
      filters: ZIP_FILTERS,
    })
      .then((destination: string | null) => {
        if (destination === null) {
          return undefined;
        }
        return exportSkin(pack.id, destination).then(() => {
          say(`„${pack.name}“ exportiert.`, false);
        });
      })
      .catch((reason: unknown) => {
        console.error('Theme nicht exportiert', reason);
        say(commandErrorText(reason), true);
      });
  }

  function importPack(): void {
    setNotice(null);
    open({ multiple: false, directory: false, filters: ZIP_FILTERS })
      .then((picked: string | null) => {
        if (picked === null) {
          return undefined;
        }
        return onImport(picked).then((problem: string | null) => {
          if (problem !== null) {
            say(problem, true);
          }
        });
      })
      .catch((reason: unknown) => {
        console.error('Theme nicht importiert', reason);
        say(commandErrorText(reason), true);
      });
  }

  function createPack(): void {
    setNotice(null);
    onCreate()
      .then((problem: string | null) => {
        if (problem !== null) {
          say(problem, true);
        }
      })
      .catch(() => undefined);
  }

  function renderSwatches(pack: SkinPack): ReactElement {
    const style: StyleData | null = styleOf(pack);
    if (style === null) {
      return <span className="skin-list__swatches skin-list__swatches--none" aria-hidden="true" />;
    }
    const colors: StyleColors = style[isDark(colorScheme) ? 'dark' : 'light'];
    return (
      <span className="skin-list__swatches" aria-hidden="true">
        {[colors.base, colors.sidebar, colors.accent, colors.fg].map(
          (color: string, index: number) => (
            <i key={`${color}-${String(index)}`} style={{ background: color }} />
          ),
        )}
      </span>
    );
  }

  function renderPick(
    id: string | null,
    label: string,
    swatches: ReactElement | null,
  ): ReactElement {
    return (
      <label className="skin-list__pick">
        <input
          type="radio"
          name={RADIO_NAME}
          className="skin-list__radio"
          checked={activeId === id}
          onChange={(): void => {
            onActivate(id).catch(() => undefined);
          }}
        />
        {swatches ?? (
          <span className="skin-list__swatches skin-list__swatches--none" aria-hidden="true" />
        )}
        <span className="skin-list__name">
          {label}
          {activeId === id && <span className="skin-list__mark">aktiv</span>}
        </span>
      </label>
    );
  }

  function renderRow(pack: SkinPack): ReactElement {
    return (
      <li key={pack.id} className="skin-list__item">
        {renderPick(pack.id, pack.name, renderSwatches(pack))}
        <span className="skin-list__actions">
          <button
            type="button"
            className="settings-view__button"
            title="Theme bearbeiten"
            aria-label={`${pack.name} bearbeiten`}
            onClick={(): void => {
              setEditingPackId(pack.id);
            }}
          >
            Bearbeiten
          </button>
          <button
            type="button"
            className="settings-view__button"
            title="Theme als ZIP-Datei speichern"
            aria-label={`${pack.name} exportieren`}
            onClick={(): void => {
              exportPack(pack);
            }}
          >
            Exportieren …
          </button>
          <button
            type="button"
            className="settings-view__button skin-list__danger"
            title="Theme löschen"
            aria-label={`${pack.name} löschen`}
            onClick={(): void => {
              setToDelete(pack);
            }}
          >
            Löschen
          </button>
        </span>
      </li>
    );
  }

  const toolbar: ReactElement = (
    <span className="skin-list__toolbar">
      <button
        type="button"
        className="settings-view__button"
        title="Neues Theme mit den eingebauten Farben anlegen"
        aria-label="Neues Theme"
        onClick={createPack}
      >
        ＋ Theme
      </button>
      <button
        type="button"
        className="settings-view__button"
        title="Theme aus einer ZIP-Datei importieren"
        aria-label="Theme importieren"
        onClick={importPack}
      >
        Importieren …
      </button>
    </span>
  );

  return (
    <div className="skin-list">
      <div className="skin-list__head">{toolbar}</div>
      {packs === null && loadError === null && (
        <span className="skin-list__muted">Themes werden geladen …</span>
      )}
      {packs !== null && (
        <ul className="skin-list__list">
          <li className="skin-list__item">{renderPick(null, 'Standard', null)}</li>
          {packs.map(renderRow)}
        </ul>
      )}
      {(loadError !== null || notice !== null) && (
        <p
          className={`skin-list__note${loadError !== null || noticeIsError ? ' skin-list__note--error' : ''}`}
          role={loadError !== null || noticeIsError ? 'alert' : 'status'}
        >
          {loadError ?? notice}
        </p>
      )}
      {toDelete !== null && (
        <SkinDeleteDialog
          pack={toDelete}
          onBeforeDelete={async (): Promise<void> => {
            if (activeId === toDelete.id && !(await onActivate(null))) {
              throw new Error('Die Auswahl konnte nicht aufgehoben werden.');
            }
          }}
          onDelete={() => deleteSkin(toDelete.id)}
          onClose={(): void => {
            setToDelete(null);
          }}
        />
      )}
    </div>
  );
}
