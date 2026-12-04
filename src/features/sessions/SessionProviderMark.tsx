import type { ReactElement } from 'react';
import { ProviderMark } from '@/components/ProviderMark';
import {
  useEndpointList,
  useOperatingMode,
  useShowsProviderMark,
} from '@/features/remote/useOperatingMode';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { modelName } from '@/lib/labels';
import { endpointDetail } from '@/features/endpoints/endpointTexts';
import { agentNameOf, endpointOf, providerOf } from '@/lib/provider';
import type { Provider } from '@/lib/provider';

interface SessionProviderMarkProps {
  session: Pick<SessionSummary, 'projectId' | 'endpoint' | 'model' | 'codexModel'>;
  /** Klein in Listen: nur Zeichen und Modell. */
  isMini?: boolean;
}

/** Die Anbieter-Marke einer Session (ADR 083, A13/A14); ohne jeden Endpunkt nichts, wie vor den Endpunkten. */
export function SessionProviderMark({
  session,
  isMini = false,
}: SessionProviderMarkProps): ReactElement | null {
  const showsMark: boolean = useShowsProviderMark();
  const operatingMode = useOperatingMode(session.projectId);
  const endpoints = useEndpointList();
  if (!showsMark) {
    return null;
  }
  const provider: Provider = providerOf(operatingMode, session.endpoint);
  let model: string = modelName(session.model);
  if (session.endpoint !== null) {
    model = session.endpoint.model;
  } else if (provider === 'codex') {
    model = session.codexModel ?? 'Standardmodell';
  }
  const endpoint = endpointOf(endpoints, session.endpoint);
  return (
    <ProviderMark
      provider={provider}
      name={isMini ? undefined : agentNameOf(operatingMode, session.endpoint, endpoints)}
      model={model}
      isMini={isMini}
      detail={endpoint === null ? undefined : endpointDetail(endpoint)}
    />
  );
}
