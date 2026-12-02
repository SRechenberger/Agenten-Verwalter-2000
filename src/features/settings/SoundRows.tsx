import { useState } from 'react';
import type { ReactElement } from 'react';
import { KIND_LABEL } from '@/features/dashboard/dashboardTexts';
import { TIER_LABEL, tierOfKind } from '@/features/dashboard/postfach';
import { SettingRow } from '@/features/settings/SettingRow';
import { defaultSound, soundOf, type SoundTheme } from '@/features/sounds/soundChoice';
import { SOUND_IDS, SOUND_LABEL } from '@/features/sounds/soundTexts';
import type { BuiltinSound } from '@/lib/bindings/BuiltinSound';
import type { DashboardTaskKind } from '@/lib/bindings/DashboardTaskKind';
import type { SettingsChange } from '@/lib/bindings/SettingsChange';
import type { SoundKindOverride } from '@/lib/bindings/SoundKindOverride';
import type { SoundSettings } from '@/lib/bindings/SoundSettings';
import { commandErrorText } from '@/lib/errors';
import { playSound } from '@/lib/sounds';
import { useSkinsStore } from '@/stores/skins';
import './SoundRows.css';

type Save = (change: SettingsChange) => Promise<boolean>;

const KINDS = Object.keys(KIND_LABEL) as DashboardTaskKind[];
export const TIERS: readonly { label: string; kinds: DashboardTaskKind[] }[] = TIER_LABEL.map(
  (label: string, tier: number) => ({
    label,
    kinds: KINDS.filter((kind: DashboardTaskKind) => tierOfKind(kind) === tier),
  }),
).filter((tier) => tier.kinds.length > 0);

interface SoundRangeProps {
  value: number;
  label: string;
  onCommit: (value: number) => void;
}

/** Regler 0 bis 100 in Schritten von 5; gespeichert wird beim Loslassen, nicht bei jedem Schritt des Ziehens. */
export function SoundRange({ value, label, onCommit }: SoundRangeProps): ReactElement {
  const [draft, setDraft] = useState<number | null>(null);
  function commit(): void {
    if (draft !== null && draft !== value) {
      onCommit(draft);
    }
    setDraft(null);
  }
  const shown: number = draft ?? value;
  return (
    <span className="sound-range">
      <input
        type="range"
        className="sound-range__input"
        min={0}
        max={100}
        step={5}
        value={shown}
        aria-label={label}
        onChange={(event): void => {
          setDraft(Number(event.target.value));
        }}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
      />
      <span className="sound-range__value">{String(shown)} %</span>
    </span>
  );
}

interface SoundVolumeRowProps {
  sounds: SoundSettings;
  save: Save;
}

export function SoundVolumeRow({ sounds, save }: SoundVolumeRowProps): ReactElement {
  return (
    <SettingRow id="soundVolume">
      <SoundRange
        value={sounds.volume}
        label="Gesamtlautstärke"
        onCommit={(volume: number): void => {
          save({ kind: 'sounds', value: { ...sounds, volume } }).catch(() => undefined);
        }}
      />
    </SettingRow>
  );
}

function isChanged(kind: DashboardTaskKind, entry: SoundKindOverride | undefined): boolean {
  const standard = defaultSound(kind);
  return (
    (entry?.enabled ?? standard.enabled) !== standard.enabled ||
    (entry?.sound ?? null) !== null ||
    (entry?.volume ?? 100) !== 100
  );
}

interface SoundKindsRowProps {
  sounds: SoundSettings;
  save: Save;
}

/** Die Tabelle „Töne je Art“ (ADR 088), gruppiert nach den Stufen des Postfachs. Gespeichert wird je Art nur die
 *  Abweichung vom Standard; „wie Klangthema“ (leer) folgt dem aktiven Klangthema. */
