import type { ReactElement } from 'react';
import { SettingRow } from '@/features/settings/SettingRow';
import type { Settings } from '@/lib/bindings/Settings';
import type { SettingsChange } from '@/lib/bindings/SettingsChange';
import type { SkinPack } from '@/lib/bindings/SkinPack';
import { commandErrorText } from '@/lib/errors';
import { createSkin, importSkin } from '@/lib/skins';
import { useSkinsStore } from '@/stores/skins';
import { SkinPackList } from './SkinPackList';
import { SoundThemeEditor } from './SoundThemeEditor';
import { useSkinPacks } from './useSkinPacks';

const NEW_SOUND_THEME_NAME = 'Neues Klangthema';

interface SoundThemesRowProps {
  settings: Settings;
  save: (change: SettingsChange) => Promise<boolean>;
}

/** Die Zeile „Klangthemen“ (ADR 089): die Liste oder, nach „Bearbeiten“, der Editor an ihrer Stelle. */
export function SoundThemesRow({ settings, save }: SoundThemesRowProps): ReactElement {
  const { packs: allPacks, error } = useSkinPacks();
  // Die Liste zeigt nur Klangthemen; Themes haben ihre eigene Zeile.
  const packs: SkinPack[] | null =
    allPacks?.filter((pack: SkinPack) => pack.data.kind === 'sound') ?? null;
  const editingPackId: string | null = useSkinsStore((state) =>
    state.editingKind === 'sound' ? state.editingPackId : null,
  );
  const setEditingPackId = useSkinsStore((state) => state.setEditingPackId);
  const activeSoundId: string | null = settings.skinSound ?? null;
  // Eine gespeicherte ID, zu der es kein Klangthema gibt, gilt wie Standard.
  const activeId: string | null =
    packs?.some((pack: SkinPack) => pack.id === activeSoundId) === true ? activeSoundId : null;

  function createSoundTheme(): Promise<string | null> {
    return createSkin('sound', NEW_SOUND_THEME_NAME, null).then(
      (pack: SkinPack) => {
        setEditingPackId(pack.id, 'sound');
        return null;
      },
      (reason: unknown) => {
        console.error('Klangthema nicht angelegt', reason);
        return commandErrorText(reason);
      },
    );
  }

  function importSoundTheme(path: string): Promise<string | null> {
    return importSkin(path).then(
      () => null,
      (reason: unknown) => {
        console.error('Klangthema nicht importiert', reason);
        return commandErrorText(reason);
      },
    );
  }

  return (
    <SettingRow id="soundThemes" isWide>
      {editingPackId === null ? (
        <SkinPackList
          kind="sound"
          packs={packs}
          loadError={error}
          activeId={activeId}
          colorScheme={settings.colorScheme}
          onActivate={(id: string | null): Promise<boolean> =>
            save({ kind: 'skinSound', value: id })
          }
          onCreate={createSoundTheme}
          onImport={importSoundTheme}
        />
      ) : (
        <SoundThemeEditor packId={editingPackId} />
      )}
    </SettingRow>
  );
}
