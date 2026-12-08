import type { ReactElement } from 'react';
import { ProviderMark } from '@/components/ProviderMark';
import { type StationMark, stationMarkOf } from '@/features/implementation/stationProvider';
import { endpointDetail } from '@/features/endpoints/endpointTexts';
import { useEndpointList, useShowsProviderMark } from '@/features/remote/useOperatingMode';
import type { OperatingMode } from '@/lib/bindings/OperatingMode';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { modelName } from '@/lib/labels';
import { endpointOf } from '@/lib/provider';

interface StationProviderMarkProps {
  session: SessionSummary | null;
  operatingMode: OperatingMode;
}

/** Endpunkt und Modell der Session an der Karte der Station, mit der Marke aus Leiste und Kopf (V5, A14). */
export function StationProviderMark({
  session,
  operatingMode,
}: StationProviderMarkProps): ReactElement | null {
  const endpoints = useEndpointList();
  const showsMark: boolean = useShowsProviderMark();
  const mark: StationMark | null = stationMarkOf(session, operatingMode, endpoints, showsMark);
  if (mark === null) {
    return null;
  }
  const endpoint = endpointOf(endpoints, session?.endpoint ?? null);
  return (
    <ProviderMark
      provider={mark.provider}
      name={mark.name}
      model={mark.claudeModel === null ? (mark.model ?? undefined) : modelName(mark.claudeModel)}
      detail={endpoint === null ? undefined : endpointDetail(endpoint)}
    />
  );
}
