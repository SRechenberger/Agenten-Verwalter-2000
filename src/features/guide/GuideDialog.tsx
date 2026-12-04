import { useCallback, useEffect, useId, useState } from 'react';
import type { ReactElement } from 'react';
import { Dialog } from '@/components/Dialog';
import { useSettingsUpdate } from '@/features/settings/useSettingsUpdate';
import { guideTopics } from '@/lib/guide';
import type { GuideTopicView } from '@/lib/bindings/GuideTopicView';
import { commandErrorText } from '@/lib/errors';
import { useAppUpdateStore } from '@/stores/appUpdate';
import './GuideDialog.css';

/** Der Kern hat in `guide_topics` diese Id; er steht in jedem Systemprompt. */
const CORE_ID = 'kern';
/** Grenze der Ergänzung (Core, `SettingsChange::GuideAddendum`). */
const MAX_ADDENDUM = 8000;

/** Zählt Zeichen wie der Core (`chars()` des getrimmten Texts), nicht UTF-16-Einheiten. */
function addendumLength(text: string): number {
  return Array.from(text.trim()).length;
}

interface TopicPaneProps {
  topic: GuideTopicView;
  version: string;
  onSaved: () => void;
}

function TopicPane({ topic, version, onSaved }: TopicPaneProps): ReactElement {
  const addendumId: string = useId();
  const stored: string = topic.addendum ?? '';
  const [draft, setDraft] = useState<string>(stored);
  const [isMerged, setIsMerged] = useState<boolean>(false);
  const { save, error } = useSettingsUpdate();
  const isCore: boolean = topic.id === CORE_ID;

  function store(text: string): void {
    save({ kind: 'guideAddendum', topic: topic.id, text })
      .then((isSaved: boolean) => {
        if (isSaved) {
          setDraft(text.trim());
          onSaved();
        }
      })
      .catch(() => undefined);
  }

  return (
    <div className="guide-dialog__pane">
      <div className="guide-dialog__head">
        <h4 className="guide-dialog__topic-title">{topic.title}</h4>
        <span className="guide-dialog__lock">{`🔒 mitgeliefert · ${version} · nur lesen`}</span>
      </div>
      {topic.tools.length > 0 && (
        <p className="guide-dialog__tools">
          {'Werkzeuge: '}
          {topic.tools.map((tool: string, index: number) => (
            <span key={tool}>
              {index > 0 && ', '}
              <code>{tool}</code>
            </span>
          ))}
        </p>
      )}
      <pre className="guide-dialog__text" tabIndex={0} aria-label={`Text von ${topic.title}`}>
        {topic.text}
      </pre>
      {isCore && (
        <p className="guide-dialog__warn" role="note">
          {`Eine Ergänzung zum Kern steht in jedem Systemprompt und kostet in jeder Session Kontext${
            stored === '' ? '' : ` (jetzt ${String(addendumLength(stored))} Zeichen)`
          }. Was nur zu einem Thema gehört, ergänzt du besser dort.`}
        </p>
      )}
      <label className="guide-dialog__label" htmlFor={addendumId}>
        Deine Ergänzung · wird angehängt, der mitgelieferte Text bleibt
        <span className="guide-dialog__counter">{`${String(addendumLength(draft))} / ${String(MAX_ADDENDUM)}`}</span>
      </label>
      <textarea
        id={addendumId}
        className="guide-dialog__textarea"
        rows={4}
        value={draft}
        placeholder="Eigene Regeln zu diesem Thema …"
        onChange={(event): void => {
          setDraft(event.target.value);
        }}
      />
      <div className="guide-dialog__actions">
        <button
          type="button"
          className="settings-view__button"
          title="Ergänzung speichern"
          aria-label="Ergänzung speichern"
          disabled={draft.trim() === stored || addendumLength(draft) > MAX_ADDENDUM}
          onClick={(): void => {
            store(draft);
          }}
        >
          Speichern
        </button>
        <button
          type="button"
          className="settings-view__button"
          title="Ergänzung zu diesem Thema entfernen"
          aria-label="Ergänzung entfernen"
          disabled={stored === ''}
          onClick={(): void => {
            store('');
          }}
        >
          Ergänzung entfernen
        </button>
        <label className="guide-dialog__check">
          <input
            type="checkbox"
            checked={isMerged}
            onChange={(event): void => {
              setIsMerged(event.target.checked);
            }}
          />
          So bekommt es der Agent
        </label>
      </div>
      {error !== null && (
        <p className="guide-dialog__error" role="alert">
          {error}
        </p>
      )}
      {isMerged && (
        <div className="guide-dialog__answer">
          <div className="guide-dialog__answer-head">
            {isCore ? (
              'Systemprompt · Teil 1 „Kern der Anleitung“'
            ) : (
              <>
                <b>verwalter_anleitung</b>
                {` thema: "${topic.id}"`}
              </>
            )}
          </div>
          <pre className="guide-dialog__text">{topic.answer}</pre>
        </div>
      )}
    </div>
  );
}

