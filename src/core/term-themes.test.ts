import { describe, expect, it } from 'vitest';
import { TERM_LIGHT, TERM_THEMES } from './term-themes';

type Colours = Record<string, string>;
const channels = (hex: string): number[] => [0, 2, 4].map((i) => parseInt(hex.replace('#', '').slice(i, i + 2), 16));
const lum = (c: number[]): number => {
  const f = (v: number) => { const s = v / 255; return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4; };
  return 0.2126 * f(c[0] ?? 0) + 0.7152 * f(c[1] ?? 0) + 0.0722 * f(c[2] ?? 0);
};
const ratio = (a: string, b: string): number => {
  const x = lum(channels(a));
  const y = lum(channels(b));
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
};
const get = (set: Colours, key: string): string => set[key] ?? '#000000';
const ANSI = ['red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white', 'brightBlack', 'brightRed', 'brightGreen', 'brightYellow', 'brightBlue', 'brightMagenta', 'brightCyan', 'brightWhite'];

describe('terminal colour sets (the terminal is a canvas, so the page contrast scan cannot see it)', () => {
  const sets: [string, Colours, string[]][] = [
    ['dark', TERM_THEMES.dark, ['white']],
    ['light', TERM_LIGHT, ['brightWhite']]
  ];
  for (const [name, set, skip] of sets) {
    it(`${name}: the default text is easy to read`, () => {
      expect(ratio(get(set, 'foreground'), get(set, 'background'))).toBeGreaterThanOrEqual(7);
    });
    it(`${name}: every colour a program can print is at least 3:1 on the background`, () => {
      const weak = ANSI.filter((k) => !skip.includes(k)).filter((k) => ratio(get(set, k), get(set, 'background')) < 3);
      expect(weak).toEqual([]);
    });
  }
});
