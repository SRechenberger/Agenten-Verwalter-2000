import type { ReactElement } from 'react';
import { FRAME_SANDBOX } from '@/features/artifacts/ArtifactFrame';
import { useViewerUrl } from '@/features/viewer/useViewerUrl';
import { viewerKindWord } from '@/features/viewer/viewerKinds';
import type { ArtifactKind } from '@/lib/bindings/ArtifactKind';
import type { ColorScheme } from '@/lib/bindings/ColorScheme';
import { useSettingsStore } from '@/stores/settings';
import './ViewerFrame.css';

interface ViewerFrameProps {
  sessionId: string;
  /** Absoluter Pfad der Datei. */
  path: string;
  kind: ArtifactKind;
  /** Letzte Änderung der Datei; ändert sie sich, lädt der Rahmen neu. */
  stamp: number;
}

/** Der abgeschottete Betrachter der Artefakte (ADR 047) für eine einzelne Datei: Bild, Video, Ton und PDF.
 *  Die Seite hat ihre eigene Werkzeugleiste. */
export function ViewerFrame({ sessionId, path, kind, stamp }: ViewerFrameProps): ReactElement {
  const { url, error, isLoading } = useViewerUrl(sessionId, path);
  const title = `Betrachter · ${viewerKindWord(kind)}`;
  // Der Rahmen sieht nur das Schema des Systems; das der App geht als Parameter in die Adresse.
  const colorScheme: ColorScheme = useSettingsStore(
    (state) => state.settings?.colorScheme ?? 'system',
  );

  function renderStage(): ReactElement {
    if (isLoading) {
      return <p className="viewer-frame__notice">Betrachter wird geladen …</p>;
    }
    if (url === null) {
      return (
        <p className="viewer-frame__error" role="alert">
          {error ?? 'Der Betrachter ließ sich nicht laden.'}
        </p>
      );
    }
    const scheme: string = colorScheme === 'system' ? '' : `&scheme=${colorScheme}`;
    return (
      <iframe
        key={`${url}|${String(stamp)}|${colorScheme}`}
        className="viewer-frame__frame"
        src={`${url}${scheme}`}
        sandbox={FRAME_SANDBOX}
        allow="fullscreen"
        title={title}
      />
    );
  }

  return (
    <section className="viewer-frame" aria-label={title}>
      {renderStage()}
    </section>
  );
}