interface GuideDialogProps {
  onClose: () => void;
}

/** Die Anleitung für Agenten (ADR 092): links der Kern und die Themen, rechts der mitgelieferte Text nur lesbar,
 *  darunter die Ergänzung des Nutzers und „So bekommt es der Agent“. */
export function GuideDialog({ onClose }: GuideDialogProps): ReactElement {
  const titleId: string = useId();
  const version: string = useAppUpdateStore((state) => state.status?.installed) ?? '…';
  const [topics, setTopics] = useState<GuideTopicView[] | null>(null);
  const [selectedId, setSelectedId] = useState<string>(CORE_ID);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback((): void => {
    guideTopics()
      .then((loaded: GuideTopicView[]) => {
        setTopics(loaded);
        setError(null);
      })
      .catch((reason: unknown) => {
        console.error('Anleitung nicht ladbar', reason);
        setError(commandErrorText(reason));
      });
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const selected: GuideTopicView | undefined = topics?.find(
    (topic: GuideTopicView) => topic.id === selectedId,
  );

  return (
    <Dialog labelledBy={titleId} className="guide-dialog" onClose={onClose}>
      <div className="guide-dialog__top">
        <h3 id={titleId} className="guide-dialog__title">
          Anleitung für Agenten
        </h3>
        <button
          type="button"
          className="settings-view__button"
          title="Schließen"
          aria-label="Anleitung schließen"
          onClick={onClose}
        >
          Schließen
        </button>
      </div>
      {error !== null && (
        <p className="guide-dialog__error" role="alert">
          {error}
        </p>
      )}
      {topics === null ? (
        error === null && <p className="guide-dialog__loading">Lädt …</p>
      ) : (
        <div className="guide-dialog__split">
          <div className="guide-dialog__list" role="listbox" aria-label="Themen">
            {topics.map((topic: GuideTopicView) => (
              <button
                key={topic.id}
                type="button"
                role="option"
                aria-selected={topic.id === selectedId}
                title={topic.title}
                aria-label={topic.title}
                className={`guide-dialog__item${topic.id === selectedId ? ' guide-dialog__item--selected' : ''}`}
                onClick={(): void => {
                  setSelectedId(topic.id);
                }}
              >
                <span className="guide-dialog__item-name">{topic.title}</span>
                {topic.addendum !== undefined && (
                  <span className="guide-dialog__chip">+ Ergänzung</span>
                )}
                {topic.id === CORE_ID && <span className="guide-dialog__lock">immer geladen</span>}
              </button>
            ))}
            <p className="guide-dialog__hint">
              Der Kern steht in jedem Systemprompt. Die Themen holt der Agent mit{' '}
              <code>verwalter_anleitung</code>.
            </p>
          </div>
          {selected !== undefined && (
            <TopicPane key={selected.id} topic={selected} version={version} onSaved={load} />
          )}
        </div>
      )}
    </Dialog>
  );
}
