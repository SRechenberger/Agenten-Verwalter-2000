// Gemeinsamer Lader der Render-Tests (`*.render.ts`, `pnpm selftest`): ein Vite-Server im Middleware-Modus lädt eine
// Komponente per `ssrLoadModule`, `renderToStaticMarkup` macht Markup daraus. Kein neues Paket, kein Browser.
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer, type ViteDevServer } from 'vite';

const root: string = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..', '..');
const tauriStub: string = path.join(root, 'src', 'test', 'render', 'tauriStub.ts');

/** Startet den Server wie `vite.config.ts` den Alias `@` setzt und lenkt Tauri auf den Ersatz. CSS lädt Vite im SSR
 *  leer. Wer ihn nicht mit `close()` beendet, lässt den Prozess hängen. */
export function startRenderServer(): Promise<ViteDevServer> {
  return createServer({
    root,
    configFile: false,
    logLevel: 'error',
    appType: 'custom',
    server: { middlewareMode: true, watch: null },
    optimizeDeps: { noDiscovery: true },
    resolve: {
      alias: [
        { find: '@', replacement: path.join(root, 'src') },
        { find: /^@tauri-apps\/(api|plugin-)[^'"]*$/, replacement: tauriStub },
      ],
    },
  });
}

let failed = 0;

/** Eine Prüfung im Ausgabeformat der Selbsttests: `PASS <Name>` oder `FAIL <Name>: <erwartet> / <tatsächlich>`. */
export function check(name: string, ok: boolean, expected: string, actual: string): void {
  failed += ok ? 0 : 1;
  console.log(ok ? `PASS ${name}` : `FAIL ${name}: ${expected} / ${actual}`);
}

/** Beendet den Server und setzt den Exit-Status: 1 bei einem Fehlschlag. */
export async function finish(server: ViteDevServer): Promise<void> {
  await server.close();
  process.exitCode = failed === 0 ? 0 : 1;
}
