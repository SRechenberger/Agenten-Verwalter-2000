import { useState } from 'react';
import type { ReactElement } from 'react';
import type { PackFile } from '@/lib/bindings/PackFile';
import type { SkinData } from '@/lib/bindings/SkinData';
import type { SkinPack } from '@/lib/bindings/SkinPack';
import type { StyleColors } from '@/lib/bindings/StyleColors';
import type { StyleData } from '@/lib/bindings/StyleData';
import { ColorField } from './ColorField';
import { contrastWarning } from './contrast';
import { ImageField } from './ImageField';
import { MAX_OPACITY } from './limits';
import { OpacityField } from './OpacityField';
import type { SkinPackActions } from './useSkinPack';
import './StyleEditor.css';

interface StyleEditorProps {
  pack: SkinPack;
  /** Die Stildaten von `pack`, schon eingeengt. */
  style: StyleData;
  actions: SkinPackActions;
}

type Scheme = 'light' | 'dark';

const SCHEMES: readonly { id: Scheme; label: string }[] = [
  { id: 'light', label: 'Hell' },
  { id: 'dark', label: 'Dunkel' },
];

/** Feld → Beschriftung, in der Reihenfolge des Editors. */
const COLOR_FIELDS: readonly { key: keyof StyleColors; label: string }[] = [
  { key: 'base', label: 'Grund' },
  { key: 'sidebar', label: 'Seitenleiste' },
  { key: 'surface', label: 'Fläche' },
  { key: 'border', label: 'Rand' },
  { key: 'fg', label: 'Schrift' },
  { key: 'muted', label: 'Schrift gedämpft' },
  { key: 'accent', label: 'Akzent' },
];

/** Editor eines Themes: Farben je hell und dunkel, zwei Hintergrundbilder mit Deckkraft, Fenster-Symbol. */
export function StyleEditor({ pack, style, actions }: StyleEditorProps): ReactElement {
  const [error, setError] = useState<string | null>(null);
  function saveStyle(update: (current: StyleData) => StyleData): void {
    actions
      .save((current: SkinData): SkinData => {
        if (current.kind !== 'style') {
          return current;
        }
        const next: StyleData = update(current.data);
        return next === current.data ? current : { kind: 'style', data: next };
      })
      .then(setError)
      .catch(() => undefined);
  }

  function setColor(scheme: Scheme, key: keyof StyleColors, value: string): void {
    saveStyle((current: StyleData) => ({
      ...current,
      [scheme]: { ...current[scheme], [key]: value },
    }));
  }

  function renderColumn(scheme: Scheme, label: string): ReactElement {
    const colors: StyleColors = style[scheme];
    return (
      <div className="style-editor__column" role="group" aria-label={label}>
        <h3 className="style-editor__heading">{label}</h3>
        {COLOR_FIELDS.map((field) => (
          <ColorField
            key={`${scheme}-${field.key}`}
            label={field.label}
            value={colors[field.key]}
            warning={contrastWarning(colors, field.key)}
            onCommit={(value: string): void => {
              setColor(scheme, field.key, value);
            }}
          />
        ))}
      </div>
    );
  }

  function renderBackground(
    label: string,
    target: PackFile,
    fileName: string | null,
    opacity: number,
    key: 'sidebarOpacity' | 'contentOpacity',
  ): ReactElement {
    return (
      <>
        <ImageField
          label={label}
          pack={pack}
          fileName={fileName}
          target={target}
          isIcon={false}
          onSet={actions.setFile}
          onRemove={actions.removeFile}
        />
        <OpacityField
          label={`Deckkraft ${label}`}
          value={opacity}
          max={MAX_OPACITY}
          onCommit={(value: number): void => {
            saveStyle((current: StyleData) => ({ ...current, [key]: value }));
          }}
        />
      </>
    );
  }

  return (
    <div className="style-editor">
      <div className="style-editor__columns">
        {SCHEMES.map((scheme) => renderColumn(scheme.id, scheme.label))}
      </div>
      <p className="style-editor__hint">
        Ein Hinweis erscheint, wenn Schrift oder Akzent zum Grund weniger als 3 : 1 Kontrast haben;
        gespeichert wird trotzdem. Das Farbschema unter „Darstellung“ entscheidet, welcher Satz
        gilt.
      </p>
      <div className="style-editor__files">
        {renderBackground(
          'Bild Seitenleiste',
          { kind: 'sidebarImage' },
          style.sidebarImage,
          style.sidebarOpacity,
          'sidebarOpacity',
        )}
        {renderBackground(
          'Bild Inhalt',
          { kind: 'contentImage' },
          style.contentImage,
          style.contentOpacity,
          'contentOpacity',
        )}
        <ImageField
          label="Fenster-Symbol"
          pack={pack}
          fileName={style.icon}
          target={{ kind: 'icon' }}
          isIcon
          onSet={actions.setFile}
          onRemove={actions.removeFile}
        />
      </div>
      <p className="style-editor__hint">
        Die Deckkraft der Bilder ist höchstens {String(MAX_OPACITY)} %, damit Text lesbar bleibt.
        Ohne Symbol oder bei einem Fehler gilt das eingebaute Symbol.
      </p>
      {error !== null && (
        <p className="style-editor__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
