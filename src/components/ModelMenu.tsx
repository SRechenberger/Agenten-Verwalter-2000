import type { ReactElement } from 'react';
import { EffortDots } from '@/components/EffortDots';
import type { ModelOption } from '@/lib/labels';
import { Popover } from '@/components/Popover';
import { ProviderMark } from '@/components/ProviderMark';
import { SnowflakeIcon } from '@/components/SnowflakeIcon';
import { endpointDetail, kindLabel } from '@/features/endpoints/endpointTexts';
import type { Effort } from '@/lib/bindings/Effort';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointChoice } from '@/lib/bindings/EndpointChoice';
import type { EndpointModel } from '@/lib/bindings/EndpointModel';
import type { OperatingMode } from '@/lib/bindings/OperatingMode';
import { offeredModels } from '@/lib/provider';
import './ModelMenu.css';

const MODEL_MENU_WIDTH = 340;
const WARNING_ICON_SIZE = 14;

/** Kasten über der Fußzeile: `lead` fett, dahinter `text`. */
export interface ModelMenuWarning {
  lead: string;
  text: string;
}

/** Zeile „Denkaufwand“ unter den Modellen; `efforts` sind die Stufen, die das Modell kennt. */
export interface ModelMenuEffort {
  value: Effort;
  onChange: (effort: Effort) => void;
  efforts?: readonly Effort[] | undefined;
}

/** Endpunkt-Modelle unter den Modellen (ADR 083, A1): je Endpunkt eine Gruppe mit seinen angebotenen
 *  Modellen (A8). Leer, steht das Menü wie ohne Endpunkte da (A13). */
export interface ModelMenuEndpoints {
  /** Die Endpunkte, die das Menü anbietet; der Aufrufer filtert (etwa nur der eigene einer Session). */
  endpoints: readonly Endpoint[];
  /** Die gewählte Wahl; gesetzt, ist kein Modell aus `options` markiert. */
  value: EndpointChoice | null;
  onChange: (choice: EndpointChoice) => void;
  /** Anbieter der Modelle aus `options`, als Kopf ihrer Gruppe; fehlt er, steht kein Kopf darüber. */
  mainProvider?: OperatingMode | undefined;
}

interface ModelMenuProps<Id extends string> {
  options: readonly ModelOption<Id>[];
  value: Id;
  onChange: (model: Id) => void;
  onClose: () => void;
  placement: 'above' | 'below';
  note: string;
  title?: string;
  /** Steht statt der Zeilen, wenn `options` leer ist (Codex nicht erreichbar, Liste lädt noch). */
  emptyText?: string;
  /** Warnt vor den Folgen eines Wechsels (Prompt-Cache); fehlt sie, steht kein Kasten da. */
  warning?: ModelMenuWarning | undefined;
  /** Ein Klick ändert den Denkaufwand und lässt das Menü offen; fehlt das Feld, steht keine Zeile da (Einstellungen). */
  effort?: ModelMenuEffort | undefined;
  endpoints?: ModelMenuEndpoints | undefined;
  /** Wie bei `Popover`: das Menü hängt am `body`, damit ein scrollender Vorfahre (Dialog) es nicht abschneidet. */
  detached?: boolean;
  /** Klasse für die Hülle des Menüs, etwa um ein losgelöstes Menü über einen Dialog zu heben. */
  className?: string;
}

export function ModelMenu<Id extends string>({
  options,
  value,
  onChange,
  onClose,
  placement,
  note,
  title = 'Modell für diese Session',
  emptyText = 'Keine Modelle verfügbar.',
  warning,
  effort,
  endpoints,
  detached = false,
  className = '',
}: ModelMenuProps<Id>): ReactElement {
  // Ohne Endpunkt-Modelle steht das Menü da wie vor den Endpunkten (A13).
  const groups: ModelMenuEndpoints | null =
    endpoints !== undefined && endpoints.endpoints.length > 0 ? endpoints : null;
  const endpointValue: EndpointChoice | null = endpoints?.value ?? null;

  function renderEndpoint(endpoint: Endpoint): ReactElement {
    return (
      <div key={endpoint.id} role="group" aria-label={endpoint.name}>
        <div className="model-menu__group">
          <ProviderMark
            provider="endpoint"
            name={endpoint.name}
            detail={endpointDetail(endpoint)}
          />
          <span className="model-menu__kind">{kindLabel(endpoint.kind)}</span>
        </div>
        {offeredModels(endpoint).map((model: EndpointModel) => {
          const isChecked: boolean =
            endpointValue !== null &&
            endpointValue.endpointId === endpoint.id &&
            endpointValue.model === model.id;
          return (
            <button
              key={model.id}
              type="button"
              role="menuitemradio"
              aria-checked={isChecked}
              className={`model-menu__item${isChecked ? ' model-menu__item--checked' : ''}`}
              onClick={(): void => {
                groups?.onChange({ endpointId: endpoint.id, model: model.id });
              }}
            >
              <span className="model-menu__text">
                <span className="model-menu__name">{model.id}</span>
                <span className="model-menu__hint">
                  Kontext {Math.round(model.contextWindow / 1024)}k
                </span>
              </span>
              {isChecked && <CheckMark />}
            </button>
          );
        })}
      </div>
    );
  }

  return (
    <Popover
      label="Modell"
      placement={placement}
      align="start"
      width={MODEL_MENU_WIDTH}
      onClose={onClose}
      detached={detached}
      className={className}
    >
      <div className="model-menu__head">{title}</div>
      {options.length === 0 && groups === null && (
        <div className="model-menu__empty">{emptyText}</div>
      )}
      {groups?.mainProvider !== undefined && options.length > 0 && (
        <div className="model-menu__group">
          <ProviderMark
            provider={groups.mainProvider}
            name={groups.mainProvider === 'codex' ? 'Codex' : 'Claude'}
          />
        </div>
      )}
      {options.map((option: ModelOption<Id>) => {
        const isChecked: boolean = endpointValue === null && option.id === value;
        return (
          <button
            key={option.id}
            type="button"
            role="menuitemradio"
            aria-checked={isChecked}
            className={`model-menu__item${isChecked ? ' model-menu__item--checked' : ''}`}
            onClick={(): void => {
              onChange(option.id);
            }}
          >
            <span className="model-menu__text">
              <span className="model-menu__name">{option.name}</span>
              <span className="model-menu__hint">{option.hint}</span>
            </span>
            {isChecked && <CheckMark />}
          </button>
        );
      })}
      {groups?.endpoints.map(renderEndpoint)}
      {warning !== undefined && (
        <div className="model-menu__warning" role="note">
          <span className="model-menu__warning-icon">
            <SnowflakeIcon size={WARNING_ICON_SIZE} />
          </span>
          <span>
            <strong>{warning.lead}</strong> {warning.text}
          </span>
        </div>
      )}
      {effort !== undefined && (
        <div className="model-menu__effort">
          <EffortDots value={effort.value} onChange={effort.onChange} efforts={effort.efforts} />
        </div>
      )}
      <div className="model-menu__foot">{note}</div>
    </Popover>
  );
}

function CheckMark(): ReactElement {
  return (
    <svg width="14" height="14" viewBox="0 0 12 12" aria-hidden="true">
      <path
        d="M2.4 6.3 4.9 8.7 9.6 3.4"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}
