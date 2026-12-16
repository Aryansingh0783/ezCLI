import { describe, expect, it } from 'vitest';
import { DEFAULT_SCROLLBACK, SCROLLBACK_CHOICES, pickScrollback } from './scrollback';

describe('pickScrollback', () => {
  it('keeps a saved choice', () => {
    for (const n of SCROLLBACK_CHOICES) expect(pickScrollback(n)).toBe(n);
    expect(pickScrollback('5000')).toBe(5000);
  });

  it('falls back to the default for anything else', () => {
    for (const bad of [undefined, null, '', 'lots', 0, -1, 123, 1e9, NaN]) expect(pickScrollback(bad)).toBe(DEFAULT_SCROLLBACK);
  });

  it('the default is one of the choices and is half the old fixed 20,000', () => {
    expect(SCROLLBACK_CHOICES).toContain(DEFAULT_SCROLLBACK);
    expect(DEFAULT_SCROLLBACK).toBe(10000);
  });
});
