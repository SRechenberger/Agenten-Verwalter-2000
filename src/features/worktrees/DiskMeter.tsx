import type { ReactElement } from 'react';
import { freeText, thresholdText } from '@/features/worktrees/worktreeTexts';
import type { DiskSpace } from '@/lib/bindings/DiskSpace';
import './DiskMeter.css';

interface DiskMeterProps {
  disk: DiskSpace;
  /** Mit dem Namen des Repositorys, dessen Elternordner auf dem Dateisystem liegt (Übersicht). */
  showRepository?: boolean;
}

/** Freier Platz eines Dateisystems mit der Warnschwelle als Marke; rot unter der Schwelle (ADR 093). */
export function DiskMeter({ disk, showRepository = false }: DiskMeterProps): ReactElement {
  const total: number = Math.max(disk.totalBytes, 1);
  const freePercent: number = Math.min(100, Math.max(2, (disk.freeBytes / total) * 100));
  const thresholdPercent: number = Math.min(100, (disk.warnBelowBytes / total) * 100);
  const isLow: boolean = disk.freeBytes < disk.warnBelowBytes;
  return (
    <div className="disk-meter">
      <span className="disk-meter__line">
        <b>{disk.parent}</b>
        {showRepository && <span className="disk-meter__repository"> · {disk.repository}</span>}
        {' · '}
        {freeText(disk.freeBytes, disk.totalBytes)}
      </span>
      <div
        className="disk-meter__bar"
        role="img"
        aria-label={`${freeText(disk.freeBytes, disk.totalBytes)}${isLow ? ', unter der Warnschwelle' : ''}`}
        title="Freier Platz, Marke = Warnschwelle"
      >
        <i
          className={`disk-meter__free${isLow ? ' disk-meter__free--low' : ''}`}
          style={{ width: `${String(freePercent)}%` }}
        />
        <b className="disk-meter__mark" style={{ left: `${String(thresholdPercent)}%` }} />
      </div>
      <span className="disk-meter__threshold">
        {thresholdText(disk.warnBelowBytes, disk.needBytes)}
      </span>
    </div>
  );
}
