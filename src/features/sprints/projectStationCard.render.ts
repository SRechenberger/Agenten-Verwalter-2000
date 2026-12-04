// Render-Test der Karte einer Sprint-Station (Taiga 403): `node src/features/sprints/projectStationCard.render.ts`
// (`pnpm selftest`). Er rendert `CardStack` mit festen Props zu Markup (`src/test/render/renderServer.ts`) und prüft
// je Fall, was die Karte dem Nutzer sagt: Zustand der Station, Master, Modell und Denkaufwand der Regel.
import { createElement, type ComponentProps, type ReactElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import type { CardStack } from '../implementation/CardStack.tsx';
import type { ImplementationView } from '../../lib/bindings/ImplementationView.ts';
import type { ProjectStation } from '../../lib/bindings/ProjectStation.ts';
import type { SessionSummary } from '../../lib/bindings/SessionSummary.ts';
import type { StationView } from '../../lib/bindings/StationView.ts';
import { check, finish, startRenderServer } from '../../test/render/renderServer.ts';

type CardStackProps = ComponentProps<typeof CardStack>;

const SPRINT_ID = 'sprint-1';
const CHILD_PROJECT_ID = 'child-1';

function projectOf(overrides: Partial<ProjectStation>): ProjectStation {
  return {
    name: 'Endpunkte',
    repositories: ['agenten-verwalter'],
    group: null,
    priority: 'normal',
    childProjectId: CHILD_PROJECT_ID,
    childMasterSessionId: 'child-master',
    progress: { done: 1, total: 2 },
    masterState: 'running',
    ...overrides,
  };
}

function stationOf(state: StationView['state'], project: ProjectStation): StationView {
  return {
    id: 'station-1',
    position: 0,
    stage: 'Endpunkte',
    model: null,
    kind: 'project',
    byUser: false,
    skill: null,
    brief: '',
    sessionId: null,
    sessionNumber: null,
    state,
    startsAt: null,
    startedAt: 1_000,
    completedAt: null,
    result: null,
    question: null,
    runningMs: 0,
    agent: null,
    effort: null,
    prompt: null,
    agentType: null,
    agentModel: null,
    agentModelFrom: null,
    agentEffort: null,
    agentEffortFrom: null,
    endpoint: null,
    agentEndpoint: null,
    agentEndpointFrom: null,
    startError: null,
    planId: 'station-1',
    after: [],
    next: [],
    priority: 0,
    level: 0,
    queuePosition: null,
    autoStart: null,
    startsAutomatically: false,
    onError: 'halt',
    restarts: 0,
    predecessorsMay: 'append',
    briefChanges: [],
    restarting: false,
    autoResume: null,
    resumesAutomatically: false,
    report: null,
    returns: 0,
    returnsLeft: 0,
    released: false,
    live: null,
    pause: null,
    command: null,
    cwd: null,
    resolved: null,
    output: null,
    step: null,
    message: null,
    project,
  };
}

function implementationOf(station: StationView, cancelledAt: number | null): ImplementationView {
  return {
    id: 'implementation-1',
    projectId: null,
    sprintId: SPRINT_ID,
    name: 'Release 0.81.9',
    source: '',
    createdAt: 0,
    finishedAt: null,
    autoStart: false,
    stopAfterCurrent: false,
    phases: [
      {
        id: 'phase-1',
        key: 'a',
        title: 'Phase 1',
        description: '',
        wave: null,
        mark: null,
        stations: [station],
      },
    ],
    changes: [],
    pendingChange: null,
    stationsDone: 0,
    stationsTotal: 1,
    currentPhase: 1,
    urgency: station.state,
    lastActivityAt: 0,
    unread: false,
    queued: 0,
    autoResume: false,
    cancelledAt,
    pendingCancel: null,
    masterSessionId: 'sprint-master',
    masterMissing: false,
  };
}

// Der Sprint-Master (Opus, Max) und der Kind-Master (Haiku, Niedrig) tragen verschiedene Werte, damit das Markup
// verrät, wessen Angaben die Karte zeigt.
function sessionOf(
  id: string,
  owner: Pick<SessionSummary, 'projectId' | 'sprintId'>,
  model: SessionSummary['model'],
  effort: SessionSummary['effort'],
): SessionSummary {
  return {
    id,
    name: id,
    status: 'running',
    awaitingSubagent: false,
    model,
    effort,
    mode: 'auto',
    chrome: false,
    codexModel: null,
    createdAt: 0,
    runningMs: 0,
    runningSince: null,
    contextUsed: 0,
    contextWindow: 1,
    promptCache: null,
    fallbackModel: null,
    fallbackModelId: null,
    repositoryCount: 0,
    ...owner,
    number: 1,
    mcpProblems: 0,
    lastActivityAt: 0,
    unread: false,
    handoffLines: [],
    awaitedScript: null,
    pauseReason: null,
    stationOf: null,
    inquiryOf: null,
    endpoint: null,
  };
}

const SPRINT_MASTER: SessionSummary = sessionOf(
  'sprint-master',
  { projectId: null, sprintId: SPRINT_ID },
  'opus',
  'max',
);
const CHILD_MASTER: SessionSummary = sessionOf(
  'child-master',
  { projectId: CHILD_PROJECT_ID, sprintId: null },
  'haiku',
  'low',
);

function noop(): void {
  return undefined;
}

/** Text ohne Tags, damit eine Prüfung den Satz liest, nicht das Gerüst um ihn. */
function textOf(markup: string): string {
  return markup.replace(/<[^>]*>/g, '').replace(/&lt;/g, '<');
}

/** Der Absatz „Zustand“ der Karte (`station-card__state`): „läuft · < 1 min“, „wartet“. */
function stateOf(markup: string): string {
  return textOf(/<p class="station-card__state">(.*?)<\/p>/.exec(markup)?.[1] ?? '');
}

/** Der Wert einer Zeile „Vorhaben“ der Karte (`<dt>Master</dt><dd>…</dd>`); `null`, wenn die Zeile fehlt. */
function factOf(markup: string, label: string): string | null {
  const match: RegExpExecArray | null = new RegExp(`<dt>${label}</dt><dd[^>]*>(.*?)</dd>`).exec(
    markup,
  );
  return match === null ? null : textOf(match[1] ?? '');
}

const server = await startRenderServer();
try {
  const loaded: Record<string, unknown> = await server.ssrLoadModule(
    '/src/features/implementation/CardStack.tsx',
  );
  const Stack = loaded['CardStack'] as typeof CardStack;
  const render = (
    station: StationView,
    cancelledAt: number | null,
    sessions: readonly SessionSummary[],
  ): string => {
    const props: CardStackProps = {
      implementation: implementationOf(station, cancelledAt),
      focusedId: station.id,
      isManualFocus: false,
      now: 1_000,
      changesCount: null,
      sessions,
      onFocus: noop,
      onBackToCurrent: noop,
      onOpenChat: noop,
      onOpenSession: noop,
      onShowChanges: noop,
      onStart: noop,
      onCancelCountdown: noop,
      onCompleteByUser: noop,
      onApplyChange: noop,
      onApplyEdited: noop,
      onApplyCancel: noop,
      run: noop,
    };
    const element: ReactElement = createElement(Stack, props);
    return renderToStaticMarkup(element);
  };

  // Fall 1: Die Station läuft, der Kind-Master arbeitet.
  const working: string = render(
    stationOf('running', projectOf({ masterState: 'running' })),
    null,
    [SPRINT_MASTER, CHILD_MASTER],
  );
  check(
    'eine laufende Sprint-Station mit arbeitendem Kind-Master zeigt „läuft“ und „Master arbeitet“',
    stateOf(working).startsWith('läuft') && factOf(working, 'Master') === 'Master arbeitet↗',
    'Zustand „läuft …“, Master „Master arbeitet“',
    `${stateOf(working)} / ${factOf(working, 'Master') ?? 'ohne Zeile'}`,
  );
  check(
    'die Karte der Sprint-Station mit Kind-Master nennt dessen Modell und Denkaufwand, nicht die des Sprint-Masters',
    textOf(working).includes('Die Session läuft mit Haiku') && !textOf(working).includes('Opus 5'),
    'Haiku · Niedrig des Kind-Masters',
    textOf(working).match(/Die Session läuft mit [^.]*/)?.[0] ?? 'ohne Hinweis',
  );

  // Fall 2: Der Sprint ist abgebrochen, der Kind-Master ruht: nie „läuft“ (Befund 1 aus Taiga 366).
  const resting: string = render(
    stationOf('pending', projectOf({ masterState: 'completed' })),
    2_000,
    [SPRINT_MASTER, CHILD_MASTER],
  );
  check(
    'die Station eines abgebrochenen Sprints mit ruhendem Kind-Master zeigt nie „läuft“, sondern „Master ruht“',
    !stateOf(resting).includes('läuft') && factOf(resting, 'Master') === 'Master ruht↗',
    'Zustand ohne „läuft“, Master „Master ruht“',
    `${stateOf(resting)} / ${factOf(resting, 'Master') ?? 'ohne Zeile'}`,
  );

  // Fall 3: Ohne Kind-Master zeigt die Karte keinen Master und nicht die Angaben des Sprint-Masters (Befund 4).
  const childless: string = render(
    stationOf('pending', projectOf({ childMasterSessionId: null, masterState: null })),
    null,
    [SPRINT_MASTER],
  );
  check(
    'die Karte einer Sprint-Station ohne Kind-Master zeigt keinen Master und keinen Sprung zu ihm',
    factOf(childless, 'Master') === '–' &&
      !childless.includes('Master-Session des Vorhabens öffnen'),
    'Master „–“ ohne Sprung',
    factOf(childless, 'Master') ?? 'ohne Zeile',
  );
  check(
    'die Karte einer Sprint-Station ohne Kind-Master zeigt weder Modell noch Denkaufwand des Sprint-Masters',
    textOf(childless).includes(
      'Die Session läuft mit Modell wie die Session · Denkaufwand wie die Session',
    ) &&
      !textOf(childless).includes('Opus 5') &&
      !textOf(childless).includes('Standard: Opus') &&
      !textOf(childless).includes('Standard: Max'),
    'Modell und Denkaufwand „wie die Session“, kein Opus, kein Max',
    textOf(childless).match(/Die Session läuft mit [^.]*/)?.[0] ?? 'ohne Hinweis',
  );

  // Fall 4: Der Kind-Master wartet mit einer offenen Frage beim Nutzer (Befund 6).
  const asking: string = render(stationOf('running', projectOf({ masterState: 'asking' })), null, [
    SPRINT_MASTER,
    CHILD_MASTER,
  ]);
  check(
    'ein Kind-Master mit offener Frage beim Nutzer zeigt an der Karte „Master fragt dich“',
    factOf(asking, 'Master') === 'Master fragt dich↗',
    'Master „Master fragt dich“',
    factOf(asking, 'Master') ?? 'ohne Zeile',
  );
} finally {
  await finish(server);
}
