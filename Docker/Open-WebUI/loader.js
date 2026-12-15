// Usage pill on the chat pages: is the AI free or busy, rough wait, model, machine load (README "Is the AI busy?"). Data from /ai-status (Docker/AI-Status): counts only.
(() => {
  if (window.__aiStatus) return;
  window.__aiStatus = true;

  const URL_ = '/ai-status';
  const EVERY_MS = 5000;
  const css = `
#ai-status-pill{position:fixed;top:10px;left:50%;transform:translateX(-50%);z-index:60;font:500 12px/1.2 system-ui,sans-serif;padding:5px 10px;border-radius:999px;border:1px solid rgba(127,127,127,.35);background:rgba(255,255,255,.92);color:#222;cursor:pointer;white-space:nowrap;box-shadow:0 1px 4px rgba(0,0,0,.12)}
.dark #ai-status-pill{background:rgba(30,30,30,.92);color:#eee}
#ai-status-pill[data-state=free]{border-color:#22c55e}
#ai-status-pill[data-state=busy],#ai-status-pill[data-state=switching]{border-color:#eab308}
#ai-status-pill[data-state=benchmark]{border-color:#ef4444}
#ai-status-pill[data-state=unavailable],#ai-status-pill[data-state=offline]{color:#888;border-color:rgba(127,127,127,.35)}
#ai-status-panel{position:fixed;top:44px;left:50%;transform:translateX(-50%);z-index:60;width:320px;max-width:calc(100vw - 16px);font:13px/1.35 system-ui,sans-serif;padding:12px 14px;border-radius:12px;border:1px solid rgba(127,127,127,.35);background:#fff;color:#222;box-shadow:0 6px 24px rgba(0,0,0,.18)}
.dark #ai-status-panel{background:#1e1e1e;color:#eee}
#ai-status-panel[hidden]{display:none}
#ai-status-panel .r{display:flex;justify-content:space-between;gap:12px;margin:3px 0}
#ai-status-panel .k{color:#888}
#ai-status-panel .v{text-align:right}
#ai-status-panel .bar{height:6px;border-radius:3px;background:rgba(127,127,127,.25);margin:2px 0 6px;overflow:hidden}
#ai-status-panel .bar>i{display:block;height:100%;background:#3b82f6}
#ai-status-panel .note{margin-top:8px;font-size:11px;color:#888}`;

  let pill, panel, timer = null, last = null, failed = false;

  const onChatPage = () => location.pathname === '/' || location.pathname.startsWith('/c/');

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined) e.textContent = text;
    return e;
  }

  function wait(s) {
    if (!s) return 'none';
    if (s < 60) return `~${s} s (rough)`;
    return `~${Math.round(s / 60)} min (rough)`;
  }

  function pillText(d) {
    if (!d) return '⚪ status unavailable';
    switch (d.state) {
      case 'free': return '🟢 free';
      case 'busy': return `🟡 busy: ${d.running} running, ${d.waiting} waiting`;
      case 'benchmark': return '🔴 benchmark running';
      case 'switching': return '🔄 switching model';
      case 'offline': return '⚪ AI not answering';
      default: return '⚪ status unavailable';
    }
  }

  function row(k, v) {
    const r = el('div', 'r');
    r.append(el('span', 'k', k), el('span', 'v', v));
    return r;
  }

  function bar(k, v, pct) {
    const f = document.createDocumentFragment();
    f.append(row(k, v));
    const b = el('div', 'bar');
    const i = el('i');
    i.style.width = `${Math.max(0, Math.min(100, pct || 0))}%`;
    b.append(i);
    f.append(b);
    return f;
  }

  function renderPanel(d) {
    panel.replaceChildren();
    if (!d) {
      panel.append(row('State', 'status unavailable'), el('div', 'note', 'The chat works as usual; only this status cannot be read right now.'));
      return;
    }
    const state = { free: 'free', busy: 'busy', benchmark: 'benchmark running', switching: 'switching model', offline: 'AI not answering' }[d.state] || d.state;
    panel.append(row('State', state));
    panel.append(row('Queue', `${d.running} running, ${d.waiting} waiting`));
    panel.append(row('Wait for a new request', d.state === 'free' ? 'none' : wait(d.wait_s)));
    let model = d.model ? (d.model === d.model_id ? d.model : `${d.model} (${d.model_id})`) : 'none loaded';
    panel.append(row('Model', model));
    if (d.switching_to) panel.append(row('Switching to', d.switching_to));
    panel.append(row('Work', d.work || 'none'));
    if (d.benchmark_series && d.state !== 'benchmark') panel.append(row('Benchmark series', 'active, may start any time'));
    if (d.speed) panel.append(row('Speed', `reads ${Math.round(d.speed.read_tok_s)} tok/s, writes ${d.speed.write_tok_s} tok/s`));
    if (d.gpu) {
      panel.append(bar('GPU load', `${Math.round(d.gpu.load_pct)} %`, d.gpu.load_pct));
      panel.append(bar('GPU memory', `${d.gpu.vram_used_gib} of ${d.gpu.vram_total_gib} GB`, (100 * d.gpu.vram_used_gib) / d.gpu.vram_total_gib));
    }
    if (d.cpu_pct !== null && d.cpu_pct !== undefined) panel.append(bar('CPU', `${Math.round(d.cpu_pct)} %`, d.cpu_pct));
    if (d.ram) panel.append(bar('RAM', `${d.ram.used_gib} of ${d.ram.total_gib} GB`, (100 * d.ram.used_gib) / d.ram.total_gib));
    panel.append(el('div', 'note', 'Same view for everyone: counts only, no names, no chat content. Wait times are rough. Updates every 5 s.'));
  }

  function render() {
    const d = failed ? null : last;
    pill.textContent = pillText(d);
    pill.dataset.state = d ? d.state : 'unavailable';
    if (!panel.hidden) renderPanel(d);
  }

  async function refresh() {
    const ctl = new AbortController();
    const t = setTimeout(() => ctl.abort(), 4000);
    try {
      const r = await fetch(URL_, { credentials: 'same-origin', cache: 'no-store', headers: { Accept: 'application/json' }, signal: ctl.signal });
      if (!r.ok || !(r.headers.get('content-type') || '').includes('application/json')) throw new Error(String(r.status));
      last = await r.json();
      failed = false;
    } catch (e) {
      failed = true;
    } finally {
      clearTimeout(t);
    }
    render();
  }

  function schedule() {
    const want = document.visibilityState === 'visible' && onChatPage();
    pill.hidden = !onChatPage();
    if (pill.hidden) panel.hidden = true;
    if (want && timer === null) {
      refresh();
      timer = setInterval(refresh, EVERY_MS);
    } else if (!want && timer !== null) {
      clearInterval(timer);
      timer = null;
    }
  }

  function start() {
    const style = el('style');
    style.textContent = css;
    document.head.append(style);
    pill = el('button');
    pill.id = 'ai-status-pill';
    pill.type = 'button';
    pill.setAttribute('aria-label', 'AI usage status');
    pill.setAttribute('aria-expanded', 'false');
    panel = el('div');
    panel.id = 'ai-status-panel';
    panel.hidden = true;
    panel.setAttribute('role', 'dialog');
    pill.addEventListener('click', (e) => {
      e.stopPropagation();
      panel.hidden = !panel.hidden;
      pill.setAttribute('aria-expanded', String(!panel.hidden));
      render();
    });
    panel.addEventListener('click', (e) => e.stopPropagation());
    document.addEventListener('click', () => { panel.hidden = true; pill.setAttribute('aria-expanded', 'false'); });
    document.addEventListener('keydown', (e) => { if (e.key === 'Escape') panel.hidden = true; });
    document.addEventListener('visibilitychange', schedule);
    document.body.append(pill, panel);
    render();
    schedule();
    // SvelteKit navigates without a page load: re-check the page every second (no request)
    setInterval(schedule, 1000);
  }

  if (document.body) start();
  else document.addEventListener('DOMContentLoaded', start);
})();
