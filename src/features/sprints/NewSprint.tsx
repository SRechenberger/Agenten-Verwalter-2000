import { useRef, useState } from 'react';
import type { ChangeEvent, KeyboardEvent, ReactElement, SubmitEvent } from 'react';
import { Dialog } from '@/components/Dialog';
import { ModelMenu } from '@/components/ModelMenu';
import { parseTemplate, renderTemplate } from '@/features/prompttemplates/mustache';
import type { Parsed, TemplateField } from '@/features/prompttemplates/mustache';
import {
  CANCEL_LABEL,
  PICK_TITLE,
  REPLACE_LABEL,
  REPLACE_TITLE,
  replaceText,
} from '@/features/prompttemplates/promptTemplateTexts';
import type { TemplateValues } from '@/features/prompttemplates/TemplateFields';
import { TemplateForm } from '@/features/prompttemplates/TemplateForm';
import { TemplateMenu } from '@/features/prompttemplates/TemplateMenu';
import { usePromptTemplates } from '@/features/prompttemplates/usePromptTemplates';
import {
  DEFAULT_HAND_STATIONS,
  HAND_STATIONS_LABEL,
  HAND_STATIONS_NOTE,
  HAND_STATIONS_OPTIONS,
  PARALLEL_NOTE,
  PERIOD_NOTE,
  START_NOTE,
  parallelFromText,
} from '@/features/sprints/sprintTexts';
import type { Effort } from '@/lib/bindings/Effort';
import type { HandStations } from '@/lib/bindings/HandStations';
import type { ModelId } from '@/lib/bindings/ModelId';
import type { PromptTemplate } from '@/lib/bindings/PromptTemplate';
import type { SprintCreated } from '@/lib/bindings/SprintCreated';
import { commandErrorText, isCommandError } from '@/lib/errors';
import { effortLabel, MODEL_OPTIONS, modelName } from '@/lib/labels';
import { createSprint } from '@/lib/sprints';
import { useSessionsStore } from '@/stores/sessions';
import { useSettingsStore } from '@/stores/settings';
import '@/features/sessions/NewSession.css';
import './NewSprint.css';

const MODEL_NOTE =
  'Gilt für den Sprint-Master. Er liest den Auftrag und legt die Sprint-Stationen an. Später im Chat änderbar.';
const REPLACE_TITLE_ID = 'new-sprint-replace-title';

interface OpenForm {
  template: PromptTemplate;
  fields: TemplateField[];
  values: TemplateValues;
  before: string;
  key: number;
}

interface NewSprintProps {
  onCreated: (created: SprintCreated) => void;
  onCancel: () => void;
}

/** Die Seite „Neuer Sprint“ (Entwurf 2, ADR 084): Name, Ziel, Zeitraum, „Parallel max.“ und der Auftrag an den
 *  Planer, der Sprint-Master wird. Gestartet wird der Sprint erst in der Ansicht mit „▶ Sprint starten“. */
