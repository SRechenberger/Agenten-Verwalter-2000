// Selbsttest des Theme-CSS: `node src/features/skins/skinCss.selftest.ts` (`pnpm selftest`).
// Je Fall `PASS`/`FAIL`, Fehlschlag wirft.
import { buildSkinCss, isSkinCssText, THEME_TOKENS } from './skinCss.ts';
import { contrastRatio, contrastWarning } from './contrast.ts';

const LIGHT = {
  base: '#f7fafc',
  sidebar: '#eaf1f5',
  surface: '#ffffff',
  fg: '#23323d',
  muted: '#5f7482',
  accent: '#9ad1d8',
  border: '#c9d6df',
};
const DARK = {
  base: '#14202b',
  sidebar: '#0e1720',
  surface: '#1b2a36',
  fg: '#d9e4ec',
  muted: '#8aa0ae',
  accent: '#4f2a5e',
  border: '#2c3d4a',
};
const STYLE = {
  light: LIGHT,
  dark: DARK,
  sidebarImage: null,
  sidebarOpacity: 20,
  contentImage: null,
  contentOpacity: 10,
  icon: null,
};

function declarations(c: typeof LIGHT, percent: number, onAccent: string): string {
  return [
    `--color-bg-base: ${c.base};`,
    `--color-bg-sidebar: ${c.sidebar};`,
    `--color-bg-surface: ${c.surface};`,
    `--color-bg-popover: ${c.surface};`,
    `--color-bg-hover: color-mix(in srgb, ${c.surface} 88%, ${c.fg});`,
    `--color-bg-selected: color-mix(in srgb, ${c.surface} 80%, ${c.fg});`,
    `--color-border: ${c.border};`,
    `--color-border-subtle: color-mix(in srgb, ${c.border} 55%, ${c.base});`,
    `--color-fg-primary: ${c.fg};`,
    `--color-fg-secondary: color-mix(in srgb, ${c.fg} 70%, ${c.muted});`,
    `--color-fg-muted: ${c.muted};`,
    `--color-accent: ${c.accent};`,
    `--color-accent-text: color-mix(in srgb, ${c.accent} 75%, ${c.fg});`,
    `--color-accent-subtle: color-mix(in srgb, ${c.accent} ${String(percent)}%, transparent);`,
    `--color-fg-on-accent: ${onAccent};`,
    `--color-fg-on-toggle: ${onAccent};`,
    `--color-toggle-on: ${c.accent};`,
    `--color-status-handoff: ${c.accent};`,
    `--color-provider-claude: ${c.accent};`,
  ].join(' ');
}

function expectedCss(lightOnAccent: string, darkOnAccent: string): string {
  const light = declarations(LIGHT, 10, lightOnAccent);
  const dark = declarations(DARK, 16, darkOnAccent);
  return [
    `:root.skin-style { ${light} }`,
    `@media (prefers-color-scheme: dark) { :root.skin-style:not(.light) { ${dark} } }`,
    `:root.skin-style.dark { ${dark} }`,
  ].join('\n');
}

function usedTokens(css: string): string[] {
  return (css.match(/--[a-z-]+(?=:)/g) ?? []).filter(
    (name, index, all) => all.indexOf(name) === index,
  );
}

const CASES: { name: string; actual: () => unknown; expected: unknown }[] = [
  {
    name: 'a_style_yields_exactly_the_three_rules_of_the_contract',
    actual: () => buildSkinCss(STYLE),
    expected: expectedCss('#111111', '#ffffff'),
  },
  {
    name: 'a_light_accent_gets_dark_text_and_a_dark_accent_gets_white_text',
    actual: (): unknown => {
      const css = buildSkinCss(STYLE);
      return [
        css.includes('--color-fg-on-accent: #111111; --color-fg-on-toggle: #111111;'),
        css.includes('--color-fg-on-accent: #ffffff; --color-fg-on-toggle: #ffffff;'),
      ];
    },
    expected: [true, true],
  },
  {
    name: 'a_color_that_is_not_rrggbb_yields_no_css',
    actual: () => [
      buildSkinCss({ ...STYLE, dark: { ...DARK, accent: 'red' } }),
      buildSkinCss({ ...STYLE, light: { ...LIGHT, base: '#FFFFFF' } }),
      buildSkinCss({ ...STYLE, light: { ...LIGHT, fg: '#fff' } }),
      buildSkinCss({ ...STYLE, dark: { ...DARK, border: 'url(x)' } }),
    ],
    expected: ['', '', '', ''],
  },
  {
    name: 'only_tokens_of_the_contract_appear',
    actual: () => usedTokens(buildSkinCss(STYLE)),
    expected: THEME_TOKENS,
  },
  {
    name: 'no_status_or_toggle_off_token_appears',
    actual: () =>
      ['--color-status-error', '--color-toggle-off', '--color-status-waiting'].map((name) =>
        buildSkinCss(STYLE).includes(name),
      ),
    expected: [false, false, false],
  },
  {
    name: 'the_mirror_accepts_the_text_the_builder_makes',
    actual: () => isSkinCssText(buildSkinCss(STYLE)),
    expected: true,
  },
  {
    name: 'the_mirror_rejects_broken_or_foreign_text',
    actual: (): unknown => {
      const css = buildSkinCss(STYLE);
      return [
        isSkinCssText(''),
        isSkinCssText(css.slice(0, css.length - 3)),
        isSkinCssText(`${css}\nbody { display: none }`),
        isSkinCssText(css.replace('--color-accent: ', '--color-status-error: ')),
        isSkinCssText(css.replace('#14202b', 'url(javascript:x)')),
      ];
    },
    expected: [false, false, false, false, false],
  },
  {
    name: 'the_editor_warns_below_three_to_one_against_the_base',
    actual: () => [
      contrastWarning(LIGHT, 'accent'),
      contrastWarning(DARK, 'accent'),
      contrastWarning(LIGHT, 'fg'),
      contrastWarning(LIGHT, 'border'),
    ],
    expected: ['Kontrast zum Grund 1,6 : 1', 'Kontrast zum Grund 1,4 : 1', null, null],
  },
  {
    name: 'the_light_accent_and_the_amber_text_reach_four_and_a_half_to_one_on_white',
    actual: () => [
      contrastRatio('#ffffff', '#a8461f') >= 4.5,
      contrastRatio('#8a5700', '#ffffff') >= 4.5,
    ],
    expected: [true, true],
  },
];

let failed = 0;
for (const testCase of CASES) {
  const actual: string = JSON.stringify(testCase.actual());
  const expected: string = JSON.stringify(testCase.expected);
  if (actual === expected) {
    console.log(`PASS ${testCase.name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${testCase.name}\n  erwartet ${expected}\n  erhalten ${actual}`);
  }
}
if (failed > 0) {
  throw new Error(`${String(failed)} Fälle fehlgeschlagen`);
}
