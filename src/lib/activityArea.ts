import { useSettingsStore } from '@/stores/settings';
import { useTerminalStore } from '@/stores/terminal';
import type { ReaderPlacement } from '@/lib/bindings/ReaderPlacement';
import type { Settings } from '@/lib/bindings/Settings';
import {
  readRememberedActivityOpen,
  readRememberedActivityPlacement,
  rememberActivity,
} from '@/lib/panelWidths';
import { updateSettings } from '@/lib/settings';

/** Lage des Bereichs „Aktivität“: Einstellung, vor dem Laden der gemerkte Wert. */
export function useActivityPlacement(): ReaderPlacement {
  return useSettingsStore(
    (state) => state.settings?.activityPlacement ?? readRememberedActivityPlacement(),
  );
}

/** Ob der Bereich offen ist: Einstellung, vor dem Laden der gemerkte Wert (Standard zu). */
export function useActivityOpen(): boolean {
  return useSettingsStore((state) => state.settings?.activityOpen ?? readRememberedActivityOpen());
}

/** P1: Liegen Bereich und Terminal-Dock in derselben Lage, ist nur eines offen; das Dock weicht. */
export function closeDockIfSharing(settings: Settings): void {
  if (settings.activityOpen && settings.terminalPlacement === settings.activityPlacement) {
    useTerminalStore.getState().close();
  }
}

/** Öffnet oder schließt den Bereich: sofort sichtbar, gespeichert danach. Öffnen schließt ein Dock in gleicher Lage (P1). */
export function setActivityOpen(isOpen: boolean): void {
  const { settings, setSettings } = useSettingsStore.getState();
  if (settings === null) {
    return;
  }
  const next: Settings = { ...settings, activityOpen: isOpen };
  setSettings(next);
  closeDockIfSharing(next);
  rememberActivity(next.activityPlacement, isOpen);
  updateSettings({ kind: 'activityOpen', value: isOpen })
    .then((saved: Settings) => {
      useSettingsStore.getState().setSettings(saved);
    })
    .catch((reason: unknown) => {
      console.error('Zustand des Bereichs Aktivität nicht gespeichert', reason);
    });
}

export function toggleActivityOpen(): void {
  setActivityOpen(!(useSettingsStore.getState().settings?.activityOpen ?? false));
}
