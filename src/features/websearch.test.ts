import assert from 'node:assert/strict';
import { test, vi } from 'vitest';

/** The module under test with stand-ins for what the app provides. */
async function load({ prefs = {} }: { prefs?: Record<string, unknown> } = {}) {
  const calls: [string, unknown][] = [];
  vi.resetModules();
  vi.doMock('../app', () => ({
    prefs,
    hooks: { tabs: [], view: [], boot: [], idle: [] },
    T: {},
    toast() {},
    savePrefs() {},
    active: () => null,
    agent: () => null,
    confirmDialog: async () => false,
    effortLabel: () => '',
    pick: async () => null,
    restartSession: async () => false,
    sendText: async () => {},
    sleep: async () => {},
    invoke: async (name: string, args: unknown) => {
      calls.push([name, args]);
      
      return null;
    }
  }));
  vi.doMock('../late', () => ({ late: {} }));
  return (await import('./websearch')).WebSearch as any;
}
const W = await load();
const session = (...texts) => ({ chat: { turns: texts.map((text) => ({ text })) } });

test('every tool line is recognised, including BROWSE and KNOW', async () => {
  for (const k of ['SEARCH', 'BROWSE', 'SKILL', 'RUN', 'LIST', 'READ', 'KNOW', 'IMAGE', 'VIDEO']) assert.equal(W.request(`${k}: something here`).kind, k);
  assert.equal(W.request('IMAGE: <description>'), null);
  assert.deepEqual({ ...W.request('browse: https://example.com/a') }, { kind: 'BROWSE', arg: 'https://example.com/a' });
});

test('the dressing small models add around a tool line is tolerated', async () => {
  assert.equal(W.request('**SEARCH:** "rtx 5070 vram"').arg, 'rtx 5070 vram');
  assert.equal(W.request('`BROWSE: https://example.com`').arg, 'https://example.com');
  assert.equal(W.request('I will look that up.\n- SEARCH: tauri 2 csp').arg, 'tauri 2 csp');
});

test('an answer that only mentions a tool is not a request', async () => {
  assert.equal(W.request('Sure.\nYou can type things like\nSEARCH: weather\nand I will look.\nAnything else?'), null);
  assert.equal(W.request(`${'This is a long explanation. '.repeat(30)}\nSEARCH: x`), null);
  assert.equal(W.request('SEARCH: <query>'), null, 'the placeholder from the instructions is not a query');
  assert.equal(W.request('The answer is 4.'), null);
});

test('BROWSE only opens real web addresses', async () => {
  assert.equal(W.browseUrl('https://example.com/page).'), 'https://example.com/page');
  assert.equal(W.browseUrl('example.com/docs and read it'), 'https://example.com/docs');
  assert.equal(W.browseUrl('the tauri documentation'), '');
  assert.equal(W.browseUrl('file:///C:/secret.txt'), '');
});

test('a question that stands alone is searched as written, with nothing from earlier messages', async () => {
  const s = session('How do I merge two pandas DataFrames in Python 3.12?', 'What is the weather in Delhi tomorrow?');
  assert.equal(W.queryFor(s, 'What is the weather in Delhi tomorrow?'), 'What is the weather in Delhi tomorrow?');
});

test('a follow-up borrows only the names and numbers of the previous message', async () => {
  const s = session('Tell me about cooking rice', 'How much VRAM does the RTX 5070 have?', 'is it better than the 4070?');
  const q = W.queryFor(s, 'is it better than the 4070?');
  assert.equal(q, 'VRAM RTX 5070 is it better than the 4070?');
  assert.ok(!/rice|cooking/i.test(q));
});

test('the web is searched only when asked for unless the user chose always', async () => {
  assert.equal((await load()).mode(), 'auto');
  assert.equal((await load({ prefs: { webMode: 'always' } })).mode(), 'always');
});

test('a message that says not to use the web is recognised, and ordinary questions are not', async () => {
  for (const yes of [
    'Write a 600 word explanation of TCP. Do not search the web.',
    "don't search for this, just answer",
    'Explain DNS without searching the web',
    'answer from memory, no web search please',
    'Tell me about Rust without using the internet',
    'Do not browse, just explain',
    "Please don't look it up",
    'never google this'
  ]) assert.equal(W.noWeb(yes), true, yes);
  for (const no of [
    'What is the latest stable version of Rust?',
    'Search the web for tauri 2 csp',
    'How do I search a list in Python without a loop?',
    'Why does my browser not load this page?',
    'Is there no way to do this?',
    'How does web search ranking work?'
  ]) assert.equal(W.noWeb(no), false, no);
});

