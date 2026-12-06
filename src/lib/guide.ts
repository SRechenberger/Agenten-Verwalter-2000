import { invoke } from '@tauri-apps/api/core';
import type { GuideTopicView } from '@/lib/bindings/GuideTopicView';

/** Die Anleitung für Agenten (ADR 092): der Kern zuerst, dann die Themen, je mit mitgeliefertem Text, der Ergänzung
 *  des Nutzers und dem Text, den der Agent bekommt. Die einzige Stelle, die `guide_topics` aufruft. */
export async function guideTopics(): Promise<GuideTopicView[]> {
  return invoke<GuideTopicView[]>('guide_topics');
}
