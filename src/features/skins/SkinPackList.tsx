import { open, save } from '@tauri-apps/plugin-dialog';
import { useState } from 'react';
import type { ReactElement } from 'react';
import type { ColorScheme } from '@/lib/bindings/ColorScheme';
import type { SkinKind } from '@/lib/bindings/SkinKind';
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

/** Die Texte je Art des Pakets: Themes und Klangthemen teilen sich die Liste. */
const TEXTS: Record<
  SkinKind,
  { noun: string; plural: string; create: string; createTitle: string; standardNote: string | null }
> = {
  style: {
    noun: 'Theme',
    plural: 'Themes',
    create: '＋ Theme',
    createTitle: 'Neues Theme mit den eingebauten Farben anlegen',
    standardNote: null,
  },
  sound: {
    noun: 'Klangthema',
    plural: 'Klangthemen',
    create: '＋ Klangthema',
    createTitle: 'Neues Klangthema mit den eingebauten Tönen anlegen',
    standardNote: 'eingebaute Töne',
  },
};

interface SkinPackListProps {
  /** Welche Art die Liste zeigt; sie bestimmt Texte und Zusatz je Zeile. */
  kind: SkinKind;
  packs: readonly SkinPack[] | null;
  loadError: string | null;
  /** Die ID des aktiven Pakets; `null` = Standard. */
  activeId: string | null;
  colorScheme: ColorScheme;
  /** Wählt das Paket (`null` = Standard) und liefert, ob es gespeichert wurde. */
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
  kind,
  packs,
  loadError,
  activeId,
  colorScheme,
  onActivate,
  onCreate,
  onImport,
}: SkinPackListProps): ReactElement {
  const text = TEXTS[kind];
  const radioName = `skin-${kind}`;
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
        console.error(`${text.noun} nicht exportiert`, reason);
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
        console.error(`${text.noun} nicht importiert`, reason);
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

  /** Zusatz der Klangthemen: wie viele Töne eine eigene Datei haben. */
  function ownTones(pack: SkinPack): string | null {
    if (pack.data.kind !== 'sound') {
      return null;
    }
    const count: number = Object.values(pack.data.data.tones).filter(
      (tone) => tone.file !== undefined,
    ).length;
    return `${String(count)} eigene ${count === 1 ? 'Ton' : 'Töne'}`;
  }

  function renderSwatches(pack: SkinPack): ReactElement | null {
    if (kind === 'sound') {
      return null;
    }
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
    extra: string | null,
  ): ReactElement {
    return (
      <label className={`skin-list__pick${kind === 'sound' ? ' skin-list__pick--plain' : ''}`}>
        <input
          type="radio"
          name={radioName}
          className="skin-list__radio"
          checked={activeId === id}
          onChange={(): void => {
            onActivate(id).catch(() => undefined);
          }}
        />
        {kind === 'style' &&
          (swatches ?? (
            <span className="skin-list__swatches skin-list__swatches--none" aria-hidden="true" />
          ))}
        <span className="skin-list__name">
          {label}
          {activeId === id && <span className="skin-list__mark">aktiv</span>}
          {extra !== null && <span className="skin-list__extra">{extra}</span>}
        </span>
      </label>
    );
  }

  function renderRow(pack: SkinPack): ReactElement {
    return (
      <li key={pack.id} className="skin-list__item">
        {renderPick(pack.id, pack.name, renderSwatches(pack), ownTones(pack))}
        <span className="skin-list__actions">
          <button
            type="button"
            className="settings-view__button"
            title={`${text.noun} bearbeiten`}
            aria-label={`${pack.name} bearbeiten`}
            onClick={(): void => {
              setEditingPackId(pack.id, kind);
            }}
          >
            Bearbeiten
          </button>
          <button
            type="button"
            className="settings-view__button"
            title={`${text.noun} als ZIP-Datei speichern`}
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
            title={`${text.noun} löschen`}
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
        title={text.createTitle}
        aria-label={`Neues ${text.noun}`}
        onClick={createPack}
      >
        {text.create}
      </button>
      <button
        type="button"
        className="settings-view__button"
        title={`${text.noun} aus einer ZIP-Datei importieren`}
        aria-label={`${text.noun} importieren`}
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
        <span className="skin-list__muted">{text.plural} werden geladen …</span>
      )}
      {packs !== null && (
        <ul className="skin-list__list">
          <li className="skin-list__item">
            {renderPick(null, 'Standard', null, text.standardNote)}
          </li>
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
          noun={text.noun}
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
