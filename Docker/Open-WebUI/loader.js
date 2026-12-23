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
#ai-status-pill[data-state=busy],#ai-status-pill[data-state=switching],#ai-status-pill[data-state=image]{border-color:#eab308}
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
#ai-status-panel .note{margin-top:8px;font-size:11px;color:#888}
#ai-status-panel .hint{margin:-3px 0 6px;font-size:11px;color:#888}
#ai-status-panel .stack{display:flex;height:8px;border-radius:4px;background:rgba(127,127,127,.25);margin:3px 0 4px;overflow:hidden}
#ai-status-panel .stack>i{display:block;height:100%}
#ai-status-panel .stack .p{background:#3b82f6}
#ai-status-panel .stack .m{background:#a855f7}
#ai-status-panel .legend{font-size:12px;margin-bottom:2px}
#ai-status-panel .legend span{display:inline-block;white-space:nowrap;margin-right:10px}
#ai-status-panel .legend b{display:inline-block;width:8px;height:8px;border-radius:2px;margin-right:4px}
#ai-status-pill .s{display:none}
#ai-status-pill:focus,#ai-status-panel button:focus{outline:none}
#ai-status-pill:focus-visible,#ai-status-panel button:focus-visible{outline:2px solid #3b82f6;outline-offset:2px}
#ai-status-pill,#ai-status-panel button{-webkit-tap-highlight-color:transparent}
#ai-status-panel .close{display:none;position:absolute;top:6px;right:8px;width:32px;height:32px;border:0;border-radius:16px;background:transparent;color:inherit;font-size:20px;line-height:1;cursor:pointer}
#ai-status-backdrop{display:none}
@media (max-width:640px){
#ai-status-pill{top:calc(env(safe-area-inset-top,0px) + 52px);left:auto;right:8px;transform:none;padding:3px 9px;font-size:12px;background:#fff}
.dark #ai-status-pill{background:#1e1e1e}
#ai-status-pill.in-nav{position:static;transform:none;flex:none;align-self:center;margin:0 6px 0 2px}
#ai-status-pill .f{display:none}
#ai-status-pill .s{display:inline}
#ai-status-panel{top:auto;left:0;right:0;bottom:0;transform:none;width:auto;max-width:none;max-height:75vh;overflow-y:auto;border-radius:16px 16px 0 0;padding:34px 16px calc(14px + env(safe-area-inset-bottom,0px));z-index:62;background:#fff}
.dark #ai-status-panel{background:#1e1e1e}
#ai-status-panel .close{display:block}
#ai-status-backdrop{position:fixed;inset:0;z-index:61;background:rgba(0,0,0,.45)}
#ai-status-backdrop[data-open=true]{display:block}
}`;

  let pill, panel, backdrop, timer = null, last = null, failed = false;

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

  function mins(s) {
    return s < 60 ? '<1 min' : `~${Math.round(s / 60)} min`;
  }

  // [full text, compact text for narrow screens]
  function pillText(d) {
    if (!d) return ['⚪ status unavailable', '⚪ n/a'];
    if (d.mine && d.mine.position > 0) return [`⏳ you're #${d.mine.position}, ${mins(d.mine.wait_s)}`, `⏳ #${d.mine.position} ${mins(d.mine.wait_s)}`];
    switch (d.state) {
      case 'free': return ['🟢 free', '🟢 free'];
      case 'busy': return [`🟡 busy: ${d.running} running, ${d.waiting} waiting`, `🟡 busy ${d.running}+${d.waiting}`];
      case 'benchmark': return ['🔴 benchmark running', '🔴 bench'];
      case 'switching': return ['🔄 switching model', '🔄 switch'];
      case 'image': return [d.waiting ? `🎨 image being made, ${d.waiting} waiting` : '🎨 image being made', '🎨 image'];
      case 'offline': return ['⚪ AI not answering', '⚪ off'];
      default: return ['⚪ status unavailable', '⚪ n/a'];
    }
  }

  // Only worth showing when a message would wait now (3 answers run side by side)
  function worthShowing(d) {
    if (!d) return false;
    return (d.mine?.position || 0) > 0 || d.waiting > 0 || d.running >= 3 || ['image', 'switching', 'benchmark', 'offline'].includes(d.state);
  }

  function show() {
    pill.hidden = !onChatPage() || (panel.hidden && !worthShowing(failed ? null : last));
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

  function ramBar(r) {
    const f = document.createDocumentFragment();
    f.append(row('RAM', `${r.total_gib} GB`));
    const b = el('div', 'stack');
    for (const [cls, gb] of [['p', r.programs_gib], ['m', r.cache_gib]]) {
      const i = el('i', cls);
      i.style.width = `${Math.max(0, Math.min(100, (100 * gb) / r.total_gib))}%`;
      b.append(i);
    }
    f.append(b);
    const lg = el('div', 'legend');
    const item = (cls, text) => { const x = el('span'); const sw = el('b'); sw.style.background = cls; x.append(sw, text); return x; };
    lg.append(item('#3b82f6', `programs ${r.programs_gib} GB`), item('#a855f7', `model data ${r.cache_gib} GB`), item('rgba(127,127,127,.5)', `free ${r.free_gib} GB`));
    f.append(lg);
    f.append(el('div', 'note', 'model data = AI models kept in RAM for speed (the system file cache; given back automatically when programs need memory)'));
    return f;
  }

  function closePanel() {
    panel.hidden = true;
    pill.setAttribute('aria-expanded', 'false');
    backdrop.dataset.open = 'false';
    show();
  }

  function renderPanel(d) {
    panel.replaceChildren();
    const x = el('button', 'close', '×');
    x.type = 'button';
    x.setAttribute('aria-label', 'Close');
    x.addEventListener('click', closePanel);
    panel.append(x);
    if (!d) {
      panel.append(row('State', 'status unavailable'), el('div', 'note', 'The chat works as usual; only this status cannot be read right now.'));
      return;
    }
    const state = { free: 'free', busy: 'busy', benchmark: 'benchmark running', switching: 'switching model', image: 'image being made (chats wait)', offline: 'AI not answering' }[d.state] || d.state;
    panel.append(row('State', state));
    panel.append(row('Queue', `${d.running} running, ${d.waiting} waiting`));
    panel.append(row('Wait for a new request', d.state === 'free' ? 'none' : wait(d.wait_s)));
    if (d.mine) {
      const m = d.mine, parts = [];
      if (m.position > 0) parts.push(`#${m.position} in line, ${mins(m.wait_s)} (rough)`);
      if (m.running > 0) parts.push(`${m.running} running`);
      panel.append(row('Your requests', parts.length ? parts.join(', ') : 'none'));
    }
    let model = d.model ? (d.model === d.model_id ? d.model : `${d.model} (${d.model_id})`) : 'none loaded';
    panel.append(row('Model', model));
    if (d.switching_to) panel.append(row('Switching to', d.switching_to));
    panel.append(row('Work', d.work || 'none'));
    if (d.benchmark_series && d.state !== 'benchmark') panel.append(row('Benchmark series', 'active, may start any time'));
    if (d.speed) panel.append(row('Speed', `reads ${Math.round(d.speed.read_tok_s)} tok/s, writes ${d.speed.write_tok_s} tok/s`));
    if (d.gpu) {
      panel.append(bar('GPU load', `${Math.round(d.gpu.load_pct)} %`, d.gpu.load_pct));
      if (d.gpu.vram_used_gib > 0.9 * d.gpu.vram_total_gib && d.gpu.load_pct < 50) panel.append(el('div', 'hint', 'low because the GPU waits for model parts in RAM'));
      panel.append(bar('GPU memory', `${d.gpu.vram_used_gib} of ${d.gpu.vram_total_gib} GB`, (100 * d.gpu.vram_used_gib) / d.gpu.vram_total_gib));
    }
    if (d.cpu_pct !== null && d.cpu_pct !== undefined) {
      panel.append(bar(d.cpu_cores ? `CPU ${d.cpu_cores} cores` : 'CPU', `${Math.round(d.cpu_pct)} %`, d.cpu_pct));
      if (d.cpu_cores) panel.append(el('div', 'hint', 'AI uses one thread per physical core'));
    }
    if (d.ram) panel.append(ramBar(d.ram));
    panel.append(el('div', 'note', 'Counts only, no names, no chat content; "Your requests" is shown only to you. Chats go before background jobs, turns rotate between people. Wait times are rough. Updates every 5 s.'));
  }

  function render() {
    const d = failed ? null : last;
    const [full, short] = pillText(d);
    pill.replaceChildren(el('span', 'f', full), el('span', 's', short));
    backdrop.dataset.open = String(!panel.hidden);
    pill.dataset.state = d ? d.state : 'unavailable';
    if (!panel.hidden) renderPanel(d);
    show();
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

  // Phones: the pill sits inside the header row between title and right icons, so it can never cover content; elsewhere (or no header found) it stays fixed
  function place() {
    const sb = document.getElementById('sidebar-toggle-button');
    const center = window.matchMedia('(max-width:640px)').matches && sb ? sb.closest('nav')?.querySelector('.flex-1.min-w-0') : null;
    if (center) {
      if (pill.previousElementSibling !== center) center.after(pill);
      pill.classList.add('in-nav');
    } else if (pill.classList.contains('in-nav') || pill.parentElement !== document.body) {
      pill.classList.remove('in-nav');
      document.body.append(pill);
    }
  }

  function schedule() {
    place();
    const want = document.visibilityState === 'visible' && onChatPage();
    if (!onChatPage()) closePanel();
    show();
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
    backdrop = el('div');
    backdrop.id = 'ai-status-backdrop';
    backdrop.addEventListener('click', closePanel);
    pill.addEventListener('click', (e) => {
      e.stopPropagation();
      panel.hidden = !panel.hidden;
      pill.setAttribute('aria-expanded', String(!panel.hidden));
      render();
    });
    panel.addEventListener('click', (e) => e.stopPropagation());
    document.addEventListener('click', closePanel);
    document.addEventListener('keydown', (e) => { if (e.key === 'Escape') closePanel(); });
    document.addEventListener('visibilitychange', schedule);
    document.body.append(pill, backdrop, panel);
    render();
    schedule();
    // SvelteKit navigates without a page load: re-check the page every second (no request)
    setInterval(schedule, 1000);
    let queued = false;
    new MutationObserver(() => {
      if (queued) return;
      queued = true;
      requestAnimationFrame(() => { queued = false; place(); });
    }).observe(document.body, { childList: true, subtree: true });
  }

  if (document.body) start();
  else document.addEventListener('DOMContentLoaded', start);
})();