export function NewSprint({ onCreated, onCancel }: NewSprintProps): ReactElement {
  const [title, setTitle] = useState<string>('');
  const [goal, setGoal] = useState<string>('');
  const [startsOn, setStartsOn] = useState<string>('');
  const [endsOn, setEndsOn] = useState<string>('');
  const [parallelText, setParallelText] = useState<string>('');
  const [handStations, setHandStations] = useState<HandStations>(DEFAULT_HAND_STATIONS);
  const [text, setText] = useState<string>('');
  const [model, setModel] = useState<ModelId>(
    () => useSettingsStore.getState().settings?.defaultModel ?? 'sonnet',
  );
  const [effort, setEffort] = useState<Effort>(
    () => useSettingsStore.getState().settings?.defaultEffort ?? 'high',
  );
  const [isModelOpen, setIsModelOpen] = useState<boolean>(false);
  const [isTemplateOpen, setIsTemplateOpen] = useState<boolean>(false);
  const [form, setForm] = useState<OpenForm | null>(null);
  const [templateText, setTemplateText] = useState<string | null>(null);
  const [pendingTemplate, setPendingTemplate] = useState<PromptTemplate | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [isStarting, setIsStarting] = useState<boolean>(false);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const templateButtonRef = useRef<HTMLButtonElement>(null);
  const { promptTemplates } = usePromptTemplates();

  const parallel = parallelFromText(parallelText);
  const isPeriodWrong: boolean = startsOn !== '' && endsOn !== '' && endsOn < startsOn;
  const canStart: boolean =
    title.trim() !== '' &&
    goal.trim() !== '' &&
    text.trim() !== '' &&
    !parallel.invalid &&
    !isPeriodWrong &&
    form === null &&
    !isStarting;
  const hasTemplates: boolean = promptTemplates !== null && promptTemplates.length > 0;

  function chooseTemplate(template: PromptTemplate): void {
    setIsTemplateOpen(false);
    if (text.trim() !== '' && text !== templateText) {
      setPendingTemplate(template);
      return;
    }
    applyTemplate(template);
  }

  function cancelReplace(): void {
    setPendingTemplate(null);
    templateButtonRef.current?.focus();
  }

  function applyTemplate(template: PromptTemplate): void {
    setPendingTemplate(null);
    const parsed: Parsed = parseTemplate(template.text, template.nameTemplate);
    if (!parsed.ok) {
      setErrorMessage(`Vorlage „${template.name}“ ist fehlerhaft: ${parsed.error.message}`);
      return;
    }
    const values: TemplateValues = {};
    const filled: string = renderTemplate(template.text, values);
    setForm({
      template,
      fields: parsed.fields,
      values,
      before: form?.before ?? text,
      key: (form?.key ?? 0) + 1,
    });
    setText(filled);
    setTemplateText(filled);
  }

  function changeField(name: string, value: string | boolean): void {
    if (form === null) {
      return;
    }
    const values: TemplateValues = { ...form.values, [name]: value };
    setForm({ ...form, values });
    setText(renderTemplate(form.template.text, values));
  }

  function discardForm(): void {
    if (form !== null) {
      setText(form.before);
    }
    setForm(null);
    setTemplateText(null);
    inputRef.current?.focus();
  }

  function start(): void {
    if (!canStart) {
      return;
    }
    setIsStarting(true);
    setErrorMessage(null);
    createSprint({
      title: title.trim(),
      goal: goal.trim(),
      startsOn: startsOn === '' ? null : startsOn,
      endsOn: endsOn === '' ? null : endsOn,
      parallelMax: parallel.value,
      handStations,
      task: text.trim(),
      model,
      effort,
    })
      .then(onCreated)
      .catch((reason: unknown) => {
        setErrorMessage(describeStartError(reason));
        setIsStarting(false);
      });
  }

  function handleSubmit(event: SubmitEvent<HTMLFormElement>): void {
    event.preventDefault();
    start();
  }

  function handleTextKeyDown(event: KeyboardEvent<HTMLTextAreaElement>): void {
    if (event.key === 'Enter' && event.ctrlKey) {
      event.preventDefault();
      start();
    }
  }

  const modelText = `Claude · ${modelName(model)}`;

  return (
    <div className="new-session new-sprint">
      <header className="new-session__header">
        <h1 className="new-session__title">Neuer Sprint</h1>
      </header>
      <form className="new-session__form" onSubmit={handleSubmit}>
        <section className="new-session__section">
          <div className="new-session__heading">
            <span className="new-session__step">1</span>
            Sprint
          </div>
          <label className="new-sprint__field">
            <span className="new-sprint__label">Name</span>
            <input
              className="new-sprint__input"
              type="text"
              autoFocus
              placeholder="z. B. Release 0.81.0"
              value={title}
              onChange={(event: ChangeEvent<HTMLInputElement>): void => {
                setTitle(event.target.value);
              }}
            />
          </label>
          <label className="new-sprint__field">
            <span className="new-sprint__label">Sprint-Ziel</span>
            <input
              className="new-sprint__input"
              type="text"
              placeholder="Ein Satz, z. B. Endpunkte und Sprint ausgeliefert, Release-PR offen"
              value={goal}
              onChange={(event: ChangeEvent<HTMLInputElement>): void => {
                setGoal(event.target.value);
              }}
            />
            <span className="new-session__note">
              Den Satz bekommen der Sprint-Master und jede erste Nachricht der Vorhaben-Master.
            </span>
          </label>
          <div className="new-sprint__row">
            <label className="new-sprint__field">
              <span className="new-sprint__label">Beginn</span>
              <input
                className="new-sprint__input new-sprint__input--date"
                type="date"
                value={startsOn}
                onChange={(event: ChangeEvent<HTMLInputElement>): void => {
                  setStartsOn(event.target.value);
                }}
              />
            </label>
            <label className="new-sprint__field">
              <span className="new-sprint__label">Ende</span>
              <input
                className="new-sprint__input new-sprint__input--date"
                type="date"
                value={endsOn}
                min={startsOn === '' ? undefined : startsOn}
                onChange={(event: ChangeEvent<HTMLInputElement>): void => {
                  setEndsOn(event.target.value);
                }}
              />
            </label>
            <label className="new-sprint__field">
              <span className="new-sprint__label">Parallel max.</span>
              <input
                className="new-sprint__input new-sprint__input--number"
                type="text"
                inputMode="numeric"
                placeholder="unbegrenzt"
                aria-invalid={parallel.invalid}
                value={parallelText}
                onChange={(event: ChangeEvent<HTMLInputElement>): void => {
                  setParallelText(event.target.value);
                }}
              />
            </label>
            <label className="new-sprint__field">
              <span className="new-sprint__label">{HAND_STATIONS_LABEL}</span>
              <select
                className="new-sprint__input"
                value={handStations}
                onChange={(event: ChangeEvent<HTMLSelectElement>): void => {
                  setHandStations(event.target.value === 'confirm' ? 'confirm' : 'forward');
                }}
              >
                {HAND_STATIONS_OPTIONS.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </label>
          </div>
          <p className="new-session__note">{PERIOD_NOTE}</p>
          <p className="new-session__note">{PARALLEL_NOTE}</p>
          <p className="new-session__note">{HAND_STATIONS_NOTE}</p>
          {isPeriodWrong && (
            <p className="new-session__note" role="alert">
              Das Ende liegt vor dem Beginn.
            </p>
          )}
        </section>
        <section className="new-session__section">
          <label className="new-session__heading" htmlFor="new-sprint-task">
            <span className="new-session__step">2</span>
            Auftrag an den Planer
          </label>
          {form !== null && (
            <TemplateForm
              key={form.key}
              templateName={form.template.name}
              fields={form.fields}
              values={form.values}
              onChange={changeField}
              onConfirm={(): void => {
                setForm(null);
                inputRef.current?.focus();
              }}
              onDiscard={discardForm}
            />
          )}
          <div className="new-session__box">
            <div className="new-session__input-row">
              <textarea
                id="new-sprint-task"
                ref={inputRef}
                className="new-session__task"
                rows={4}
                readOnly={form !== null}
                placeholder="z. B. Plane Epic #307 als Sprint: je Story ein Vorhaben …"
                value={text}
                onChange={(event: ChangeEvent<HTMLTextAreaElement>): void => {
                  setText(event.target.value);
                }}
                onKeyDown={handleTextKeyDown}
              />
            </div>
            {hasTemplates && promptTemplates !== null && (
              <div className="new-session__bar">
                <div className="new-session__anchor">
                  <button
                    ref={templateButtonRef}
                    type="button"
                    className="new-session__icon-button new-session__template-button"
                    aria-haspopup="dialog"
                    aria-expanded={isTemplateOpen}
                    aria-label={PICK_TITLE}
                    title={PICK_TITLE}
                    disabled={isStarting}
                    onClick={(): void => {
                      setIsTemplateOpen(!isTemplateOpen);
                    }}
                  >
                    ▤
                  </button>
                  {isTemplateOpen && (
                    <TemplateMenu
                      promptTemplates={promptTemplates}
                      onPick={chooseTemplate}
                      onOpenSettings={(): void => {
                        setIsTemplateOpen(false);
                        useSessionsStore.getState().openSettings();
                      }}
                      onClose={(): void => {
                        setIsTemplateOpen(false);
                      }}
                    />
                  )}
                </div>
              </div>
            )}
          </div>
          <p className="new-session__note">{START_NOTE}</p>
        </section>
        <section className="new-session__section">
          <div className="new-session__heading">
            <span className="new-session__step">3</span>
            Agent
          </div>
          <div className="new-session__pickers">
            <div className="new-session__anchor">
              <button
                type="button"
                className="new-session__model"
                aria-haspopup="dialog"
                aria-expanded={isModelOpen}
                aria-label={`Modell: ${modelText}, Denkaufwand ${effortLabel(effort)}`}
                onClick={(): void => {
                  setIsModelOpen(!isModelOpen);
                }}
              >
                {modelText} <span className="new-session__effort">{effortLabel(effort)}</span>
              </button>
              {isModelOpen && (
                <ModelMenu
                  options={MODEL_OPTIONS}
                  value={model}
                  onChange={setModel}
                  onClose={(): void => {
                    setIsModelOpen(false);
                  }}
                  placement="below"
                  note={MODEL_NOTE}
                  effort={{ value: effort, onChange: setEffort }}
                />
              )}
            </div>
          </div>
        </section>
        <div className="new-session__footer">
          <button type="submit" className="new-session__start" disabled={!canStart}>
            Sprint planen
          </button>
          <button type="button" className="new-session__cancel" onClick={onCancel}>
            Abbrechen
          </button>
          <span className="new-session__summary">
            {isStarting ? 'Sprint wird angelegt …' : `${modelText} · ${effortLabel(effort)}`}
          </span>
        </div>
        {errorMessage !== null && (
          <p className="new-session__error" role="alert">
            {errorMessage}
          </p>
        )}
      </form>
      {pendingTemplate !== null && (
        <Dialog
          labelledBy={REPLACE_TITLE_ID}
          className="new-session__replace"
          onClose={cancelReplace}
        >
          <h3 id={REPLACE_TITLE_ID} className="new-session__replace-title">
            {REPLACE_TITLE}
          </h3>
          <p className="new-session__replace-text">{replaceText(pendingTemplate.name)}</p>
          <div className="new-session__replace-actions">
            <button type="button" className="new-session__cancel" onClick={cancelReplace}>
              {CANCEL_LABEL}
            </button>
            <button
              type="button"
              className="new-session__start"
              onClick={(): void => {
                applyTemplate(pendingTemplate);
              }}
            >
              {REPLACE_LABEL}
            </button>
          </div>
        </Dialog>
      )}
    </div>
  );
}

function describeStartError(reason: unknown): string {
  if (isCommandError(reason) && reason.kind === 'claudeNotFound') {
    return 'Claude-Kommandozeile nicht gefunden. Installiere Claude Code oder setze VERWALTER_CLAUDE_PATH auf den Pfad zu claude.exe.';
  }
  return `Sprint konnte nicht angelegt werden: ${commandErrorText(reason)}`;
}
