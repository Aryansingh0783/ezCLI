/* How many lines of output each terminal keeps to scroll back through. Every line costs memory in every open session
 * (about 40 MB for a full 20,000-line buffer), so the default is 10,000 and the choices are a short list. */
export const SCROLLBACK_CHOICES = [2000, 5000, 10000, 20000, 50000];
export const DEFAULT_SCROLLBACK = 10000;

/** A saved value, or the default when it is missing or not one of the choices. */
export function pickScrollback(saved: unknown): number {
  const n = Number(saved);
  return SCROLLBACK_CHOICES.includes(n) ? n : DEFAULT_SCROLLBACK;
}
