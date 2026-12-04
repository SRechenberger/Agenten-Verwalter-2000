// Selbsttest der Regeln für „Anbieter umstellen“, „Mit Claude wiederholen“ und die Beschriftung der
// Endpunkt-Modelle: `node src/features/implementation/stationProvider.selftest.ts` (`pnpm selftest`). Je Fall
// `PASS`/`FAIL`, Exit 1 bei einem Fehlschlag. Node streicht die Typen; die geprüfte Datei importiert nur Typen.
import type { Endpoint } from '../../lib/bindings/Endpoint.ts';
import {
  canRetryWithClaude,
  choiceLabel,
  isSwitchable,
  retriesFromEndpoint,
  retryButtonText,
  stationEndpointOf,
  stationMarkOf,
  switchPreview,
  typeEndpointLabel,
} from './stationProvider.ts';

const ENDPOINTS = [
  { id: 'e1', name: 'GPU-Server', models: [] },
  { id: 'e2', name: 'Ollama lokal', models: [] },
] as unknown as Endpoint[];

const waiting = {
  kind: 'agent',
  byUser: false,
  sessionId: null,
  startedAt: null,
  completedAt: null,
  report: null,
  state: 'ready',
} as const;

const implementation = {
  phases: [
    {
      key: '1',
      stations: [
        { ...waiting, planId: '1-1', sessionId: 's' },
        { ...waiting, planId: '1-2' },
      ],
    },
    {
      key: '2',
      stations: [
        { ...waiting, planId: '2-1' },
        { ...waiting, planId: '2-2', kind: 'command' },
      ],
    },
  ],
} as unknown as Parameters<typeof switchPreview>[0];

const failed = {
  kind: 'agent',
  byUser: false,
  sessionId: 's',
  completedAt: null,
  report: null,
  state: 'error',
  startError: null,
} as const;

function same(a: unknown, b: unknown): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

