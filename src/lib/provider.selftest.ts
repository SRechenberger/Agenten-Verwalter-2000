// Selbsttest des Anbieters einer Session: `node src/lib/provider.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Fehlschlag wirft. Node streicht die Typen; `provider.ts` importiert nur Typen.
import type { Endpoint } from '@/lib/bindings/Endpoint';
import {
  agentNameOf,
  offeredEndpoints,
  offeredModels,
  parseEndpointModelLabel,
  providerOf,
  providerTitle,
  switchableEndpoints,
} from './provider.ts';

const LM_STUDIO: Endpoint = {
  id: 'e1',
  name: 'LM Studio',
  kind: 'lmStudio',
  baseUrl: 'http://localhost:1234',
  keyVariable: null,
  maxAgents: null,
  models: [
    { id: 'google/gemma-4-12b-qat', contextWindow: 32768, hasVision: false, hasTools: true },
    { id: 'embed', contextWindow: 8192, hasVision: false, hasTools: false },
  ],
};
const ONLY_EMBED: Endpoint = {
  ...LM_STUDIO,
  id: 'e2',
  name: 'Embeddings',
  models: [{ id: 'embed', contextWindow: 8192, hasVision: false, hasTools: false }],
};
const GPU: Endpoint = {
  ...LM_STUDIO,
  id: 'e3',
  name: 'GPU',
  models: [{ id: 'qwen3', contextWindow: 40960, hasVision: false, hasTools: true }],
};
const ENDPOINTS: Endpoint[] = [LM_STUDIO, ONLY_EMBED, GPU];

const CASES: { name: string; actual: () => unknown; expected: unknown }[] = [
  {
    name: 'label_splits_at_the_first_slash_and_reads_the_endpoint_name_case_insensitively',
    actual: () => [
      parseEndpointModelLabel('lm studio/google/gemma-4-12b-qat', ENDPOINTS),
      parseEndpointModelLabel('LM STUDIO/google/gemma-4-12b-qat', ENDPOINTS),
      parseEndpointModelLabel('Unbekannt/qwen3', ENDPOINTS),
      parseEndpointModelLabel('gemma', ENDPOINTS),
    ],
    expected: [
      { endpointId: 'e1', model: 'google/gemma-4-12b-qat' },
      { endpointId: 'e1', model: 'google/gemma-4-12b-qat' },
      null,
      null,
    ],
  },
  {
    name: 'models_without_tools_are_never_offered',
    actual: () => [
      offeredModels(LM_STUDIO).map((model) => model.id),
      offeredEndpoints(ENDPOINTS).map((endpoint) => endpoint.id),
      parseEndpointModelLabel('LM Studio/embed', ENDPOINTS),
      switchableEndpoints(ENDPOINTS, null, true).map((endpoint) => endpoint.id),
    ],
    expected: [['google/gemma-4-12b-qat'], ['e1', 'e3'], null, ['e1', 'e3']],
  },
  {
    name: 'a_started_session_switches_only_within_its_own_endpoint',
    actual: () => [
      switchableEndpoints(ENDPOINTS, { endpointId: 'e3', model: 'qwen3' }, false).map((e) => e.id),
      switchableEndpoints(ENDPOINTS, null, false).map((e) => e.id),
    ],
    expected: [['e3'], []],
  },
  {
    name: 'provider_is_claude_only_without_endpoint_and_in_claude_mode',
    actual: () => [
      providerOf('claude', null),
      providerOf('codex', null),
      providerOf('claude', { endpointId: 'e1', model: 'x' }),
      providerOf('codex', { endpointId: 'e1', model: 'x' }),
    ],
    expected: ['claude', 'codex', 'endpoint', 'endpoint'],
  },
  {
    name: 'agent_name_follows_the_session',
    actual: () => [
      agentNameOf('claude', null, ENDPOINTS),
      agentNameOf('codex', null, ENDPOINTS),
      agentNameOf('codex', { endpointId: 'e3', model: 'qwen3' }, ENDPOINTS),
      agentNameOf('claude', { endpointId: 'fremd', model: 'qwen3' }, ENDPOINTS),
    ],
    expected: ['Claude', 'Codex', 'GPU', 'Endpunkt'],
  },
  {
    name: 'title_drops_a_name_equal_to_the_provider',
    actual: () => [
      providerTitle('claude', 'Claude', 'Opus'),
      providerTitle('claude', 'Claude', undefined),
      providerTitle('codex', 'Codex', 'gpt-5', 'Zusatz'),
    ],
    expected: ['Claude: Opus', 'Claude', 'Codex: gpt-5\nZusatz'],
  },
  {
    name: 'title_keeps_a_different_name_and_works_without_model',
    actual: () => [
      providerTitle('endpoint', 'GPU', 'qwen3'),
      providerTitle('endpoint', 'GPU', undefined),
      providerTitle('claude', undefined, 'Opus'),
      providerTitle('claude', undefined, undefined),
    ],
    expected: ['Endpunkt: GPU · qwen3', 'Endpunkt: GPU', 'Claude: Opus', 'Claude'],
  },
];

let failed = 0;
for (const testCase of CASES) {
  const actual: string = JSON.stringify(testCase.actual());
  const expected: string = JSON.stringify(testCase.expected);
  const passed: boolean = actual === expected;
  console.log(`${passed ? 'PASS' : 'FAIL'} ${testCase.name}${passed ? '' : ` — ${actual}`}`);
  if (!passed) {
    failed += 1;
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} von ${String(CASES.length)} Fällen gescheitert`);
}
