// Ersatz für `@tauri-apps/api/*` und `@tauri-apps/plugin-*` im Render-Test (`renderServer.ts`): Nichts davon ruft den
// Kern auf. `react-dom/server` führt keine Effekte aus; läuft ein Aufruf doch beim Laden eines Moduls, bleibt er
// unbeantwortet, statt zu scheitern.
const never: Promise<never> = new Promise<never>(() => undefined);

export function invoke(): Promise<never> {
  return never;
}

export function listen(): Promise<() => void> {
  return Promise.resolve((): void => undefined);
}

export function convertFileSrc(path: string): string {
  return path;
}

export function open(): Promise<null> {
  return Promise.resolve(null);
}

export function save(): Promise<null> {
  return Promise.resolve(null);
}

export function openUrl(): Promise<void> {
  return Promise.resolve();
}

export function revealItemInDir(): Promise<void> {
  return Promise.resolve();
}

export function getCurrentWindow(): Record<string, never> {
  return {};
}

export function getCurrentWebview(): Record<string, never> {
  return {};
}

export class Channel {
  onmessage: () => void = (): void => undefined;
}