const cases: [string, boolean][] = [
  [
    'Endpunkt-Modell heißt „<Name>/<Modell>“, auch wenn das Modell selbst „/“ enthält',
    choiceLabel(ENDPOINTS, { endpointId: 'e1', model: 'Qwen/Qwen3-32B' }) ===
      'GPU-Server/Qwen/Qwen3-32B',
  ],
  [
    'ein gelöschter Endpunkt lässt nur das Modell stehen',
    choiceLabel(ENDPOINTS, { endpointId: 'weg', model: 'qwen' }) === 'qwen',
  ],
  ['eine wartende Agenten-Station wird umgestellt', isSwitchable(waiting)],
  ['eine Befehls-Station ist gesperrt', !isSwitchable({ ...waiting, kind: 'command' })],
  ['eine Station des Benutzers ist gesperrt', !isSwitchable({ ...waiting, byUser: true })],
  ['eine begonnene Station bleibt', !isSwitchable({ ...waiting, sessionId: 's' })],
  ['eine fertige Station bleibt', !isSwitchable({ ...waiting, completedAt: 1 })],
  ['eine startende Station bleibt', !isSwitchable({ ...waiting, state: 'starting' })],
  [
    'ganze Umsetzung: wartende wechseln, begonnene und gesperrte bleiben',
    same(switchPreview(implementation, null), {
      switching: ['1-2', '2-1'],
      kept: ['1-1', '2-2'],
    }),
  ],
  [
    'eine Lane: nur ihre Stationen zählen',
    same(switchPreview(implementation, '2'), { switching: ['2-1'], kept: ['2-2'] }),
  ],
  ['Fehler auf einem Endpunkt: wiederholbar', canRetryWithClaude(failed, true)],
  [
    'Zugende ohne Meldung: wiederholbar',
    canRetryWithClaude({ ...failed, state: 'waitsForYou' }, true),
  ],
  [
    'Startfehler ohne Session: wiederholbar',
    canRetryWithClaude(
      { ...failed, sessionId: null, state: 'ready', startError: 'nicht erreichbar' },
      true,
    ),
  ],
  ['eine Session auf Claude wiederholt nichts', !canRetryWithClaude(failed, false)],
  ['läuft noch: nicht wiederholbar', !canRetryWithClaude({ ...failed, state: 'running' }, true)],
  ['fertig: nicht wiederholbar', !canRetryWithClaude({ ...failed, completedAt: 1 }, true)],
  [
    'ohne Startfehler und ohne Session gibt es nichts zu wiederholen',
    !canRetryWithClaude({ ...failed, sessionId: null, state: 'ready' }, true),
  ],
  [
    'Startfehler auf dem Standard-Endpunkt: wiederholbar wie im Core, ohne Standard-Endpunkt nicht',
    retriesFromEndpoint({ sessionId: null, agentEndpoint: null }, null, {
      endpointId: 'e1',
      model: 'qwen',
    }) && !retriesFromEndpoint({ sessionId: null, agentEndpoint: null }, null, null),
  ],
  [
    'Typ mit Endpunkt, Claude-Session gescheitert: kein Knopf; Session ungeladen: der Endpunkt der Station zählt',
    !retriesFromEndpoint(
      { sessionId: 's1', agentEndpoint: { endpointId: 'e1', model: 'qwen' } },
      { endpoint: null },
      null,
    ) &&
      retriesFromEndpoint(
        { sessionId: 's1', agentEndpoint: { endpointId: 'e1', model: 'qwen' } },
        null,
        null,
      ),
  ],
  [
    'der Knopf nennt, was startet: Claude, in der Betriebsart Codex Codex',
    retryButtonText('claude') === '✳ Mit Claude wiederholen' &&
      retryButtonText('codex') === '◎ Mit Codex wiederholen',
  ],
  [
    'Marke an der Karte: Endpunkt mit Namen und Modell, Claude und Codex nach der Betriebsart',
    same(
      stationMarkOf(
        { endpoint: { endpointId: 'e1', model: 'qwen' }, model: 'opus', codexModel: null },
        'claude',
        ENDPOINTS,
        true,
      ),
      { provider: 'endpoint', name: 'GPU-Server', model: 'qwen', claudeModel: null },
    ) &&
      same(
        stationMarkOf(
          { endpoint: null, model: 'opus', codexModel: null },
          'claude',
          ENDPOINTS,
          true,
        ),
        { provider: 'claude', name: 'Claude', model: null, claudeModel: 'opus' },
      ) &&
      same(
        stationMarkOf(
          { endpoint: null, model: 'opus', codexModel: 'gpt-5' },
          'codex',
          ENDPOINTS,
          true,
        ),
        { provider: 'codex', name: 'Codex', model: 'gpt-5', claudeModel: null },
      ),
  ],
  [
    'ohne Session oder ohne angelegten Endpunkt keine Marke (A13)',
    stationMarkOf(null, 'claude', ENDPOINTS, true) === null &&
      stationMarkOf(
        { endpoint: null, model: 'opus', codexModel: null },
        'claude',
        ENDPOINTS,
        false,
      ) === null,
  ],
  [
    'Endpunkt vom Typ, Station ohne Session und ohne eigene Wahl: „Standard“ nennt „<Endpunkt>/<Modell>“',
    typeEndpointLabel(
      {
        sessionId: null,
        endpoint: null,
        agentEndpoint: { endpointId: 'e1', model: 'qwen' },
        agentEndpointFrom: 'type',
      },
      ENDPOINTS,
    ) === 'GPU-Server/qwen',
  ],
  [
    'Endpunkt aus der Station selbst, mit Session oder ohne Endpunkt: „Standard“ nennt keinen Endpunkt',
    ['station', null].every(
      (from) =>
        typeEndpointLabel(
          {
            sessionId: null,
            endpoint: from === 'station' ? { endpointId: 'e1', model: 'qwen' } : null,
            agentEndpoint: from === 'station' ? { endpointId: 'e1', model: 'qwen' } : null,
            agentEndpointFrom: from === 'station' ? 'station' : null,
          },
          ENDPOINTS,
        ) === null,
    ) &&
      typeEndpointLabel(
        {
          sessionId: 's1',
          endpoint: null,
          agentEndpoint: { endpointId: 'e1', model: 'qwen' },
          agentEndpointFrom: 'type',
        },
        ENDPOINTS,
      ) === null,
  ],
  [
    'Zeitleiste: vor dem Start gilt der aufgelöste Endpunkt der Station, danach der der Session',
    same(
      stationEndpointOf(
        { sessionId: null, agentEndpoint: { endpointId: 'e1', model: 'qwen' } },
        null,
      ),
      { endpointId: 'e1', model: 'qwen' },
    ) &&
      same(
        stationEndpointOf(
          { sessionId: 's1', agentEndpoint: { endpointId: 'e1', model: 'qwen' } },
          { endpoint: { endpointId: 'e2', model: 'llama' } },
        ),
        { endpointId: 'e2', model: 'llama' },
      ) &&
      stationEndpointOf({ sessionId: 's1', agentEndpoint: null }, { endpoint: null }) === null &&
      stationEndpointOf({ sessionId: 's1', agentEndpoint: null }, null) === null,
  ],
];

let failures = 0;
for (const [name, ok] of cases) {
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}`);
  if (!ok) {
    failures += 1;
  }
}
if (failures > 0) {
  throw new Error(`${String(failures)} von ${String(cases.length)} Fällen gescheitert`);
}
