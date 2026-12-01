import { useMemo } from 'react';
import { create } from 'zustand';
import { quotaHeldUntil, sessionWaitPosition } from '@/features/queue/queueTexts';
import type { AgentQueue } from '@/lib/bindings/AgentQueue';
import type { ProviderSlots } from '@/lib/bindings/ProviderSlots';

interface AgentQueueState {
  /** `null`, bis die erste Abfrage zurück ist. */
  queue: AgentQueue | null;
  /** Am Gast: Host-ID → Warteschlange des Hosts mit den Wartenden der Vorhaben, die dieses Gerät dort hält.
   *  Ein Host ohne Eintrag ist nicht verbunden, noch nicht gelesen oder beantwortet `agent_queue` nicht. */
  hostQueues: Readonly<Record<string, AgentQueue>>;
  /** Belegung je Anbieter dieses Geräts; leer, solange es keinen Endpunkt gibt (A13). */
  providerSlots: readonly ProviderSlots[];
  setQueue: (queue: AgentQueue) => void;
  setProviderSlots: (slots: ProviderSlots[]) => void;
  /** `null` entfernt den Host. */
  setHostQueue: (hostId: string, queue: AgentQueue | null) => void;
  /** Behält nur die Hosts aus `hostIds`. */
  keepHosts: (hostIds: readonly string[]) => void;
}

/** Die globale Warteschlange, wie `useAgentQueueSync` sie zuletzt gelesen hat (ADR 068), und am Gast die
 *  seiner Hosts (Nachtrag Story 188). */
export const useAgentQueueStore = create<AgentQueueState>((set) => ({
  queue: null,
  hostQueues: {},
  providerSlots: [],
  setQueue: (queue: AgentQueue): void => {
    set({ queue });
  },
  setProviderSlots: (providerSlots: ProviderSlots[]): void => {
    set({ providerSlots });
  },
  setHostQueue: (hostId: string, queue: AgentQueue | null): void => {
    set((state) => {
      const others: [string, AgentQueue][] = Object.entries(state.hostQueues).filter(
        ([id]) => id !== hostId,
      );
      return {
        hostQueues: Object.fromEntries(queue === null ? others : [...others, [hostId, queue]]),
      };
    });
  },
  keepHosts: (hostIds: readonly string[]): void => {
    set((state) => {
      const kept: [string, AgentQueue][] = Object.entries(state.hostQueues).filter(([hostId]) =>
        hostIds.includes(hostId),
      );
      // Fällt kein Host heraus, bleibt der Zustand derselbe: zustand benachrichtigt dann niemanden.
      if (kept.length === Object.keys(state.hostQueues).length) {
        return state;
      }
      return { hostQueues: Object.fromEntries(kept) };
    });
  },
}));

/** Alle Warteschlangen, in denen eine wartende Nachricht stehen kann: die eigene und die der Hosts. */
export function waitQueuesOf(state: {
  queue: AgentQueue | null;
  hostQueues: Readonly<Record<string, AgentQueue>>;
}): (AgentQueue | null)[] {
  return [state.queue, ...Object.values(state.hostQueues)];
}

/** Bis wann der Halt die Station wegen des Kontingents hält, auch eine Station eines Hosts (Taiga-Story 130);
 *  `null`, wenn sie nicht wartet. */
export function useQuotaHeldUntil(stationId: string): string | null {
  return useAgentQueueStore((state) => quotaHeldUntil(waitQueuesOf(state), stationId));
}

/** „Nachricht wartet · Platz n“ einer Session, auch einer Session eines Hosts mit dem Rang dort; `null` ohne. */
export function useMessageWait(sessionId: string | null): number | null {
  return useAgentQueueStore((state) =>
    sessionId === null ? null : sessionWaitPosition(waitQueuesOf(state), sessionId),
  );
}

/** Die Sessions, deren eigene Nachricht auf einen Platz wartet, in der eigenen Warteschlange und denen der Hosts.
 *  Eine pausierte darunter hat noch keinen Zug: „Fortsetzen“ tut bei ihr nichts, sie startet über die Warteschlange. */
export function useWaitingSessionIds(): ReadonlySet<string> {
  const queue: AgentQueue | null = useAgentQueueStore((state) => state.queue);
  const hostQueues = useAgentQueueStore((state) => state.hostQueues);
  return useMemo(
    () =>
      new Set<string>(
        waitQueuesOf({ queue, hostQueues }).flatMap((waiting: AgentQueue | null): string[] =>
          (waiting?.entries ?? []).flatMap((entry): string[] =>
            entry.kind === 'message' && entry.sessionId !== null ? [entry.sessionId] : [],
          ),
        ),
      ),
    [queue, hostQueues],
  );
}
