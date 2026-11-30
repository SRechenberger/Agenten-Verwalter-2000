import { useId, useState } from 'react';
import type { ReactElement } from 'react';
import { Dialog } from '@/components/Dialog';
import {
  SWITCH_BUTTON,
  SWITCH_CANCEL,
  SWITCH_CANCEL_TITLE,
  SWITCH_CONFIRM_TITLE,
  SWITCH_HEADING,
  SWITCH_LANE_LABEL,
  SWITCH_NOT_DONE,
  SWITCH_SCOPE_ALL,
  SWITCH_SCOPE_LABEL,
  SWITCH_SCOPE_LANE,
  SWITCH_TARGET_HINT,
  SWITCH_TARGET_LABEL,
  SWITCH_TARGET_PLANNED,
  SWITCH_TITLE,
  switchConfirmText,
  switchPreviewText,
} from '@/features/implementation/implementationTexts';
import { type SwitchPreview, switchPreview } from '@/features/implementation/stationProvider';
import { useEndpointList } from '@/features/remote/useOperatingMode';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointModel } from '@/lib/bindings/EndpointModel';
import type { ImplementationView } from '@/lib/bindings/ImplementationView';
import type { ModelId } from '@/lib/bindings/ModelId';
import type { PhaseView } from '@/lib/bindings/PhaseView';
import type { ProviderTarget } from '@/lib/bindings/ProviderTarget';
import { commandErrorText } from '@/lib/errors';
import { switchProvider } from '@/lib/implementation';
import { MODEL_OPTIONS } from '@/lib/labels';
import { offeredEndpoints, offeredModels } from '@/lib/provider';
import './SwitchProviderDialog.css';

const PLANNED = 'planned';
const CLAUDE_PREFIX = 'claude:';
const ENDPOINT_PREFIX = 'endpoint:';

/** Die Wahl des Ziels als Wert eines Menüs: `planned`, `claude:<Modell>` oder `endpoint:<Endpunkt-ID>|<Modell>`. */
function targetOf(value: string): ProviderTarget {
  if (value.startsWith(CLAUDE_PREFIX)) {
    return { kind: 'claude', model: value.slice(CLAUDE_PREFIX.length) as ModelId };
  }
  if (value.startsWith(ENDPOINT_PREFIX)) {
    const rest: string = value.slice(ENDPOINT_PREFIX.length);
    const bar: number = rest.indexOf('|');
    return {
      kind: 'endpoint',
      endpoint: { endpointId: rest.slice(0, bar), model: rest.slice(bar + 1) },
    };
  }
  return { kind: 'planned' };
}

interface SwitchProviderDialogProps {
  implementation: ImplementationView;
  /** Gesperrt, solange ein anderes Gerät das Vorhaben steuert oder der Host fehlt. */
  isLocked: boolean;
}

/** „⇄ Anbieter umstellen …“ im Kopf der Umsetzung (ADR 083, A7) mit seinem Dialog: Umfang (ganze Umsetzung
 *  oder eine Lane), Ziel (Claude-Modell, Endpunkt-Modell, „wie geplant“) und die Vorschau, wer umgestellt
 *  wird und wer bleibt. */
