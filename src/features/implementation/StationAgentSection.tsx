import { useState } from 'react';
import type { ReactElement } from 'react';
import { CardSection } from '@/features/implementation/CardSection';
import { isBegun, type StationRef } from '@/features/implementation/implementationOrder';
import {
  ADDITION_LABEL,
  ADDITION_PLACEHOLDER,
  EFFORT_ENDPOINT_TITLE,
  EFFORT_LABEL,
  EMPTY_SYSTEM_PROMPT,
  ENDPOINT_MODEL_HINT,
  ENDPOINT_MODEL_LABEL,
  ENDPOINT_MODEL_NONE,
  MODEL_LABEL,
  NO_SYSTEM_PROMPT,
  NO_TYPE_LABEL,
  NOT_SAVED,
  overLimitReason,
  runsOnEndpointText,
  runsWithText,
  SECTION_AGENT,
  SECTION_WORKER,
  shortEffort,
  shortModel,
  SKILL_LABEL,
  SKILL_PLACEHOLDER,
  standardOption,
  SYSTEM_PROMPT_HINT,
  SYSTEM_PROMPT_LABEL,
  TYPE_LABEL,
  WORKER_AGENT,
  WORKER_FIXED_TITLE,
  WORKER_HINT_USER,
  WORKER_LABEL,
  WORKER_USER,
} from '@/features/implementation/implementationTexts';
import { LimitCounter } from '@/features/implementation/LimitCounter';
import { SegmentGroup, type SegmentOption } from '@/features/implementation/SegmentGroup';
import {
  cardAgentFacts,
  draftValue,
  isClaude,
  typeForStage,
  typeNamed,
  typeOfStation,
  type AgentValue,
  type CardAgentFacts,
} from '@/features/implementation/stationAgent';
import {
  choiceLabel,
  stationEndpointOf,
  typeEndpointLabel,
} from '@/features/implementation/stationProvider';
import { useEndpointList } from '@/features/remote/useOperatingMode';
import { MAX_STATION_PROMPT_CHARS, stationPromptLength } from '@/lib/agentTypes';
import type { AgentType } from '@/lib/bindings/AgentType';
import type { Effort } from '@/lib/bindings/Effort';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointChoice } from '@/lib/bindings/EndpointChoice';
import type { EndpointModel } from '@/lib/bindings/EndpointModel';
import type { ModelId } from '@/lib/bindings/ModelId';
import type { OperatingMode } from '@/lib/bindings/OperatingMode';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { StationSettings } from '@/lib/bindings/StationSettings';
import type { StationView } from '@/lib/bindings/StationView';
import { setStationAgent } from '@/lib/implementation';
import { EFFORT_OPTIONS, MODEL_OPTIONS } from '@/lib/labels';
import { isSettled } from '@/features/implementation/stationLive';
import { offeredEndpoints, offeredModels } from '@/lib/provider';
import { useActionError } from '@/lib/useActionError';

interface AdditionFieldProps {
  initial: string;
  disabled: boolean;
  onSave: (prompt: string) => void;
}

/** Der Zusatztext: Er schneidet nichts ab, der Zähler zeigt die Grenze, und über ihr wird nicht gespeichert. */
function AdditionField({ initial, disabled, onSave }: AdditionFieldProps): ReactElement {
  const [draft, setDraft] = useState<string>(initial);
  const length: number = stationPromptLength(draft);
  const isOver: boolean = length > MAX_STATION_PROMPT_CHARS;
  return (
    <>
      <textarea
        className="station-card__textarea"
        rows={2}
        aria-label={ADDITION_LABEL}
        placeholder={ADDITION_PLACEHOLDER}
        title={isOver ? overLimitReason(ADDITION_LABEL, MAX_STATION_PROMPT_CHARS) : undefined}
        value={draft}
        disabled={disabled}
        onChange={(event): void => {
          setDraft(event.target.value);
        }}
        onBlur={(): void => {
          if (draft !== initial && !isOver) {
            onSave(draft);
          }
        }}
      />
      <LimitCounter
        length={length}
        max={MAX_STATION_PROMPT_CHARS}
        reason={overLimitReason(ADDITION_LABEL, MAX_STATION_PROMPT_CHARS)}
      />
    </>
  );
}

