import { open } from '@tauri-apps/plugin-dialog';
import { useState } from 'react';
import type { ReactElement } from 'react';
import { KIND_LABEL } from '@/features/dashboard/dashboardTexts';
import { SoundRange, TIERS } from '@/features/settings/SoundRows';
import { defaultSound, soundOf } from '@/features/sounds/soundChoice';
import { SOUND_IDS, SOUND_LABEL } from '@/features/sounds/soundTexts';
import type { BuiltinSound } from '@/lib/bindings/BuiltinSound';
import type { DashboardTaskKind } from '@/lib/bindings/DashboardTaskKind';
import type { SkinData } from '@/lib/bindings/SkinData';
import type { SoundData } from '@/lib/bindings/SoundData';
import type { SoundSettings } from '@/lib/bindings/SoundSettings';
import type { SoundTone } from '@/lib/bindings/SoundTone';
import { commandErrorText } from '@/lib/errors';
import { playSound } from '@/lib/sounds';
import { useSettingsStore } from '@/stores/settings';
import { useSkinsStore } from '@/stores/skins';
import { CommitField } from './CommitField';
import { nameError } from './limits';
import { useSkinPack } from './useSkinPack';
import './SoundThemeEditor.css';
import './SkinPackEditor.css';

const AUDIO_FILTERS = [{ name: 'Ton', extensions: ['wav', 'ogg', 'mp3'] }];
/** Wert der Auswahl für „Eigene Datei“; die Bausteine sind `''` (Standard) und die Kennungen der eingebauten Töne. */
const FILE_VALUE = 'file';

interface Note {
  kind: DashboardTaskKind;
  text: string;
  isError: boolean;
}

/** Der Ton einer Art mit geänderter Auswahl oder geändertem Pegel; Datei bleibt, wie sie ist (der Kern setzt sie). */
function withTone(
  data: SoundData,
  kind: DashboardTaskKind,
  patch: { builtin?: BuiltinSound | null; level?: number },
): SoundData {
  const old: SoundTone | undefined = data.tones[kind];
  const builtin: BuiltinSound | undefined =
    patch.builtin === undefined ? old?.builtin : (patch.builtin ?? undefined);
  const tone: SoundTone = {
    level: patch.level ?? old?.level ?? 100,
    ...(old?.file === undefined ? {} : { file: old.file }),
    ...(builtin === undefined ? {} : { builtin }),
  };
  return { tones: { ...data.tones, [kind]: tone } };
}

interface SoundThemeEditorProps {
  packId: string;
}

/** Die Unteransicht der Einstellungen: ein Klangthema bearbeiten, mit „← Klangthemen“ zurück zur Liste. Änderungen
 *  speichern sofort. */
