/* The terminal's colours. The terminal draws on a canvas, so the page-contrast scanner cannot see it; these sets are
 * checked in term-themes.test.ts instead. */

export const TERM_THEMES: Record<'dark' | 'light', Record<string, string>> = {
  dark: {
    background: '#15171d',
    foreground: '#d5d9e4',
    cursor: '#7cff3f',
    cursorAccent: '#15171d',
    selectionBackground: 'rgba(255,255,255,0.22)',
    selectionInactiveBackground: 'rgba(255,255,255,0.12)',
    black: '#2b2f3a',
    red: '#f7768e',
    green: '#9ece6a',
    yellow: '#e0af68',
    blue: '#7aa2f7',
    magenta: '#bb9af7',
    cyan: '#7dcfff',
    white: '#a9b1d6',
    brightBlack: '#6b7285',
    brightRed: '#ff899d',
    brightGreen: '#b9f27c',
    brightYellow: '#ffc777',
    brightBlue: '#8db0ff',
    brightMagenta: '#c7a9ff',
    brightCyan: '#a4daff',
    brightWhite: '#eef1fa'
  },
  light: {
    background: '#ffffff',
    foreground: '#1d1d20',
    cursor: '#368f06',
    cursorAccent: '#ffffff',
    selectionBackground: 'rgba(54,143,6,0.18)',
    black: '#1d1d20',
    red: '#c04747',
    green: '#2e8b57',
    yellow: '#966600',
    blue: '#2d6cb0',
    magenta: '#7a48cf',
    cyan: '#1f7f7a',
    white: '#63636b',
    brightBlack: '#8b8b95',
    brightRed: '#a13a3a',
    brightGreen: '#2f6a44',
    brightYellow: '#7a5200',
    brightBlue: '#1f5590',
    brightMagenta: '#5f34a8',
    brightCyan: '#14615d',
    brightWhite: '#1d1d20'
  }
};

// The terminal pane is always a dark surface, in the light themes too (see
// reference.css), so it always uses the dark colour set. The light set draws
// dark text, which is unreadable on that pane.
export const TERM_LIGHT = TERM_THEMES.light;
TERM_THEMES.light = TERM_THEMES.dark;
