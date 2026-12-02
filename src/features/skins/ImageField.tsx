import { open } from '@tauri-apps/plugin-dialog';
import { useState } from 'react';
import type { ReactElement } from 'react';
import type { PackFile } from '@/lib/bindings/PackFile';
import type { SkinPack } from '@/lib/bindings/SkinPack';
import { commandErrorText } from '@/lib/errors';
import { skinImageUrl } from './skinImage';
import './ImageField.css';

const BACKGROUND_EXTENSIONS: string[] = ['png', 'gif', 'webp'];
const ICON_EXTENSIONS: string[] = ['png', 'ico'];

interface ImageFieldProps {
  label: string;
  pack: SkinPack;
  /** Dateiname im Paketordner; `null` = noch keine Datei. */
  fileName: string | null;
  target: PackFile;
  /** `icon` erlaubt PNG und ICO, sonst PNG, GIF und WebP. */
  isIcon: boolean;
  /** Legt die Datei ab; liefert den Fehlersatz des Kerns oder `null`. */
  onSet: (target: PackFile, path: string) => Promise<string | null>;
  onRemove: (target: PackFile) => Promise<string | null>;
}

/** Ein Dateifeld: Vorschau, „Wählen …“ (nur der Dateidialog) und „Entfernen“. */
export function ImageField({
  label,
  pack,
  fileName,
  target,
  isIcon,
  onSet,
  onRemove,
}: ImageFieldProps): ReactElement {
  const [error, setError] = useState<string | null>(null);
  const [isBusy, setIsBusy] = useState<boolean>(false);

  async function run(operation: () => Promise<string | null>): Promise<void> {
    setIsBusy(true);
    setError(null);
    const problem: string | null = await operation();
    setIsBusy(false);
    setError(problem);
  }

  function pick(): void {
    open({
      multiple: false,
      directory: false,
      title: `${label}: Datei wählen`,
      filters: [{ name: 'Bilder', extensions: isIcon ? ICON_EXTENSIONS : BACKGROUND_EXTENSIONS }],
    })
      .then((path: string | null) => {
        if (path === null) {
          return undefined;
        }
        return run(() => onSet(target, path));
      })
      .catch((reason: unknown) => {
        console.error('Dateiauswahl nicht geöffnet', reason);
        setError(`Dateiauswahl nicht geöffnet: ${commandErrorText(reason)}`);
      });
  }

  const hint: string = isIcon
    ? 'PNG oder ICO, höchstens 2 MiB'
    : 'PNG, GIF oder WebP, höchstens 2 MiB';
  return (
    <div className="image-field" role="group" aria-label={label}>
      <span className="image-field__label">{label}</span>
      <span className="image-field__thumb">
        {fileName === null ? (
          '—'
        ) : (
          <img src={skinImageUrl(pack, fileName)} alt={`Vorschau: ${label}`} />
        )}
      </span>
      <span className="image-field__controls">
        <button
          type="button"
          className="settings-view__button"
          title={`${label} wählen (${hint})`}
          aria-label={`${label} wählen`}
          disabled={isBusy}
          onClick={pick}
        >
          Wählen …
        </button>
        {fileName !== null && (
          <button
            type="button"
            className="settings-view__button image-field__remove"
            title={`${label} entfernen`}
            aria-label={`${label} entfernen`}
            disabled={isBusy}
            onClick={(): void => {
              run(() => onRemove(target)).catch(() => undefined);
            }}
          >
            Entfernen
          </button>
        )}
        {error !== null && (
          <span className="image-field__error" role="alert">
            {error}
          </span>
        )}
      </span>
    </div>
  );
}
