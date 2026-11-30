import type { ReactElement } from 'react';
import type { Provider } from '@/lib/provider';
import './ProviderMark.css';

// Zeichen der Anbieter-Marke (ADR 083, A14): ✳ Claude, ◯ Endpunkt, ◎ Codex.
const SIGN: Readonly<Record<Provider, string>> = {
  claude: '✳',
  endpoint: '◯',
  codex: '◎',
};

const PROVIDER_NAME: Readonly<Record<Provider, string>> = {
  claude: 'Claude',
  endpoint: 'Endpunkt',
  codex: 'Codex',
};

interface ProviderMarkProps {
  provider: Provider;
  /** Fett vor dem Modell: der Anbieter („Claude“) oder der Name des Endpunkts; fehlt er, steht nur `model`. */
  name?: string | undefined;
  /** Das Modell hinter „·“; fehlt es, steht nur `name`. */
  model?: string | undefined;
  /** Klein in Listen: ohne Namen, schmaler. */
  isMini?: boolean;
}

/** Womit eine Session spricht: Zeichen in der Farbe des Anbieters, Name und Modell. Wo sie erscheint,
 *  entscheidet der Aufrufer: nur wenn es mindestens einen Endpunkt gibt (A13). */
export function ProviderMark({
  provider,
  name,
  model,
  isMini = false,
}: ProviderMarkProps): ReactElement {
  const label: string = [name, model].filter((part) => part !== undefined).join(' · ');
  return (
    <span
      className={`provider-mark provider-mark--${provider}${isMini ? ' provider-mark--mini' : ''}`}
      title={`${PROVIDER_NAME[provider]}${label === '' ? '' : `: ${label}`}`}
    >
      <span className="provider-mark__sign" aria-hidden="true">
        {SIGN[provider]}
      </span>
      {name !== undefined && <span className="provider-mark__name">{name}</span>}
      {name !== undefined && model !== undefined && (
        <span className="provider-mark__dot" aria-hidden="true">
          ·
        </span>
      )}
      {model !== undefined && <span className="provider-mark__model">{model}</span>}
    </span>
  );
}
