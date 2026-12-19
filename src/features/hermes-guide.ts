/* Settings' Hermes Agent page: a setup guide with one button that installs Hermes through the in-app
 * installer (no confirm step: the click is the consent, and the log still shows exactly what runs). */
import { $, agent, copy, hooks } from '../app';
import { Installer } from './installer';
import { everyWhileVisible } from '../core/timers';

function sync() {
  const st = $('hermesGuideState');
  const btn = $('hermesAdd') as HTMLButtonElement | null;
  if (!st || !btn) return;
  const a = agent('hermes');
  if (!a) {
    st.textContent = 'Hermes Agent is missing from your agents.json. Reload agents, or restore the default config.';
    btn.hidden = true;
  } else if (a.available) {
    st.textContent = '✓ Hermes Agent is installed and ready.';
    st.dataset.ready = '1';
    btn.hidden = true;
  } else {
    st.textContent = 'Hermes Agent is not installed yet.';
    delete st.dataset.ready;
    btn.hidden = false;
  }
}

hooks.boot.push(() => {
  const sec = $('hermesGuide');
  if (!sec) return;
  $('hermesAdd').addEventListener('click', () => Installer.open('hermes', { auto: true }));
  sec.addEventListener('click', (e) => {
    const b = (e.target as Element).closest('[data-copy-cmd]') as HTMLElement | null;
    if (b) copy(b.dataset.copyCmd);
  });
  sync();
  everyWhileVisible(sync, 4000);
});