export function SwitchProviderDialog({
  implementation,
  isLocked,
}: SwitchProviderDialogProps): ReactElement {
  const titleId: string = useId();
  const endpoints: Endpoint[] = offeredEndpoints(useEndpointList());
  const [isOpen, setIsOpen] = useState<boolean>(false);
  const [isLane, setIsLane] = useState<boolean>(false);
  const [lane, setLane] = useState<string>(implementation.phases[0]?.key ?? '');
  const [target, setTarget] = useState<string>(PLANNED);
  const [isBusy, setIsBusy] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);
  const preview: SwitchPreview = switchPreview(implementation, isLane ? lane : null);

  function close(): void {
    setIsOpen(false);
    setError(null);
  }

  function confirm(): void {
    setIsBusy(true);
    setError(null);
    switchProvider(implementation.id, { lane: isLane ? lane : null, target: targetOf(target) })
      .then(close)
      .catch((reason: unknown) => {
        console.error('Anbieter nicht umgestellt', reason);
        setError(`${SWITCH_NOT_DONE} ${commandErrorText(reason)}`);
      })
      .finally(() => {
        setIsBusy(false);
      });
  }

  return (
    <>
      <button
        type="button"
        className="session-header__background"
        title={SWITCH_TITLE}
        aria-label={SWITCH_BUTTON}
        disabled={isLocked}
        onClick={(): void => {
          setIsOpen(true);
        }}
      >
        {SWITCH_BUTTON}
      </button>
      {isOpen && (
        <Dialog labelledBy={titleId} className="switch-provider" onClose={close}>
          <div className="switch-provider__header">
            <h3 id={titleId} className="switch-provider__title">
              {SWITCH_HEADING}
            </h3>
          </div>
          <div className="switch-provider__body">
            <div className="switch-provider__field" role="group" aria-label={SWITCH_SCOPE_LABEL}>
              {SWITCH_SCOPE_LABEL}
              <div className="switch-provider__scope">
                <label>
                  <input
                    type="radio"
                    name={`${titleId}-scope`}
                    checked={!isLane}
                    onChange={(): void => {
                      setIsLane(false);
                    }}
                  />{' '}
                  {SWITCH_SCOPE_ALL}
                </label>
                <label>
                  <input
                    type="radio"
                    name={`${titleId}-scope`}
                    checked={isLane}
                    onChange={(): void => {
                      setIsLane(true);
                    }}
                  />{' '}
                  {SWITCH_SCOPE_LANE}
                </label>
              </div>
              {isLane && (
                <select
                  className="switch-provider__select"
                  aria-label={SWITCH_LANE_LABEL}
                  value={lane}
                  onChange={(event): void => {
                    setLane(event.target.value);
                  }}
                >
                  {implementation.phases.map((phase: PhaseView) => (
                    <option key={phase.id} value={phase.key}>
                      {`${phase.key} · ${phase.title}`}
                    </option>
                  ))}
                </select>
              )}
            </div>
            <label className="switch-provider__field">
              {SWITCH_TARGET_LABEL}
              <select
                className="switch-provider__select"
                value={target}
                onChange={(event): void => {
                  setTarget(event.target.value);
                }}
              >
                <option value={PLANNED}>{SWITCH_TARGET_PLANNED}</option>
                <optgroup label="Claude">
                  {MODEL_OPTIONS.map((option) => (
                    <option key={option.id} value={`${CLAUDE_PREFIX}${option.id}`}>
                      {option.name}
                    </option>
                  ))}
                </optgroup>
                {endpoints.map((endpoint: Endpoint) => (
                  <optgroup key={endpoint.id} label={endpoint.name}>
                    {offeredModels(endpoint).map((model: EndpointModel) => (
                      <option key={model.id} value={`${ENDPOINT_PREFIX}${endpoint.id}|${model.id}`}>
                        {model.id}
                      </option>
                    ))}
                  </optgroup>
                ))}
              </select>
            </label>
            <p className="switch-provider__hint">{SWITCH_TARGET_HINT}</p>
            {switchPreviewText(preview.switching, preview.kept).map((line: string) => (
              <p key={line} className="switch-provider__preview">
                {line}
              </p>
            ))}
            {error !== null && (
              <p className="switch-provider__error" role="alert">
                {error}
              </p>
            )}
          </div>
          <div className="switch-provider__footer">
            <button
              type="button"
              className="settings-view__button"
              title={SWITCH_CANCEL_TITLE}
              aria-label={SWITCH_CANCEL}
              onClick={close}
            >
              {SWITCH_CANCEL}
            </button>
            <button
              type="button"
              className="settings-view__button switch-provider__confirm"
              title={SWITCH_CONFIRM_TITLE}
              aria-label={switchConfirmText(preview.switching.length)}
              disabled={isBusy || preview.switching.length === 0}
              onClick={confirm}
            >
              {switchConfirmText(preview.switching.length)}
            </button>
          </div>
        </Dialog>
      )}
    </>
  );
}