export function SoundThemeEditor({ packId }: SoundThemeEditorProps): ReactElement {
  const setEditingPackId = useSkinsStore((state) => state.setEditingPackId);
  const sounds: SoundSettings | undefined = useSettingsStore((state) => state.settings?.sounds);
  const { pack, loadError, actions } = useSkinPack(packId);
  const [note, setNote] = useState<Note | null>(null);

  const data: SoundData | null = pack?.data.kind === 'sound' ? pack.data.data : null;

  function say(kind: DashboardTaskKind, problem: string | null): void {
    setNote(problem === null ? null : { kind, text: problem, isError: true });
  }

  function saveTone(
    kind: DashboardTaskKind,
    patch: { builtin?: BuiltinSound | null; level?: number },
  ): Promise<string | null> {
    return actions.save((current: SkinData): SkinData => {
      if (current.kind !== 'sound') {
        return current;
      }
      return { kind: 'sound', data: withTone(current.data, kind, patch) };
    });
  }

  function chooseTone(kind: DashboardTaskKind, hasFile: boolean, value: string): void {
    setNote(null);
    if (value === FILE_VALUE) {
      pickFile(kind);
      return;
    }
    const builtin: BuiltinSound | null = value === '' ? null : (value as BuiltinSound);
    // Erst die Datei entfernen, sonst gewänne sie gegen den eingebauten Ton; dann speichern.
    (hasFile ? actions.removeFile({ kind: 'sound', cardKind: kind }) : Promise.resolve(null))
      .then((problem: string | null) => problem ?? saveTone(kind, { builtin }))
      .then((problem: string | null) => {
        say(kind, problem);
      })
      .catch(() => undefined);
  }

  function pickFile(kind: DashboardTaskKind): void {
    setNote(null);
    open({ multiple: false, directory: false, filters: AUDIO_FILTERS })
      .then((picked: string | null) => {
        if (picked === null) {
          return undefined;
        }
        return actions.setFile({ kind: 'sound', cardKind: kind }, picked).then((problem) => {
          say(kind, problem);
        });
      })
      .catch((reason: unknown) => {
        console.error('Tondatei nicht gewählt', reason);
        say(kind, commandErrorText(reason));
      });
  }

  function removeFile(kind: DashboardTaskKind): void {
    setNote(null);
    actions
      .removeFile({ kind: 'sound', cardKind: kind })
      .then((problem: string | null) => {
        say(kind, problem);
      })
      .catch(() => undefined);
  }

  function preview(kind: DashboardTaskKind): void {
    if (pack === null || data === null || sounds === undefined) {
      return;
    }
    // Die feste Wahl dieser Art aus „Töne je Art“ bleibt draußen: ▶ spielt den Ton dieser Zeile.
    const entry = sounds.kinds[kind];
    const own: SoundSettings =
      entry === undefined
        ? sounds
        : { ...sounds, kinds: { ...sounds.kinds, [kind]: { ...entry, sound: null } } };
    const choice = soundOf(kind, own, { packId: pack.id, data });
    setNote(null);
    playSound(choice.source, choice.volume)
      .then((sentence: string | null) => {
        if (sentence !== null) {
          setNote({ kind, text: sentence, isError: false });
        }
      })
      .catch((reason: unknown) => {
        setNote({ kind, text: `Ton nicht gespielt: ${commandErrorText(reason)}`, isError: true });
      });
  }

  const backButton: ReactElement = (
    <button
      type="button"
      className="settings-view__button"
      title="Zurück zur Liste der Klangthemen"
      aria-label="Zurück zu den Klangthemen"
      onClick={(): void => {
        setEditingPackId(null);
      }}
    >
      ← Klangthemen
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
    body = <p className="skin-pack-editor__hint">Klangthema wird geladen …</p>;
  } else if (data === null) {
    body = <p className="skin-pack-editor__hint">Das ist kein Klangthema.</p>;
  } else {
    body = (
      <>
        <CommitField
          label="Name"
          value={pack.name}
          validate={(raw: string): string | null => nameError(raw, 'Der Name eines Klangthemas')}
          onCommit={(raw: string): Promise<string | null> => actions.rename(raw.trim())}
        />
        <table className="sound-theme" aria-label="Töne des Klangthemas">
          <thead>
            <tr>
              <th scope="col">Art</th>
              <th scope="col">Ton</th>
              <th scope="col">Datei</th>
              <th scope="col">Pegel</th>
              <th scope="col">
                <span className="sound-theme__hidden">Probehören</span>
              </th>
            </tr>
          </thead>
          {TIERS.map((tier) => (
            <tbody key={tier.label}>
              <tr className="sound-theme__tier">
                <th colSpan={5} scope="colgroup">
                  {tier.label}
                </th>
              </tr>
              {tier.kinds.map((kind: DashboardTaskKind) => {
                const tone: SoundTone | undefined = data.tones[kind];
                const label: string = KIND_LABEL[kind];
                const file: string | undefined = tone?.file;
                const value: string = file === undefined ? (tone?.builtin ?? '') : FILE_VALUE;
                return [
                  <tr key={kind}>
                    <td className="sound-theme__kind">{label}</td>
                    <td>
                      <select
                        className="sound-theme__select"
                        value={value}
                        aria-label={`${label}: Ton`}
                        onChange={(event): void => {
                          chooseTone(kind, file !== undefined, event.target.value);
                        }}
                      >
                        <option value="">Standard ({SOUND_LABEL[defaultSound(kind).sound]})</option>
                        {SOUND_IDS.map((id: BuiltinSound) => (
                          <option key={id} value={id}>
                            {SOUND_LABEL[id]}
                          </option>
                        ))}
                        <option value={FILE_VALUE} disabled={file === undefined}>
                          Eigene Datei
                        </option>
                      </select>
                    </td>
                    <td>
                      <span className="sound-theme__file">
                        {file === undefined ? (
                          <button
                            type="button"
                            className="sound-theme__button"
                            title={`${label}: Tondatei wählen (WAV, OGG oder MP3)`}
                            aria-label={`${label}: Datei wählen`}
                            onClick={(): void => {
                              pickFile(kind);
                            }}
                          >
                            Datei …
                          </button>
                        ) : (
                          <>
                            <span className="sound-theme__name" title={file}>
                              {file}
                            </span>
                            <button
                              type="button"
                              className="sound-theme__button"
                              title={`${label}: Datei entfernen`}
                              aria-label={`${label}: Datei entfernen`}
                              onClick={(): void => {
                                removeFile(kind);
                              }}
                            >
                              ✕
                            </button>
                          </>
                        )}
                      </span>
                    </td>
                    <td>
                      <SoundRange
                        value={tone?.level ?? 100}
                        label={`${label}: Pegel`}
                        onCommit={(level: number): void => {
                          setNote(null);
                          saveTone(kind, { level })
                            .then((problem: string | null) => {
                              say(kind, problem);
                            })
                            .catch(() => undefined);
                        }}
                      />
                    </td>
                    <td>
                      <button
                        type="button"
                        className="sound-theme__button"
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
                  note?.kind === kind && (
                    <tr key={`${kind}-note`}>
                      <td
                        colSpan={5}
                        className={note.isError ? 'sound-theme__error' : 'sound-theme__hint'}
                        role={note.isError ? 'alert' : 'status'}
                      >
                        {note.text}
                      </td>
                    </tr>
                  ),
                ];
              })}
            </tbody>
          ))}
        </table>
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