// Calmer chat page: marks for custom.css (newest answer, rare icons) and the "…" button. By structure, not by text: works in every language.
(() => {
  if (window.__calmChat) return;
  window.__calmChat = true;

  const OFTEN = '.copy-response-button, [id^="speak-button"], .regenerate-response-button, .regenerate-response-button ~ button, img';

  function moreButton(row) {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.uxDots = '';
    b.setAttribute('aria-label', 'More');
    b.textContent = '…';
    b.addEventListener('click', () => row.toggleAttribute('data-ux-open'));
    return b;
  }

  function mark() {
    const answers = [...document.querySelectorAll('div[id^="message-"]')].filter((m) => m.querySelector('#response-content-container'));
    answers.forEach((m, i) => {
      m.setAttribute('data-ux', '');
      m.toggleAttribute('data-ux-old', i < answers.length - 1);
      const row = m.querySelector('.buttons:has(.copy-response-button)');
      if (!row) return;
      let rare = 0;
      for (const part of row.children) {
        const hide = part.matches('div, button') && !part.dataset.uxDots && (part.matches('button') || part.querySelector('button')) && !part.matches(OFTEN) && !part.querySelector(OFTEN);
        if (hide && !('uxDots' in part.dataset)) rare += 1;
        if (!('uxDots' in part.dataset)) part.toggleAttribute('data-ux-more', hide);
      }
      const dots = row.querySelector('[data-ux-dots]');
      if (!rare) { dots?.remove(); return; }
      const b = dots || moreButton(row);
      // looks and hides like the copy button beside it (old answers show icons only on hover)
      const look = row.querySelector('.copy-response-button').className.replace('copy-response-button', '').trim();
      if (b.className !== look) b.className = look;
      if (!dots) row.insertBefore(b, [...row.children].find((c) => c.querySelector('time')) || null);
    });
  }

  let due = 0;
  const later = () => { if (!due) due = setTimeout(() => { due = 0; mark(); }, 150); };
  new MutationObserver(later).observe(document.documentElement, { childList: true, subtree: true });
  later();
})();
