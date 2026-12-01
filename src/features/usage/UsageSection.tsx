import type { ReactElement } from 'react';
import { GaugeIcon, UsageButton } from '@/features/usage/UsageButton';
import type { RemoteHostStatus } from '@/lib/bindings/RemoteHostStatus';
import { useRemoteStore } from '@/stores/remote';
import './UsageButton.css';

/** Das Kontingent im Fuß der Seitenleiste: ohne verbundenen Host die eine Zeile wie bisher, mit Hosts
 *  unter der Überschrift „Kontingent“ das eigene („selbst“) und je Host eine Zeile mit dessen Abo
 *  (ADR 059). Das eigene Kontingent ist das der Betriebsart (Claude oder Codex), auch wenn Sessions auf
 *  Endpunkten laufen. */
export function UsageSection(): ReactElement {
  const hosts: readonly RemoteHostStatus[] = useRemoteStore((state) => state.hosts);
  if (hosts.length === 0) {
    return <UsageButton />;
  }
  return (
    <div className="usage-section" role="group" aria-label="Kontingent">
      <div className="usage-section__head">
        <GaugeIcon />
        <span>Kontingent</span>
      </div>
      <UsageButton label="selbst" isSub />
      {hosts.map((host: RemoteHostStatus) => (
        <UsageButton key={host.hostId} host={host} label={host.hostName} isSub />
      ))}
    </div>
  );
}
