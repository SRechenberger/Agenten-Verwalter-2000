import { useProjectAccess } from '@/features/remote/useProjectAccess';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { HostProfile } from '@/lib/bindings/HostProfile';
import type { OperatingMode } from '@/lib/bindings/OperatingMode';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import { agentNameOf, providerOf, type Provider } from '@/lib/provider';
import { useRemoteStore } from '@/stores/remote';
import { useSettingsStore } from '@/stores/settings';

/** Betriebsart und Modelle des Hosts `hostId`, wenn er antwortet; sonst `null`. */
export function useHostProfileOf(hostId: string | null): HostProfile | null {
  return useRemoteStore((state) => (hostId === null ? null : (state.profiles[hostId] ?? null)));
}

/** Betriebsart und Modelle des Hosts, wenn das Vorhaben einem gehört und der Host antwortet; sonst `null`. */
export function useHostProfile(projectId: string | null): HostProfile | null {
  const access = useProjectAccess(projectId);
  return useHostProfileOf(access.kind === 'remote' ? access.hostId : null);
}

/** Die Betriebsart, die für das Vorhaben gilt: bei einem Vorhaben eines Hosts die des Hosts (sein
 *  Profil), sonst die dieses Rechners. Solange das Profil des Hosts fehlt, gilt die Voreinstellung
 *  `claude`, wie bei noch nicht geladenen Einstellungen. `null` heißt: kein Vorhaben, die eigene.
 *  `NewSession`, `SettingsView` und `OperatingModeSegment` lesen weiter die Einstellungen,
 *  denn dort wird die eigene Betriebsart gewählt oder ein eigenes Vorhaben angelegt. */
export function useOperatingMode(projectId: string | null): OperatingMode {
  const local: OperatingMode = useSettingsStore(
    (state) => state.settings?.operatingMode ?? 'claude',
  );
  const access = useProjectAccess(projectId);
  const hostProfile: HostProfile | null = useHostProfile(projectId);
  return access.kind === 'remote' ? (hostProfile?.operatingMode ?? 'claude') : local;
}

/** Die eigenen Endpunkte (ADR 083); ein Gast kennt die Endpunkte seines Hosts nur als Namen. */
export function useEndpointList(): Endpoint[] {
  return useSettingsStore((state) => state.endpoints);
}

/** Der Anbieter einer Session: mit Endpunkt der Endpunkt, sonst die Betriebsart ihres Vorhabens. */
export function useSessionProvider(
  session: Pick<SessionSummary, 'projectId' | 'endpoint'>,
): Provider {
  return providerOf(useOperatingMode(session.projectId), session.endpoint);
}

/** Claude, Codex oder der Name des Endpunkts der Session; an einem Gast ohne Namen „Endpunkt“. */
export function useSessionAgentName(
  session: Pick<SessionSummary, 'projectId' | 'endpoint'>,
): string {
  const endpoints: Endpoint[] = useEndpointList();
  return agentNameOf(useOperatingMode(session.projectId), session.endpoint, endpoints);
}

/** Die Anbieter-Marke erscheint nur, wenn es mindestens einen Endpunkt gibt (A13): einen eigenen oder,
 *  an einem Gast, einen Endpunkt mit Modellen bei einem Host (`HostProfile.endpointModels`). */
export function useShowsProviderMark(): boolean {
  const hasOwn: boolean = useSettingsStore((state) => state.endpoints.length > 0);
  const hasHosts: boolean = useRemoteStore((state) =>
    Object.values(state.profiles).some((profile: HostProfile) => profile.endpointModels.length > 0),
  );
  return hasOwn || hasHosts;
}
