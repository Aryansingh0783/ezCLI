/* A repeating timer for work that only redraws the window.
 *
 * `setInterval` keeps firing while the window is minimised or hidden, so a UI refresh every second
 * (or every half second) wakes the app, and the machine, all day for nothing. This one skips its
 * ticks while the document is hidden and runs once as soon as the window is shown again, so what
 * you see is up to date the moment you look. Do not use it for work that must go on in the
 * background (saving, sending queued messages, noticing that an agent went quiet). */
export function everyWhileVisible(fn: () => void, ms: number): () => void {
  const id = setInterval(() => {
    if (!document.hidden) fn();
  }, ms);
  const onShow = () => {
    if (!document.hidden) fn();
  };
  document.addEventListener('visibilitychange', onShow);
  return () => {
    clearInterval(id);
    document.removeEventListener('visibilitychange', onShow);
  };
}