interface StationAgentSectionProps {
  implementationId: string;
  stationRef: StationRef;
  /** Die Typen aus den Einstellungen; `null`, solange die Liste lädt. */
  agentTypes: readonly AgentType[] | null;
  operatingMode: OperatingMode;
  session: SessionSummary | null;
  ruleSession: SessionSummary | null;
  isOpen: boolean;
  onToggle: () => void;
  isLocked: boolean;
}

const MODEL_CHOICES: readonly SegmentOption<ModelId | null>[] = MODEL_OPTIONS.map(
  (option: { id: ModelId }): SegmentOption<ModelId | null> => ({
    id: option.id,
    label: shortModel(option.id),
  }),
);
const EFFORT_CHOICES: readonly SegmentOption<Effort | null>[] = EFFORT_OPTIONS.map(
  (option: { id: Effort; label: string }): SegmentOption<Effort | null> => ({
    id: option.id,
    label: option.label,
  }),
);

/** Die fünf Einstellungen der Station, wie der Core sie hält; leer heißt „wie der Typ“. */
function settingsOf(station: StationView): StationSettings {
  return {
    agent: station.agent,
    model: station.model,
    endpoint: station.endpoint,
    effort: station.effort,
    prompt: station.prompt,
    skill: station.skill,
  };
}

/** Die Wahl des Endpunkt-Modells als Wert des Menüs: `<Endpunkt-ID>|<Modell>`, leer ohne Wahl. */
function choiceValue(choice: EndpointChoice | null): string {
  return choice === null ? '' : `${choice.endpointId}|${choice.model}`;
}

function emptyAsNull(text: string): string | null {
  return text.trim() === '' ? null : text;
}

/** „Agent“ der Kartei: Bearbeiter, Typ, Modell, Denkaufwand (je mit „Standard: …“), womit die Station
 *  läuft, Skill, System-Prompt des Typs und der Zusatz. Bis zum Start änderbar (`implementation_set_station_agent`,
 *  immer der ganze Satz); danach zeigt der Abschnitt, womit die Station lief. */