export function SoundKindsRow({ sounds, save }: SoundKindsRowProps): ReactElement {
  const activeSound: SoundTheme | null = useSkinsStore((state) => state.activeSound);
  const [playNote, setPlayNote] = useState<{
    kind: DashboardTaskKind;
    text: string;
    isError: boolean;
  } | null>(null);

  function change(kind: DashboardTaskKind, patch: Partial<SoundKindOverride>): void {
    const standard = defaultSound(kind);
    const merged: SoundKindOverride = {
      enabled: sounds.kinds[kind]?.enabled ?? null,
      sound: sounds.kinds[kind]?.sound ?? null,
      volume: sounds.kinds[kind]?.volume ?? null,
      ...patch,
    };
    // Schalter und Lautstärke gleich dem Standard sind keine Abweichung; eine feste Wahl bleibt fest, auch wenn sie dem
    // Standard der Art gleicht (E9, ADR 089).
    const entry: SoundKindOverride = {
      enabled: merged.enabled === standard.enabled ? null : merged.enabled,
      sound: merged.sound,
      volume: merged.volume === 100 ? null : merged.volume,
    };
    save({ kind: 'sounds', value: { ...sounds, kinds: { ...sounds.kinds, [kind]: entry } } }).catch(
      () => undefined,
    );
  }

  function resetAll(): void {
    save({ kind: 'sounds', value: { ...sounds, kinds: {} } }).catch(() => undefined);
  }

  function preview(kind: DashboardTaskKind): void {
    const choice = soundOf(kind, sounds, activeSound);
    setPlayNote(null);
    playSound(choice.source, choice.volume)
      .then((sentence: string | null) => {
        if (sentence !== null) {
          setPlayNote({ kind, text: sentence, isError: false });
        }
      })
      .catch((reason: unknown) => {
        setPlayNote({
          kind,
          text: `Ton nicht gespielt: ${commandErrorText(reason)}`,
          isError: true,
        });
      });
  }

  return (
    <SettingRow
      id="soundKinds"
      isWide
      action={
        <button
          type="button"
          className="sound-kinds__reset"
          title="Alle Arten auf ihren Standard zurücksetzen"
          aria-label="Alle Arten auf ihren Standard zurücksetzen"
          disabled={Object.keys(sounds.kinds).length === 0}
          onClick={resetAll}
        >
          Standard
        </button>
      }
    >
      <table
        className={`sound-kinds${sounds.enabled ? '' : ' sound-kinds--muted'}`}
        aria-label="Töne je Art"
      >
        <thead>
          <tr>
            <th scope="col">
              <span className="sound-kinds__hidden">An</span>
            </th>
            <th scope="col">Art</th>
            <th scope="col">Ton</th>
            <th scope="col">Lautstärke der Art</th>
            <th scope="col">
              <span className="sound-kinds__hidden">Probehören</span>
            </th>
          </tr>
        </thead>
        {TIERS.map((tier) => (
          <tbody key={tier.label}>
            <tr className="sound-kinds__tier">
              <th colSpan={5} scope="colgroup">
                {tier.label}
              </th>
            </tr>
            {tier.kinds.map((kind: DashboardTaskKind) => {
              const entry: SoundKindOverride | undefined = sounds.kinds[kind];
              const standard = defaultSound(kind);
              const enabled: boolean = entry?.enabled ?? standard.enabled;
              const sound: BuiltinSound | null = entry?.sound ?? null;
              // Was gerade klingt, wenn die Art dem Klangthema folgt.
              const followed = soundOf(kind, { ...sounds, kinds: {} }, activeSound).source;
              const following: string =
                followed.kind === 'pack' ? 'eigene Datei' : SOUND_LABEL[followed.id];
              const nowId = `sound-kinds-now-${kind}`;
              const volume: number = entry?.volume ?? 100;
              const label: string = KIND_LABEL[kind];
              return [
                <tr key={kind} className={enabled ? undefined : 'sound-kinds__row--off'}>
                  <td>
                    <input
                      type="checkbox"
                      className="sound-kinds__check"
                      checked={enabled}
                      aria-label={`${label}: Ton an`}
                      onChange={(event): void => {
                        change(kind, { enabled: event.target.checked });
                      }}
                    />
                  </td>
                  <td className="sound-kinds__kind">
                    {label}
                    {isChanged(kind, entry) && (
                      <span className="sound-kinds__dot" title="geändert" aria-label="geändert" />
                    )}
                  </td>
                  <td>
                    <select
                      className="sound-kinds__select"
                      value={sound ?? ''}
                      aria-label={`${label}: Ton`}
                      aria-describedby={sound === null ? nowId : undefined}
                      onChange={(event): void => {
                        setPlayNote(null);
                        change(kind, {
                          sound:
                            event.target.value === '' ? null : (event.target.value as BuiltinSound),
                        });
                      }}
                    >
                      <option value="">wie Klangthema</option>
                      {SOUND_IDS.map((id: BuiltinSound) => (
                        <option key={id} value={id}>
                          {SOUND_LABEL[id]}
                        </option>
                      ))}
                    </select>
                    {sound === null && (
                      <span id={nowId} className="sound-kinds__now">
                        {following}
                      </span>
                    )}
                  </td>
                  <td>
                    <SoundRange
                      value={volume}
                      label={`${label}: Lautstärke der Art`}
                      onCommit={(next: number): void => {
                        change(kind, { volume: next });
                      }}
                    />
                  </td>
                  <td>
                    <button
                      type="button"
                      className="sound-kinds__play"
                      title={`${label}: Ton probehören`}
                      aria-label={`${label}: Ton probehören`}
                      onClick={(): void => {
                        preview(kind);
                      }}
                    >
                      ▶
                    </button>
                  </td>
                </tr>,
                playNote?.kind === kind && (
                  <tr key={`${kind}-note`}>
                    <td
                      colSpan={5}
                      className={playNote.isError ? 'sound-kinds__error' : 'sound-kinds__hint'}
                      role={playNote.isError ? 'alert' : 'status'}
                    >
                      {playNote.text}
                    </td>
                  </tr>
                ),
              ];
            })}
          </tbody>
        ))}
      </table>
    </SettingRow>
  );
}
