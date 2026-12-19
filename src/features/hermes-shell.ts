/* The sidebar as Hermes Desktop lays it out: a global rail of icon buttons beside the chat sidebar
 * (wordmark, New chat, search, projects and sessions). The rows are only regrouped, never rebuilt, so
 * every listener stays attached. Outside the Hermes palettes both groups are `display: contents`,
 * which leaves the one-column sidebar exactly as it was. */
import { hooks } from '../app';
import { RailSessions, chatsOnly } from './calm';

/** Global destinations (Brain, Models, Settings, …) and the account go to the rail; everything else
 *  (New chat, search, projects, sessions, Open folder) stays in the chat sidebar. */
export const toRail = (el: Element) =>
  el.id === 'railAccount' || (el.classList.contains('rail-btn') && !el.classList.contains('rail-add'));

function mount() {
  const rail = document.querySelector('.rail');
  if (!rail || rail.querySelector(':scope > .rail-panel')) return;
  const panel = document.createElement('div');
  panel.className = 'rail-panel';
  const icons = document.createElement('div');
  icons.className = 'rail-icons';
  const mark = document.createElement('div');
  mark.className = 'rail-wordmark';
  mark.innerHTML =
    `<span class="rail-wordmark-text"><span class="rail-wordmark-name">${document.querySelector('.loop-mark')?.outerHTML.replace('mark-img ', '') ?? ''}loop</span><span class="rail-wordmark-sub">// with Hermes Agent</span></span>`;
  panel.append(mark);
  const place = (el: Element) => (toRail(el) ? icons : panel).append(el);
  for (const el of [...rail.children]) place(el);
  // panel first: without the Hermes grid the rows keep their old order
  rail.append(panel, icons);
  // rows mounted later (a module that adds its button after boot) join the right group
  new MutationObserver((records) => {
    for (const r of records)
      for (const n of r.addedNodes) if (n instanceof Element && n !== panel && n !== icons) place(n);
  }).observe(rail, { childList: true });
}

/** The chat list and the search box follow the palette: every chat in the Hermes look, the active
 *  folder's sessions otherwise. */
function syncChats() {
  const all = chatsOnly();
  const search = document.querySelector('.rail-search-in');
  if (search instanceof HTMLInputElement) search.placeholder = all ? 'Search chats' : 'Search this project';
  RailSessions.render();
}

hooks.boot.push(mount, () => {
  syncChats();
  new MutationObserver(syncChats).observe(document.documentElement, { attributes: true, attributeFilter: ['data-palette'] });
});
