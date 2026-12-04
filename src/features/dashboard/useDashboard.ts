import { useCallback, useEffect, useRef } from 'react';
import type { UnlistenFn } from '@tauri-apps/api/event';
import { useRemoteChanged } from '@/features/remote/useRemoteChanged';
import { pickSignal, stampOf, type CardStamp } from '@/features/sounds/soundChoice';
import { loadDashboard, onDashboardSeen } from '@/lib/dashboard';
import { onImplementationChanged, onImplementationRemoved } from '@/lib/implementation';
import { onProjectGroupsChanged } from '@/lib/projectGroups';
import { onProjectChanged } from '@/lib/projects';
import { onSessionChanged } from '@/lib/sessions';
import { playSound } from '@/lib/sounds';
import { onWorktreesChanged } from '@/lib/worktrees';
import { useSettingsStore } from '@/stores/settings';
import { useSkinsStore } from '@/stores/skins';
import type { DashboardView } from '@/lib/bindings/DashboardView';
import { useDashboardStore } from '@/stores/dashboard';

/** Die Ereignisse kommen in Schüben; so lange wartet die Abfrage danach. */
const DEBOUNCE_MS = 500;

/** Hält `useDashboardStore` aktuell; einmal in der App. Der Core rechnet die Karten; hier wird nur geladen:
 *  beim Start, nach den sieben Ereignissen, die einen Zustand dahinter ändern (dazu `worktrees://changed`: Takt und
 *  Antworten ändern Karten, und `dashboard://seen`, wenn der Host oder ein Gast Karten als angesehen markiert), und
 *  nach `remote://changed`
 *  (beim Gast kommen die Karten gehaltener Host-Vorhaben dazu). Das Löschen einer Session sendet kein
 *  Ereignis, die App ruft dafür die zurückgegebene Funktion. */
export function useDashboard(): () => void {
  const setView = useDashboardStore((state) => state.setView);
  // Eine Abfrage zugleich; kommt währenddessen ein Ereignis, folgt genau eine weitere.
  const loading = useRef<{ isLoading: boolean; isDirty: boolean }>({
    isLoading: false,
    isDirty: false,
  });

  // Tonsignal (ADR 088): der Stempel des letzten Stands; `null` für den ersten Stand und den ersten nach
  // `remote://changed` (nur Basis, kein Ton), dazu der Zeitpunkt des letzten gespielten Tons.
  const signal = useRef<{
    stamp: CardStamp | null;
    lastPlayedAt: number | null;
    /** Zählt die `remote://changed`; ein Stand, dessen Abfrage davor begann, ist nur Basis. */
    generation: number;
  }>({ stamp: null, lastPlayedAt: null, generation: 0 });

  /** Spielt den Ton zum neuen Stand und erneuert den Stempel, auch wenn nichts klingt. */
  const signalFor = useCallback((view: DashboardView, generation: number): void => {
    if (generation !== signal.current.generation) {
      signal.current.stamp = null;
      return;
    }
    const sounds = useSettingsStore.getState().settings?.sounds;
    const now = Date.now();
    const hit =
      sounds === undefined
        ? null
        : pickSignal(
            signal.current.stamp,
            view.tasks,
            sounds,
            now,
            signal.current.lastPlayedAt,
            useSkinsStore.getState().activeSound,
          );
    signal.current.stamp = stampOf(view.tasks);
    if (hit !== null) {
      signal.current.lastPlayedAt = now;
      playSound(hit.source, hit.volume).catch((reason: unknown) => {
        console.warn('Tonsignal nicht gespielt', reason);
      });
    }
  }, []);

  const refresh = useCallback((): void => {
    const state: { isLoading: boolean; isDirty: boolean } = loading.current;
    function load(): void {
      if (state.isLoading) {
        state.isDirty = true;
        return;
      }
      state.isLoading = true;
      const generation = signal.current.generation;
      loadDashboard()
        .then((view: DashboardView) => {
          setView(view);
          signalFor(view, generation);
        })
        .catch((reason: unknown) => {
          console.error('Dashboard nicht ladbar', reason);
        })
        .finally(() => {
          state.isLoading = false;
          if (state.isDirty) {
            state.isDirty = false;
            load();
          }
        });
    }
    load();
  }, [setView, signalFor]);

  // Nach Verbinden, Neuverbinden, Übernahme und Ende einer Freigabe ist der nächste Stand wieder nur Basis (D5).
  useRemoteChanged(() => {
    signal.current.stamp = null;
    signal.current.generation += 1;
    refresh();
  });

  useEffect(() => {
    refresh();
  }, [refresh]);

  useEffect(() => {
    const controller = new AbortController();
    const unlisteners: UnlistenFn[] = [];
    let debounceTimer: number | null = null;
    function refreshSoon(): void {
      if (debounceTimer !== null) {
        window.clearTimeout(debounceTimer);
      }
      debounceTimer = window.setTimeout(refresh, DEBOUNCE_MS);
    }
    function keep(stop: UnlistenFn): void {
      if (controller.signal.aborted) {
        stop();
        return;
      }
      unlisteners.push(stop);
    }
    function reportError(reason: unknown): void {
      console.error('Ereignisse des Dashboards nicht abonnierbar', reason);
    }
    onSessionChanged(refreshSoon).then(keep).catch(reportError);
    onImplementationChanged(refreshSoon).then(keep).catch(reportError);
    onImplementationRemoved(refreshSoon).then(keep).catch(reportError);
    onProjectChanged(refreshSoon).then(keep).catch(reportError);
    onProjectGroupsChanged(refreshSoon).then(keep).catch(reportError);
    onDashboardSeen(refreshSoon).then(keep).catch(reportError);
    onWorktreesChanged(refreshSoon).then(keep).catch(reportError);
    return (): void => {
      controller.abort();
      if (debounceTimer !== null) {
        window.clearTimeout(debounceTimer);
      }
      for (const stop of unlisteners) {
        stop();
      }
    };
  }, [refresh]);

  return refresh;
}
