import type { ArtifactKind } from '@/lib/bindings/ArtifactKind';

/** Die Typen, die der Betrachter einer einzelnen Datei zeigt, mit dem Wort für den Titel des Rahmens. */
const VIEWER_KIND_WORDS: Partial<Record<ArtifactKind, string>> = {
  image: 'Bild',
  video: 'Video',
  audio: 'Ton',
  pdf: 'PDF',
};

/** Ob der Betrachter diesen Typ zeigt (Bild, Video, Ton, PDF). */
export function isViewerKind(kind: ArtifactKind | undefined): kind is ArtifactKind {
  return kind !== undefined && VIEWER_KIND_WORDS[kind] !== undefined;
}

/** Das Wort für den Titel des Rahmens; „Datei“ für einen Typ ohne eigenes. */
export function viewerKindWord(kind: ArtifactKind): string {
  return VIEWER_KIND_WORDS[kind] ?? 'Datei';
}