/** The module again, this time recording what is sent to the model and which backend commands run. */
async function loadPc(termMode = 'ask') {
  const calls: [string, any][] = [];
  const sent: [string, string][] = [];
  const prefs = { termMode };
  vi.resetModules();
  vi.doMock('../app', () => ({
    prefs,
    hooks: { tabs: [], view: [], boot: [], idle: [] },
    T: {},
    toast() {},
    savePrefs() {},
    renderHead() {},
    active: () => null,
    agent: () => null,
    confirmDialog: async () => false,
    effortLabel: () => '',
    pick: async () => null,
    restartSession: async () => false,
    sendText: async (_s: unknown, msg: string, note: string) => void sent.push([msg, note]),
    sleep: async () => {},
    invoke: async (name: string, args: any) => {
      calls.push([name, args]);
      if (name === 'pc_list') return 'C:/work (2 entries)\nsrc/\nREADME.md  (12 bytes)';
      if (name === 'pc_read') return 'line one\nline two';
      if (name === 'run_approved_command') return { output: 'ok', exit: 0, timedOut: false };
      return null;
    }
  }));
  vi.doMock('../late', () => ({ late: { ChatView: { apply() {} } } }));
  const W = (await import('./websearch')).WebSearch as any;
  return { W, calls, sent, prefs };
}
const asking = (kind: string, cmd: string) => ({ runAsk: { kind, cmd }, chat: { turns: [] as unknown[] }, cwd: '/work' });

test('LIST and READ are recognised, and the placeholders from the instructions are not requests', async () => {
  const { W } = await loadPc();
  assert.deepEqual({ ...W.request('LIST: C:\\Users\\me\\Downloads') }, { kind: 'LIST', arg: 'C:\\Users\\me\\Downloads' });
  assert.deepEqual({ ...W.request('**READ:** `~/notes/todo.txt`') }, { kind: 'READ', arg: '~/notes/todo.txt' });
  assert.equal(W.request('LIST: <folder path>'), null);
  assert.equal(W.request('READ: <file path>'), null);
});

test('an approved LIST reads that exact folder and tells the model what is in it', async () => {
  const { W, calls, sent } = await loadPc();
  const s = asking('LIST', 'C:/work');
  await W.decide(s, true);
  assert.deepEqual(calls, [['pc_list', { path: 'C:/work' }]]);
  assert.equal(s.runAsk, null);
  assert.match(sent[0][0], /README\.md/);
  assert.equal(sent[0][1], 'Looked in: C:/work');
});

test('an approved READ reads that exact file', async () => {
  const { W, calls, sent } = await loadPc();
  await W.decide(asking('READ', '~/notes/todo.txt'), true);
  assert.deepEqual(calls, [['pc_read', { path: '~/notes/todo.txt' }]]);
  assert.match(sent[0][0], /line one \| line two/);
});

test('a skipped request touches nothing on the PC', async () => {
  const { W, calls, sent } = await loadPc();
  for (const kind of ['LIST', 'READ', 'RUN']) await W.decide(asking(kind, 'x'), false);
  assert.deepEqual(calls, []);
  assert.equal(sent.length, 3);
  assert.match(sent[0][0], /chose not to/);
});

test('an approved RUN still runs the command in the session folder', async () => {
  const { W, calls } = await loadPc();
  await W.decide(asking('RUN', 'dir'), true);
  assert.deepEqual(calls, [['run_approved_command', { command: 'dir', cwd: '/work' }]]);
});

test('PC control is one switch: off until turned on, and the model is only told about the tools while it is on', async () => {
  const { W, prefs } = await loadPc('off');
  assert.equal(W.terminalOn(), false);
  W.setPcAccess(true);
  assert.equal(prefs.termMode, 'ask');
  assert.equal(W.terminalOn(), true);
  W.setPcAccess(false);
  assert.equal(prefs.termMode, 'off');
  assert.equal(W.terminalOn(), false);
});