export function StationAgentSection({
  implementationId,
  stationRef,
  agentTypes,
  operatingMode,
  session,
  ruleSession,
  isOpen,
  onToggle,
  isLocked,
}: StationAgentSectionProps): ReactElement {
  const { station } = stationRef;
  // Eine Ablehnung (etwa S1, Taiga 266) steht in der Kartei, nicht in der Leiste der Umsetzung.
  const { error, run } = useActionError(station.id);
  const types: readonly AgentType[] = agentTypes ?? [];
  const isWaiting: boolean = !isBegun(station);
  const isEditable: boolean = isWaiting && !isLocked;
  const type: AgentType | null = typeOfStation(types, station);
  const facts: CardAgentFacts = cardAgentFacts(station, operatingMode, session, ruleSession);
  const endpointList: Endpoint[] = useEndpointList();
  const offered: Endpoint[] = offeredEndpoints(endpointList);
  // Vor dem Start das aufgelöste Endpunkt-Modell der Station, danach das der Session.
  const runningEndpoint: EndpointChoice | null = stationEndpointOf(station, session);
  // Kommt das Endpunkt-Modell vom Typ, ist „Standard“ die gedrückte Wahl und nennt den Endpunkt.
  const typeEndpoint: string | null = typeEndpointLabel(station, endpointList);
  const hasEndpoints: boolean = offered.length > 0 || runningEndpoint !== null;

  if (station.byUser) {
    return (
      <CardSection title={SECTION_WORKER} summary={WORKER_USER} isOpen={isOpen} onToggle={onToggle}>
        <div className="station-card__line">
          <span className="station-card__label">{WORKER_LABEL}</span>
          <SegmentGroup<boolean>
            label={WORKER_LABEL}
            options={[
              { id: false, label: WORKER_AGENT },
              { id: true, label: WORKER_USER },
            ]}
            value
            disabled
            onChange={(): void => undefined}
          />
        </div>
        <p className="station-card__hint">{WORKER_HINT_USER}</p>
      </CardSection>
    );
  }

  function save(patch: Partial<StationSettings>): void {
    const next: StationSettings = { ...settingsOf(station), ...patch };
    run(
      () =>
        setStationAgent(implementationId, station.id, {
          ...next,
          prompt: next.prompt === null ? null : emptyAsNull(next.prompt),
          skill: next.skill === null ? null : emptyAsNull(next.skill.trim()),
        }),
      NOT_SAVED,
    );
  }

  const byStage: AgentType | null = typeForStage(types, station.stage);
  const chosen: AgentType | null =
    station.agent === null ? byStage : typeNamed(types, station.agent);
  const baseModel: AgentValue<ModelId> | null = draftValue(
    null,
    chosen?.model ?? null,
    ruleSession?.model ?? null,
    isClaude(operatingMode),
  );
  const baseEffort: AgentValue<Effort> | null = draftValue(
    null,
    chosen?.effort ?? null,
    ruleSession?.effort ?? null,
    isClaude(operatingMode),
  );
  const typeOptions: SegmentOption<string | null>[] = [
    { id: null, label: standardOption(byStage?.name ?? NO_TYPE_LABEL) },
    ...types.map((agentType: AgentType) => ({ id: agentType.name, label: agentType.name })),
  ];
  // Ein Name, den es nicht mehr gibt (gelöschter Typ), bleibt als Wahl sichtbar.
  if (station.agent !== null && typeNamed(types, station.agent) === null) {
    typeOptions.push({ id: station.agent, label: station.agent });
  }
  const typeValue: string | null =
    station.agent === null ? null : (typeNamed(types, station.agent)?.name ?? station.agent);
  const summary: string = [
    type?.name ?? NO_TYPE_LABEL,
    runningEndpoint === null ? null : choiceLabel(endpointList, runningEndpoint),
    runningEndpoint !== null || facts.model === null ? null : shortModel(facts.model.value),
    runningEndpoint !== null || facts.effort === null ? null : shortEffort(facts.effort.value),
  ]
    .filter((part: string | null): part is string => part !== null)
    .join(' · ');
  let runState: 'next' | 'running' | 'done' = 'next';
  if (isSettled(station.state)) {
    runState = 'done';
  } else if (!isWaiting && facts.isStarted) {
    runState = 'running';
  }
  const systemPrompt: string =
    type === null
      ? NO_SYSTEM_PROMPT
      : type.prompt.trim() === ''
        ? EMPTY_SYSTEM_PROMPT
        : type.prompt;

  return (
    <CardSection title={SECTION_AGENT} summary={summary} isOpen={isOpen} onToggle={onToggle}>
      <div className="station-card__line" title={WORKER_FIXED_TITLE}>
        <span className="station-card__label">{WORKER_LABEL}</span>
        <SegmentGroup<boolean>
          label={WORKER_LABEL}
          options={[
            { id: false, label: WORKER_AGENT },
            { id: true, label: WORKER_USER },
          ]}
          value={false}
          disabled
          onChange={(): void => undefined}
        />
      </div>
      <div className="station-card__line">
        <span className="station-card__label">{TYPE_LABEL}</span>
        <SegmentGroup<string | null>
          label={TYPE_LABEL}
          options={typeOptions}
          value={typeValue}
          disabled={!isEditable}
          onChange={(agent: string | null): void => {
            save({ agent });
          }}
        />
      </div>
      <div className="station-card__line">
        <span className="station-card__label">{MODEL_LABEL}</span>
        <SegmentGroup<ModelId | null>
          label={MODEL_LABEL}
          options={[
            {
              id: null,
              label: standardOption(
                typeEndpoint ?? (baseModel === null ? null : shortModel(baseModel.value)),
              ),
            },
            ...MODEL_CHOICES,
          ]}
          value={
            runningEndpoint === null ? station.model : typeEndpoint === null ? undefined : null
          }
          disabled={!isEditable}
          onChange={(model: ModelId | null): void => {
            // Modell und Endpunkt-Modell sind ein Platz (ADR 083): Ein Claude-Modell ersetzt das andere.
            save({ model, endpoint: null });
          }}
        />
      </div>
      {hasEndpoints && (
        <div className="station-card__line">
          <span className="station-card__label">{ENDPOINT_MODEL_LABEL}</span>
          <select
            className="station-card__input"
            aria-label={ENDPOINT_MODEL_LABEL}
            title={ENDPOINT_MODEL_HINT}
            value={choiceValue(station.endpoint)}
            disabled={!isEditable}
            onChange={(event): void => {
              const [endpointId = '', ...rest] = event.target.value.split('|');
              save(
                event.target.value === ''
                  ? { endpoint: null }
                  : {
                      endpoint: { endpointId, model: rest.join('|') },
                      model: null,
                      effort: null,
                    },
              );
            }}
          >
            <option value="">{ENDPOINT_MODEL_NONE}</option>
            {offered.map((endpoint: Endpoint) => (
              <optgroup key={endpoint.id} label={endpoint.name}>
                {offeredModels(endpoint).map((model: EndpointModel) => (
                  <option key={model.id} value={`${endpoint.id}|${model.id}`}>
                    {model.id}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
        </div>
      )}
      <div className="station-card__line">
        <span className="station-card__label">{EFFORT_LABEL}</span>
        <SegmentGroup<Effort | null>
          label={EFFORT_LABEL}
          options={[
            {
              id: null,
              label: standardOption(baseEffort === null ? null : shortEffort(baseEffort.value)),
            },
            ...EFFORT_CHOICES,
          ]}
          value={runningEndpoint === null ? station.effort : undefined}
          disabled={!isEditable || station.endpoint !== null || runningEndpoint !== null}
          onChange={(effort: Effort | null): void => {
            save({ effort });
          }}
        />
      </div>
      {runningEndpoint !== null && <p className="station-card__hint">{EFFORT_ENDPOINT_TITLE}</p>}
      <p className="station-card__hint">
        {runningEndpoint === null
          ? runsWithText(facts.model, facts.effort, runState)
          : runsOnEndpointText(
              choiceLabel(endpointList, runningEndpoint),
              runState,
              station.sessionId !== null ? null : (station.agentEndpointFrom ?? 'station'),
            )}
      </p>
      <div className="station-card__line">
        <span className="station-card__label">{SKILL_LABEL}</span>
        <input
          key={station.skill ?? ''}
          type="text"
          className="station-card__input"
          maxLength={40}
          aria-label={SKILL_LABEL}
          placeholder={SKILL_PLACEHOLDER}
          defaultValue={station.skill ?? ''}
          disabled={!isEditable}
          onBlur={(event): void => {
            const value: string = event.target.value.trim();
            if (value !== (station.skill ?? '')) {
              save({ skill: value });
            }
          }}
        />
      </div>
      <span className="station-card__label">{SYSTEM_PROMPT_LABEL}</span>
      <div className="station-card__system">{systemPrompt}</div>
      <span className="station-card__label">{ADDITION_LABEL}</span>
      <AdditionField
        key={station.prompt ?? ''}
        initial={station.prompt ?? ''}
        disabled={!isEditable}
        onSave={(prompt: string): void => {
          save({ prompt });
        }}
      />
      {error !== null && (
        <p className="station-card__hint station-card__hint--over" role="alert">
          {error}
        </p>
      )}
      <p className="station-card__hint">{SYSTEM_PROMPT_HINT}</p>
    </CardSection>
  );
}
