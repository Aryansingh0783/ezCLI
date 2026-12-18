import { describe, expect, it } from 'vitest';
import { appendLoadLog, crashPlan, hex, isCrash, LOAD_LOG_MAX, loadFailureNotice } from './crash';

const base = { agentId: 'gguf', modeId: 'gpu', modes: ['gpu', 'cpu'], alreadyFailedOver: false };

describe('crashPlan', () => {
  it('recognises the Windows access violation in both the forms the exit code arrives in', () => {
    expect(isCrash(3221225477)).toBe(true);
    expect(isCrash(-1073741819)).toBe(true);
    expect(isCrash('3221225477')).toBe(true);
    expect(hex(3221225477)).toBe('0xC0000005');
    expect(hex(-1073741819)).toBe('0xC0000005');
    expect(hex(139)).toBe('139');
  });

  it('moves a GPU crash to the CPU and says so', () => {
    const p = crashPlan({ ...base, exitCode: 3221225477 });
    expect(p.kind).toBe('failover');
    if (p.kind !== 'failover') return;
    expect(p.toMode).toBe('cpu');
    expect(p.notice).toContain('0xC0000005');
    expect(p.notice).toContain('-ngl 0');
  });

  it('fails over only once per session, so a model that crashes everywhere cannot loop', () => {
    expect(crashPlan({ ...base, exitCode: 139, alreadyFailedOver: true }).kind).toBe('advise');
  });

  it('never restarts after a crash on the CPU, and does not blame the GPU for it', () => {
    const p = crashPlan({ ...base, modeId: 'cpu', exitCode: -1073741819 });
    expect(p.kind).toBe('advise');
    if (p.kind === 'advise') expect(p.notice).toContain('not a GPU problem');
  });

  it('treats a custom mode as a GPU mode, and only advises when the agent has no CPU mode to fall back to', () => {
    expect(crashPlan({ ...base, modeId: 'my-mode', exitCode: 134 }).kind).toBe('failover');
    expect(crashPlan({ ...base, modes: ['gpu'], exitCode: 134 }).kind).toBe('advise');
  });

  it('leaves ordinary exits, user stops and other agents alone', () => {
    for (const exitCode of [0, 1, 130, 3221225786, null, undefined, 'x']) expect(crashPlan({ ...base, exitCode }).kind).toBe('none');
    expect(crashPlan({ ...base, agentId: 'ollama', exitCode: 3221225477 }).kind).toBe('none');
  });
});

describe('loadFailureNotice', () => {
  const out = "E gguf_init_from_reader: tensor 'output.weight' has invalid ggml type 143. should be in [0, 44)\nE llama_model_load: error loading model: llama_model_loader: failed to load model from C:\\\\m.gguf";
  it('explains a model file in a format llama.cpp cannot read', () => {
    const n = loadFailureNotice('gguf', 1, out);
    expect(n).toContain('ggml type 143');
    expect(n).toContain('Q4_K_M');
  });
  it('stays quiet for other agents, clean exits and other errors', () => {
    expect(loadFailureNotice('ollama', 1, out)).toBeNull();
    expect(loadFailureNotice('gguf', 0, out)).toBeNull();
    expect(loadFailureNotice('gguf', 1, 'out of memory')).toBeNull();
    // the phrase alone, without llama.cpp failing to load, is not a load failure
    expect(loadFailureNotice('gguf', 1, 'the user asked: what does invalid ggml type 143 mean?')).toBeNull();
  });
  it('keeps only the tail of the output', () => {
    expect(LOAD_LOG_MAX).toBe(8000);
    const kept = appendLoadLog('a'.repeat(LOAD_LOG_MAX), 'xyz');
    expect(kept).toHaveLength(LOAD_LOG_MAX);
    expect(kept.endsWith('axyz')).toBe(true);
    expect(appendLoadLog(undefined, 'hi')).toBe('hi');
  });
});
