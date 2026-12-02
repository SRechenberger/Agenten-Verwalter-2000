import type { SkinPack } from '@/lib/bindings/SkinPack';
import type { StyleColors } from '@/lib/bindings/StyleColors';
import type { StyleData } from '@/lib/bindings/StyleData';
import { contrastRatio } from './contrast.ts';

// Das CSS eines Themes (ADR 086, Vertrag V-K): drei Regeln, nur diese Tokens, kein anderes.

const STYLE_ELEMENT_ID = 'skin-style';
const STYLE_CLASS = 'skin-style';
const MIRROR_KEY = 'verwalter.skinStyleCss';

const LIGHT_ON_ACCENT = '#ffffff';
const DARK_ON_ACCENT = '#111111';
/** Anteil des Akzents im abgesetzten Akzent-Grund: dunkel kräftiger, damit er auf dunkel trägt. */
const ACCENT_SUBTLE_LIGHT_PERCENT = 10;
const ACCENT_SUBTLE_DARK_PERCENT = 16;

const HEX_COLOR = /^#[0-9a-f]{6}$/;

/** Die Tokens, die ein Theme setzt, in der Reihenfolge der Regeln; kein anderes Token kommt vor. */
export const THEME_TOKENS: readonly string[] = [
  '--color-bg-base',
  '--color-bg-sidebar',
  '--color-bg-surface',
  '--color-bg-popover',
  '--color-bg-hover',
  '--color-bg-selected',
  '--color-border',
  '--color-border-subtle',
  '--color-fg-primary',
  '--color-fg-secondary',
  '--color-fg-muted',
  '--color-accent',
  '--color-accent-text',
  '--color-accent-subtle',
  '--color-fg-on-accent',
  '--color-fg-on-toggle',
  '--color-toggle-on',
  '--color-status-handoff',
  '--color-provider-claude',
];

const COLOR_KEYS: readonly (keyof StyleColors)[] = [
  'base',
  'sidebar',
  'surface',
  'fg',
  'muted',
  'accent',
  'border',
];

/** Schrift auf Akzentflächen: die der beiden Farben, die mehr Kontrast zum Akzent hat. */
function onAccentColor(accent: string): string {
  const lightContrast: number = contrastRatio(accent, LIGHT_ON_ACCENT);
  const darkContrast: number = contrastRatio(accent, DARK_ON_ACCENT);
  return lightContrast >= darkContrast ? LIGHT_ON_ACCENT : DARK_ON_ACCENT;
}

function tokenDeclarations(c: StyleColors, accentSubtlePercent: number): string {
  const onAccent: string = onAccentColor(c.accent);
  const declarations: string[] = [
    `--color-bg-base: ${c.base}`,
    `--color-bg-sidebar: ${c.sidebar}`,
    `--color-bg-surface: ${c.surface}`,
    `--color-bg-popover: ${c.surface}`,
    `--color-bg-hover: color-mix(in srgb, ${c.surface} 88%, ${c.fg})`,
    `--color-bg-selected: color-mix(in srgb, ${c.surface} 80%, ${c.fg})`,
    `--color-border: ${c.border}`,
    `--color-border-subtle: color-mix(in srgb, ${c.border} 55%, ${c.base})`,
    `--color-fg-primary: ${c.fg}`,
    `--color-fg-secondary: color-mix(in srgb, ${c.fg} 70%, ${c.muted})`,
    `--color-fg-muted: ${c.muted}`,
    `--color-accent: ${c.accent}`,
    `--color-accent-text: color-mix(in srgb, ${c.accent} 75%, ${c.fg})`,
    `--color-accent-subtle: color-mix(in srgb, ${c.accent} ${String(accentSubtlePercent)}%, transparent)`,
    `--color-fg-on-accent: ${onAccent}`,
    `--color-fg-on-toggle: ${onAccent}`,
    `--color-toggle-on: ${c.accent}`,
    `--color-status-handoff: ${c.accent}`,
    `--color-provider-claude: ${c.accent}`,
  ];
  return declarations.map((declaration: string) => `${declaration};`).join(' ');
}

