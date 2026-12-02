import type { ReactElement } from 'react';
import { SettingRow } from '@/features/settings/SettingRow';
import type { Settings } from '@/lib/bindings/Settings';
import type { SettingsChange } from '@/lib/bindings/SettingsChange';
import type { SkinPack } from '@/lib/bindings/SkinPack';
import { commandErrorText } from '@/lib/errors';
import { createSkin, importSkin } from '@/lib/skins';
import { useSkinsStore } from '@/stores/skins';
import { SkinPackEditor } from './SkinPackEditor';
import { SkinPackList } from './SkinPackList';
import { styleOf } from './styleOf';
import { useSkinPacks } from './useSkinPacks';

const NEW_THEME_NAME = 'Neues Theme';

interface ThemesRowProps {
  settings: Settings;
  save: (change: SettingsChange) => Promise<boolean>;
}

/** Die Zeile „Themes“ (ADR 086): die Liste oder, nach „Bearbeiten“, der Editor an ihrer Stelle. */
export function ThemesRow({ settings, save }: ThemesRowProps): ReactElement {
  const { packs: allPacks, error } = useSkinPacks();
  // Die Liste zeigt nur Themes; Klangthemen haben ihre eigene Zeile.
  const packs: SkinPack[] | null =
    allPacks?.filter((pack: SkinPack) => styleOf(pack) !== null) ?? null;
  const editingPackId: string | null = useSkinsStore((state) =>
    state.editingKind === 'style' ? state.editingPackId : null,
  );
  const setEditingPackId = useSkinsStore((state) => state.setEditingPackId);
  // Eine gespeicherte ID, zu der es kein Theme gibt, gilt wie Standard.
  const activeId: string | null =
    packs?.some((pack: SkinPack) => pack.id === settings.skinStyle) === true
      ? settings.skinStyle
      : null;

  function createTheme(): Promise<string | null> {
    return createSkin('style', NEW_THEME_NAME, null).then(
      (pack: SkinPack) => {
        setEditingPackId(pack.id);
        return null;
      },
      (reason: unknown) => {
        console.error('Theme nicht angelegt', reason);
        return commandErrorText(reason);
      },
    );
  }

  function importTheme(path: string): Promise<string | null> {
    return importSkin(path).then(
      () => null,
      (reason: unknown) => {
        console.error('Theme nicht importiert', reason);
        return commandErrorText(reason);
      },
    );
  }

  return (
    <SettingRow id="themes" isWide>
      {editingPackId === null ? (
        <SkinPackList
          kind="style"
          packs={packs}
          loadError={error}
          activeId={activeId}
          colorScheme={settings.colorScheme}
          onActivate={(id: string | null): Promise<boolean> =>
            save({ kind: 'skinStyle', value: id })
          }
          onCreate={createTheme}
          onImport={importTheme}
        />
      ) : (
        <SkinPackEditor packId={editingPackId} />
      )}
    </SettingRow>
  );
}
