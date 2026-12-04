import { invoke } from '@tauri-apps/api/core';
import type { BehaviorOverrides } from '@/lib/bindings/BehaviorOverrides';
import type { PromptPart } from '@/lib/bindings/PromptPart';
import type { SessionBehavior } from '@/lib/bindings/SessionBehavior';
import type { SessionSystemPrompt } from '@/lib/bindings/SessionSystemPrompt';

/** Verhalten der Agenten (ADR 092). Die einzige Stelle, die diese Befehle aufruft. Die Ebene „global“ setzt
 *  `settings_update` mit `{ kind: 'behavior', value }`. Leere Überschreibungen erben alles. */

export async function projectSetBehavior(
  projectId: string,
  overrides: BehaviorOverrides,
): Promise<void> {
  await invoke('project_set_behavior', { projectId, overrides });
}

export async function sessionSetBehavior(
  sessionId: string,
  overrides: BehaviorOverrides,
): Promise<void> {
  await invoke('session_set_behavior', { sessionId, overrides });
}

/** Die wirksamen Regeln der Session mit ihrer Herkunft und dem Hinweis, den die nächste Nachricht bekäme. */
export async function sessionBehavior(sessionId: string): Promise<SessionBehavior> {
  return invoke<SessionBehavior>('session_behavior', { sessionId });
}

/** Der Systemprompt beim letzten Start des Agenten; `null`, wenn er noch nie lief. */
export async function sessionSystemPrompt(sessionId: string): Promise<SessionSystemPrompt | null> {
  return invoke<SessionSystemPrompt | null>('session_system_prompt', { sessionId });
}

/** Die Teile einer neuen Session mit den globalen Regeln. */
export async function systemPromptPreview(): Promise<PromptPart[]> {
  return invoke<PromptPart[]>('system_prompt_preview');
}