function areColorsValid(colors: StyleColors): boolean {
  return COLOR_KEYS.every((key: keyof StyleColors) => HEX_COLOR.test(colors[key]));
}

/**
 * Die drei Regeln des Themes: hell ohne Klasse und bei `.light`, dunkel bei `.dark` und, wo keine
 * Klasse das Schema erzwingt, bei einem dunklen System. Ist eine Farbe kein `#rrggbb`, kommt
 * kein CSS heraus (leerer Text).
 */
export function buildSkinCss(style: StyleData): string {
  if (!areColorsValid(style.light) || !areColorsValid(style.dark)) {
    return '';
  }
  const light: string = tokenDeclarations(style.light, ACCENT_SUBTLE_LIGHT_PERCENT);
  const dark: string = tokenDeclarations(style.dark, ACCENT_SUBTLE_DARK_PERCENT);
  return [
    `:root.${STYLE_CLASS} { ${light} }`,
    `@media (prefers-color-scheme: dark) { :root.${STYLE_CLASS}:not(.light) { ${dark} } }`,
    `:root.${STYLE_CLASS}.dark { ${dark} }`,
  ].join('\n');
}

const DECLARATIONS = `(?:--[a-z-]+: [#a-z0-9 %,()-]+;)(?: --[a-z-]+: [#a-z0-9 %,()-]+;)*`;
const MIRROR_SHAPE = new RegExp(
  `^:root\\.${STYLE_CLASS} \\{ ${DECLARATIONS} \\}\\n` +
    `@media \\(prefers-color-scheme: dark\\) \\{ :root\\.${STYLE_CLASS}:not\\(\\.light\\) \\{ ${DECLARATIONS} \\} \\}\\n` +
    `:root\\.${STYLE_CLASS}\\.dark \\{ ${DECLARATIONS} \\}$`,
);

/** Ob ein gemerkter Text die Form hat, die `buildSkinCss` erzeugt, mit nur den Tokens des Themes. */
export function isSkinCssText(text: string): boolean {
  if (!MIRROR_SHAPE.test(text)) {
    return false;
  }
  const names: string[] = text.match(/--[a-z-]+(?=:)/g) ?? [];
  return names.every((name: string) => THEME_TOKENS.includes(name));
}

function writeStyle(css: string): void {
  let element: HTMLElement | null = document.getElementById(STYLE_ELEMENT_ID);
  if (element === null) {
    element = document.createElement('style');
    element.id = STYLE_ELEMENT_ID;
    document.head.appendChild(element);
  }
  element.textContent = css;
  document.documentElement.classList.add(STYLE_CLASS);
}

function removeStyle(): void {
  document.getElementById(STYLE_ELEMENT_ID)?.remove();
  document.documentElement.classList.remove(STYLE_CLASS);
}

function remember(css: string | null): void {
  try {
    if (css === null) {
      localStorage.removeItem(MIRROR_KEY);
    } else {
      localStorage.setItem(MIRROR_KEY, css);
    }
  } catch (reason: unknown) {
    console.error('Theme nicht gemerkt', reason);
  }
}

/**
 * Setzt das Theme: ein `<style>` am Ende des Kopfs, die Klasse `skin-style` am Wurzelelement und
 * der Spiegel im Browser. Ohne Theme oder bei einer ungültigen Farbe verschwindet alles wieder.
 */
export function applySkinStyle(pack: SkinPack | null): void {
  const css: string = pack?.data.kind === 'style' ? buildSkinCss(pack.data.data) : '';
  if (css === '') {
    removeStyle();
    remember(null);
    return;
  }
  writeStyle(css);
  remember(css);
}

function readMirror(): string | null {
  try {
    return localStorage.getItem(MIRROR_KEY);
  } catch {
    return null;
  }
}

/** Vor dem ersten Rendern: das Theme der letzten Sitzung aus dem Spiegel, damit nichts aufblitzt. Ein kaputter Text wird verworfen. */
export function applyRememberedSkinStyle(): void {
  const stored: string | null = readMirror();
  if (stored === null) {
    return;
  }
  if (isSkinCssText(stored)) {
    writeStyle(stored);
  } else {
    remember(null);
  }
}
