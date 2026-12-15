import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { everyWhileVisible } from './timers';

let hidden = false;
const setHidden = (v: boolean) => {
  hidden = v;
  document.dispatchEvent(new Event('visibilitychange'));
};

describe('everyWhileVisible', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    hidden = false;
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });
  });
  afterEach(() => vi.useRealTimers());

  it('runs on every tick while the window is visible', () => {
    const fn = vi.fn();
    const stop = everyWhileVisible(fn, 1000);
    vi.advanceTimersByTime(3000);
    expect(fn).toHaveBeenCalledTimes(3);
    stop();
  });

  it('skips ticks while hidden and catches up once when shown', () => {
    const fn = vi.fn();
    const stop = everyWhileVisible(fn, 1000);
    setHidden(true);
    vi.advanceTimersByTime(10_000);
    expect(fn).not.toHaveBeenCalled();
    setHidden(false);
    expect(fn).toHaveBeenCalledTimes(1);
    stop();
  });

  it('stops for good, and forgets the visibility listener, when cancelled', () => {
    const fn = vi.fn();
    const stop = everyWhileVisible(fn, 1000);
    stop();
    vi.advanceTimersByTime(5000);
    setHidden(true);
    setHidden(false);
    expect(fn).not.toHaveBeenCalled();
  });
});
