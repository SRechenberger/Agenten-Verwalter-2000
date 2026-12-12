import { useState } from 'react';
import type { ReactElement } from 'react';
import { Layout, type PopupProps } from '@/features/dashboard/PopupBodies';
import { DiskMeter } from '@/features/worktrees/DiskMeter';
import { gbText, selectedBytes, shortFolder, sizeText } from '@/features/worktrees/worktreeTexts';
import type { CleanupItem } from '@/lib/bindings/CleanupItem';
import type { DiskCleanup } from '@/lib/bindings/DiskCleanup';
import type { RefusedRequest } from '@/lib/bindings/RefusedRequest';
import type { ReleaseAnswer } from '@/lib/bindings/ReleaseAnswer';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { WorktreeCard } from '@/lib/bindings/WorktreeCard';
import { answerDisk, answerWorktree } from '@/lib/worktrees';
import './WorktreeBodies.css';

const NOT_OPEN_ANYMORE = 'Diese Sache ist nicht mehr offen.';

type Release = Extract<WorktreeCard, { case: 'release' }>;
type Disk = Extract<WorktreeCard, { case: 'disk' }>;

function sessionName(sessions: readonly SessionSummary[], sessionId: string | undefined): string {
  const session: SessionSummary | undefined =
    sessionId === undefined
      ? undefined
      : sessions.find((candidate: SessionSummary) => candidate.id === sessionId);
  return session === undefined ? 'Eine Session' : `#${String(session.number)} ${session.name}`;
}

/** Die Karte `worktree` (ADR 093): „Worktree freigeben?“ und „Plattenplatz knapp“. */
export function WorktreeBody(props: PopupProps): ReactElement {
  const card: WorktreeCard | undefined = props.task.worktree;
  if (card === undefined) {
    return <Layout open={props.open}>{props.task.detail ?? NOT_OPEN_ANYMORE}</Layout>;
  }
  return card.case === 'release' ? (
    <ReleaseBody {...props} card={card} />
  ) : (
    <DiskBody {...props} card={card} />
  );
}

/** „Worktree freigeben?“: Behalten, Zurück an die Session, Trotzdem löschen (mit Bestätigung). */
function ReleaseBody({
  task,
  sessions,
  isLocked,
  run,
  open,
  card,
}: PopupProps & { card: Release }): ReactElement {
  const [isConfirming, setIsConfirming] = useState<boolean>(false);
  const { worktree, files, commits, requestedBySessionId } = card;
  const who: string =
    requestedBySessionId === undefined
      ? 'Das Vorhaben wurde archiviert'
      : `${sessionName(sessions, requestedBySessionId)} hat den Worktree freigegeben`;
  const back: string = `Zurück an ${sessionName(sessions, requestedBySessionId)}`;

  function answer(choice: ReleaseAnswer): void {
    run(() => answerWorktree(task.projectId, worktree.id, choice), 'Antwort fehlgeschlagen');
  }

  return (
    <Layout
      open={open}
      actions={
        <>
          <button
            type="button"
            className="popup-button"
            title="Behält den Worktree; die Anforderung wird zurückgesetzt"
            aria-label="Behalten"
            disabled={isLocked}
            onClick={(): void => {
              answer('keep');
            }}
          >
            Behalten
          </button>
          {requestedBySessionId !== undefined && (
            <button
              type="button"
              className="popup-button"
              title="Bittet die Session, zu committen, zu pushen, wenn sie darf, und den Worktree erneut freizugeben; ist er dann nicht gepusht, kommt die Karte wieder"
              aria-label={`${back} …`}
              disabled={isLocked}
              onClick={(): void => {
                answer('back');
              }}
            >
              {back} …
            </button>
          )}
          <button
            type="button"
            className="popup-button popup-button--danger"
            title="Löscht den Ordner samt ungesicherter Arbeit; der Branch bleibt"
            aria-label="Trotzdem löschen …"
            disabled={isLocked || isConfirming}
            onClick={(): void => {
              setIsConfirming(true);
            }}
          >
            Trotzdem löschen …
          </button>
        </>
      }
    >
      <p>
        {who}: <code title={worktree.path}>{shortFolder(worktree.path)}</code> (
        <code>{worktree.branch}</code>). Er ist nicht gesichert, deshalb löscht der Verwalter ihn
        nicht von selbst.
      </p>
      {worktree.releaseRequested !== undefined && (
        <p className="worktree-bodies__muted">{worktree.releaseRequested.reason}</p>
      )}
      {files.length > 0 && (
        <div>
          <span className="worktree-bodies__label">Nicht committet</span>
          <pre className="worktree-bodies__lines">{files.join('\n')}</pre>
        </div>
      )}
      {commits.length > 0 && (
        <div>
          <span className="worktree-bodies__label">Nicht gepusht</span>
          <pre className="worktree-bodies__lines">{commits.join('\n')}</pre>
        </div>
      )}
      {requestedBySessionId !== undefined && (
        <p className="worktree-bodies__muted">
          „{back}“ schickt der Session: committe, pushe, wenn du darfst, und gib erneut frei. Ohne
          Push kommt die Karte wieder.
        </p>
      )}
      {isConfirming && (
        <div className="worktree-bodies__confirm" role="alert">
          <span>
            Wirklich löschen? Das verwirft die Änderungen im Ordner; der Branch{' '}
            <code>{worktree.branch}</code> bleibt mit seinen Commits erhalten.
          </span>
          <button
            type="button"
            className="popup-button"
            title="Behält den Worktree"
            aria-label="Abbrechen"
            onClick={(): void => {
              setIsConfirming(false);
            }}
          >
            Abbrechen
          </button>
          <button
            type="button"
            className="popup-button popup-button--danger"
            title="Löscht den Ordner; der Branch bleibt"
            aria-label="Löschen"
            disabled={isLocked}
            onClick={(): void => {
              setIsConfirming(false);
              answer('delete');
            }}
          >
            Löschen
          </button>
        </div>
      )}
    </Layout>
  );
}

/** „Plattenplatz knapp“: Anzeige, Ablehnungen, Wartende und der Aufräumvorschlag als Häkchenliste. */
function DiskBody({
  task,
  sessions,
  isLocked,
  run,
  open,
  card,
}: PopupProps & { card: Disk }): ReactElement {
  // Nur, was der Nutzer umgestellt hat; der Rest folgt der Vorwahl des Kerns, auch wenn der Vorschlag sich ändert.
  const [picked, setPicked] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [result, setResult] = useState<string | null>(null);
  const { disk, refused, waiting, proposal } = card;
  const selected: ReadonlySet<string> = new Set(
    proposal
      .filter((item: CleanupItem) => picked.get(item.id) ?? item.preselected)
      .map((item: CleanupItem) => item.id),
  );
  const sum: number = selectedBytes(proposal, selected);

  function toggle(id: string, isChecked: boolean): void {
    setPicked(new Map(picked).set(id, isChecked));
  }

  function cleanUp(): void {
    run(async (): Promise<void> => {
      const done: DiskCleanup = await answerDisk(task.projectId, {
        kind: 'cleanup',
        items: proposal.filter((item: CleanupItem) => selected.has(item.id)).map((item) => item.id),
      });
      setResult(
        `Aufgeräumt: ${gbText(done.freedBytes)} frei gemacht.${
          done.failed.length === 0 ? '' : ` Nicht gelöscht: ${done.failed.join(', ')}.`
        }`,
      );
    }, 'Aufräumen fehlgeschlagen');
  }

  return (
    <Layout
      open={open}
      actions={
        <>
          <button
            type="button"
            className="popup-button"
            title="Blendet die Karte aus, bis der Platz weiter sinkt"
            aria-label="Später"
            disabled={isLocked}
            onClick={(): void => {
              run(async (): Promise<void> => {
                await answerDisk(task.projectId, { kind: 'later' });
              }, 'Antwort fehlgeschlagen');
            }}
          >
            Später
          </button>
          <button
            type="button"
            className="popup-button popup-button--primary"
            title="Löscht die gewählten Einträge des Aufräumvorschlags"
            aria-label={`Ausgewählte aufräumen (${gbText(sum)})`}
            disabled={isLocked || selected.size === 0}
            onClick={cleanUp}
          >
            Ausgewählte aufräumen ({gbText(sum)})
          </button>
        </>
      }
    >
      <p>
        Frei sind{' '}
        <b className={disk.freeBytes < disk.warnBelowBytes ? 'worktree-bodies__low' : undefined}>
          {gbText(disk.freeBytes)}
        </b>
        , die Warnschwelle liegt bei {gbText(disk.warnBelowBytes)}. Laufende Stationen laufen
        weiter. Ein neuer Worktree braucht ≈ {gbText(disk.needBytes)}.
      </p>
      <DiskMeter disk={disk} showRepository />
      {refused.length > 0 && (
        <div>
          <span className="worktree-bodies__label">Abgelehnt</span>
          <ul className="worktree-bodies__plain">
            {refused.map((request: RefusedRequest) => (
              <li key={`${String(request.at)}:${request.branch}`}>
                {sessionName(sessions, request.sessionId)} wollte <code>{request.branch}</code>{' '}
                anlegen: frei {gbText(request.freeBytes)}, Bedarf ≈ {gbText(request.needBytes)}.
              </li>
            ))}
          </ul>
        </div>
      )}
      {waiting.length > 0 && (
        <p>
          <span className="worktree-bodies__label">Wartende Stationen</span> {waiting.join(', ')}
        </p>
      )}
      {result !== null && (
        <p className="worktree-bodies__note" role="status">
          {result}
        </p>
      )}
      {proposal.length > 0 && (
        <div>
          <span className="worktree-bodies__label">Aufräumvorschlag</span>
          {proposal.map((item: CleanupItem) => (
            <label key={item.id} className="worktree-bodies__choice">
              <input
                type="checkbox"
                checked={selected.has(item.id)}
                disabled={isLocked}
                onChange={(event): void => {
                  toggle(item.id, event.target.checked);
                }}
              />
              <span className="worktree-bodies__choice-text">
                <span className="worktree-bodies__mono" title={item.path}>
                  {shortFolder(item.path)}
                </span>
                <span className="worktree-bodies__muted">{item.description}</span>
              </span>
              <span className="worktree-bodies__size">{sizeText(item.sizeBytes)}</span>
            </label>
          ))}
        </div>
      )}
    </Layout>
  );
}
