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

// Pictures in the chat (docs/specs/chat-ux.md "The page"): progress card while painting, strip with all versions, save, technology behind ⓘ. The words put into the message box are the ones picture.py understands (`wanted_start`, tested in test_picture.py).
(() => {
  if (window.__chatPictures) return;
  window.__chatPictures = true;

  const WORDS = {
    en: { original: 'original', from: 'Go on from here', back: (n) => `Take the picture ${n} version${n > 1 ? 's' : ''} back and `, first: 'Take the original and ', change: 'Change something', save: 'Save', info: 'Details', left: (n) => `about ${n} min left`, soon: 'any moment now', newest: 'newest picture', versions: 'Versions of this picture' },
    de: { original: 'Original', from: 'Hier weitermachen', back: (n) => `Nimm das Bild ${n} Version${n > 1 ? 'en' : ''} zurück und `, first: 'Nimm das Original und ', change: 'Etwas ändern', save: 'Speichern', info: 'Details', left: (n) => `noch etwa ${n} Min.`, soon: 'gleich fertig', newest: 'neuestes Bild', versions: 'Versionen dieses Bildes' },
  };
  const words = () => WORDS[(localStorage.locale || document.documentElement.lang || navigator.language || 'en').slice(0, 2)] || WORDS.en;
  const START = new RegExp(`^(?:${Object.values(WORDS).map((w) => w.first.trim()).join('|')}|Take the picture \\d+ versions? back and|Nimm das Bild \\d+ Version(?:en)? zurück und)\\s*`);
  const OWN_TOOLS = /\b(?:make_picture|change_picture)\b/;
  const PAINTING = /(?:ready around|fertig etwa um) (\d\d):(\d\d)/;
  const STEP = /\((?:step|Schritt) (\d+) (?:of|von) (\d+)\)/;

  const el = (tag, data, text) => {
    const e = document.createElement(tag);
    if (data) e.dataset[data] = '';
    if (text !== undefined) e.textContent = text;
    return e;
  };
  const button = (data, text, on) => {
    const b = el('button', data, text);
    b.type = 'button';
    b.addEventListener('click', on);
    return b;
  };
  const answers = () => [...document.querySelectorAll('div[id^="message-"]')].filter((m) => m.querySelector('#response-content-container'));
  const picturesIn = (m) => [...m.querySelectorAll('.chat-assistant button:not([data-ux-thumb]) > img')].filter((i) => !i.closest('#response-content-container'));

  // Files need the login of the page: the picture is fetched with it and shown from memory
  const kept = new Map();
  // only this server's own files: the login goes along
  const address = (u) => (/^[\w-]+$/.test(u) ? `/api/v1/files/${u}/content` : /^\/api\/v1\/files\/[\w-]+\/content$/.test(u) ? u : null);
  function picture(u) {
    if (!kept.has(u)) {
      if (kept.size > 200) { const [k, v] = kept.entries().next().value; kept.delete(k); v.then((x) => x && URL.revokeObjectURL(x.url)); }
      kept.set(u, fetch(address(u), { headers: { Authorization: `Bearer ${localStorage.token}` } }).then(async (r) => {
        if (!r.ok) throw new Error(String(r.status));
        const blob = await r.blob();
        return { blob, url: URL.createObjectURL(blob) };
      }).catch(() => { kept.delete(u); return null; }));
    }
    return kept.get(u);
  }

  // The branch on the screen: the upload it began with and every picture made since
  const isPicture = (f) => f && address(String(f.url || f.id || '')) && (f.type === 'image' || String(f.content_type || '').startsWith('image/'));
  const urlOf = (f) => f.url || f.id;
  function versionsOf(chat) {
    const h = chat?.chat?.history, line = [];
    for (let m = h?.messages?.[h.currentId]; m; m = h.messages[m.parentId]) line.unshift(m);
    const pics = (role) => line.filter((m) => m.role === role).map((m) => (m.files || []).filter(isPicture).map(urlOf)).filter((x) => x.length);
    const uploads = pics('user').pop() || [];
    return { original: uploads[0] || null, made: [...new Set(pics('assistant').flat())] };
  }

  function say(start) {
    const box = document.querySelector('#chat-input');
    if (!box) return;
    const rest = (box.innerText || '').trim().replace(START, '');
    box.focus();
    document.execCommand('selectAll');
    document.execCommand('insertText', false, start + rest);
  }

  async function save(u) {
    const p = await picture(u);
    if (!p) return;
    const file = new File([p.blob], `picture-${new Date().toISOString().slice(0, 16).replace(/[T:]/g, '-')}.${p.blob.type.includes('png') ? 'png' : 'jpg'}`, { type: p.blob.type });
    // phones: into the photo app; a download would end up in "Files"
    if (window.matchMedia('(pointer:coarse)').matches && navigator.canShare?.({ files: [file] })) {
      try { await navigator.share({ files: [file] }); return; } catch (e) { if (e.name === 'AbortError') return; }
    }
    const a = el('a');
    a.href = p.url;
    a.download = file.name;
    a.click();
  }

  function thumb(u, label, current, on) {
    const w = words(), b = button('uxThumb', undefined, on);
    b.title = current ? w.newest : w.from;
    b.setAttribute('aria-label', `${label}: ${b.title}`);
    if (current) b.setAttribute('aria-current', 'true');
    const i = el('img');
    i.alt = '';
    picture(u).then((p) => { if (p) i.src = p.url; else b.dataset.uxGone = ''; });
    b.append(i, el('span', null, label));
    return b;
  }

  let shown = { key: '', busy: false, failed: 0 };
  async function strip() {
    const id = location.pathname.match(/^\/c\/([\w-]+)/)?.[1];
    const last = answers().filter((m) => picturesIn(m).length).pop();
    const all = document.querySelectorAll('[data-ux-pictures]');
    if (!id || !last) { all.forEach((x) => x.remove()); shown.key = ''; return; }
    const key = `${id} ${last.id} ${picturesIn(last).length} ${words() === WORDS.de}`;
    if (shown.busy || Date.now() - shown.failed < 10000 || (shown.key === key && last.querySelector('[data-ux-pictures]'))) return;
    shown.busy = true;
    try {
      const r = await fetch(`/api/v1/chats/${id}`, { headers: { Authorization: `Bearer ${localStorage.token}` } });
      const v = versionsOf(r.ok ? await r.json() : null), n = v.made.length;
      if (!n) shown.failed = Date.now();
      if (!n || !last.isConnected || !location.pathname.includes(id)) return;
      const w = words(), bar = el('div', 'uxPictures');
      if (n + (v.original ? 1 : 0) > 1) {
        const s = el('div', 'uxStrip');
        s.setAttribute('role', 'group');
        s.setAttribute('aria-label', w.versions);
        if (v.original) s.append(thumb(v.original, w.original, false, () => say(w.first)));
        v.made.forEach((u, i) => s.append(thumb(u, String(i + 1), i === n - 1, i === n - 1 ? () => picturesIn(last).pop()?.click() : () => say(w.back(n - 1 - i)))));
        bar.append(s);
      }
      const acts = el('div', 'uxActs');
      acts.append(button('uxChange', w.change, () => document.querySelector('#chat-input')?.focus()), button('uxSave', w.save, () => save(v.made[n - 1])));
      bar.append(acts);
      document.querySelectorAll('[data-ux-pictures]').forEach((x) => x.remove());
      last.querySelector('#response-content-container').before(bar);
      const s = bar.querySelector('[data-ux-strip]');
      if (s) s.scrollLeft = s.scrollWidth;
      atEnd();
      shown.key = key;
    } catch (e) {
      shown.failed = Date.now(); // the picture itself is still there
    } finally {
      shown.busy = false;
    }
  }

  // Minutes until a clock time in Zurich (the server writes its own time)
  function minutesTo(h, m) {
    const [a, b] = new Date().toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit', timeZone: 'Europe/Zurich' }).split(':').map(Number);
    const d = (h * 60 + m - a * 60 - b + 1440) % 1440;
    return d > 720 ? 0 : d;
  }

  const begun = new Map();
  function card(m) {
    const line = m.querySelector('.status-description'), text = line?.querySelector('.shimmer') ? line.textContent.trim() : '';
    const time = text.match(PAINTING);
    let c = m.querySelector('[data-ux-card]');
    line?.closest('div.w-full.flex-col')?.toggleAttribute('data-ux-hide', Boolean(time) || (picturesIn(m).length > 0 && !line.querySelector('.shimmer')));
    if (!time) { c?.remove(); return; }
    const de = /fertig etwa um/.test(text), w = WORDS[de ? 'de' : 'en'], step = text.match(STEP);
    const left = minutesTo(Number(time[1]), Number(time[2]));
    const b = begun.get(m.id) || { at: Date.now(), done: 0 };
    begun.set(m.id, b);
    const gone = (Date.now() - b.at) / 6e4;
    // never backwards, never full before it is
    b.done = Math.max(b.done, Math.min(0.95, step ? (Number(step[1]) - 1) / Number(step[2]) : 0, 0.95), Math.min(0.95, gone / Math.max(0.5, gone + left)));
    if (!c) {
      c = el('div', 'uxCard');
      const bar = el('div', 'uxBar');
      bar.setAttribute('role', 'progressbar');
      bar.append(el('i'));
      c.append(el('div', 'uxTitle'), bar, el('div', 'uxLeft'));
      m.querySelector('#response-content-container').before(c);
    }
    const title = text.split(/\s*\((?:step|Schritt) |, (?:ready|fertig) /)[0], set = (q, t) => { const e = c.querySelector(q); if (e.textContent !== t) e.textContent = t; };
    set('[data-ux-title]', step ? `${title} · ${de ? 'Schritt' : 'step'} ${step[1]} ${de ? 'von' : 'of'} ${step[2]}` : title);
    set('[data-ux-left]', `${time[0]}, ${left ? w.left(left) : w.soon}`);
    const bar = c.querySelector('[data-ux-bar]'), pct = Math.round(b.done * 100);
    bar.setAttribute('aria-valuenow', String(pct));
    bar.setAttribute('aria-label', title);
    bar.firstChild.style.width = `${Math.max(4, pct)}%`;
  }

  // Tool and speed line behind ⓘ
  function details(m) {
    const box = m.querySelector('#response-content-container');
    for (const t of box.querySelectorAll('div.py-0\\.5')) if (OWN_TOOLS.test(t.textContent)) t.setAttribute('data-ux-tech', '');
    for (const e of box.querySelectorAll('p > em:only-child')) {
      if (!e.textContent.startsWith('⏱')) continue;
      e.parentElement.setAttribute('data-ux-tech', '');
      const line = e.parentElement.previousElementSibling;
      if (line?.tagName === 'HR') line.setAttribute('data-ux-tech', '');
    }
    const row = m.querySelector('.buttons:has(.copy-response-button)');
    if (!row || !box.querySelector('[data-ux-tech]') || row.querySelector('[data-ux-info]')) return;
    const b = button('uxInfo', 'ⓘ', () => b.setAttribute('aria-pressed', String(m.toggleAttribute('data-ux-details'))));
    b.dataset.uxDots = '';
    b.className = row.querySelector('.copy-response-button').className.replace('copy-response-button', '').trim();
    b.title = words().info;
    b.setAttribute('aria-label', words().info);
    b.setAttribute('aria-pressed', String(m.hasAttribute('data-ux-details')));
    row.insertBefore(b, [...row.children].find((c) => c.querySelector('time')) || null);
  }

  // A chat opens at its newest picture and stays there while pictures load, until the person scrolls
  let stay = '';
  const letGo = () => { stay = ''; };
  for (const e of ['wheel', 'touchmove', 'mousedown']) document.addEventListener(e, (x) => { if (x.target.closest?.('#messages-container')) letGo(); }, { capture: true, passive: true });
  document.addEventListener('keydown', (e) => { if (['PageUp', 'ArrowUp', 'Home'].includes(e.key)) letGo(); }, true);
  const atEnd = () => {
    const box = document.querySelector('#messages-container');
    if (box && stay && stay === location.pathname) box.scrollTop = box.scrollHeight;
  };
  document.addEventListener('load', (e) => { if (e.target.tagName === 'IMG') atEnd(); }, true);
  let path = '';
  function opened() {
    if (location.pathname === path) return;
    path = location.pathname;
    stay = path.startsWith('/c/') && !/message/i.test(location.search + location.hash) ? path : '';
  }

  function look() {
    opened();
    const box = document.querySelector('#messages-container');
    // sending a message brings one back to the end
    if (box && box.scrollHeight - box.scrollTop - box.clientHeight < 40) stay = location.pathname;
    const all = answers();
    all.forEach(details);
    all.forEach((m, i) => { if (i === all.length - 1 || m.querySelector('[data-ux-card]') || picturesIn(m).length) card(m); });
    strip();
    atEnd();
  }

  let due = 0;
  const later = () => { if (!due) due = setTimeout(() => { due = 0; look(); }, 200); };
  new MutationObserver(later).observe(document.documentElement, { childList: true, subtree: true, characterData: true });
  setInterval(() => { if (document.querySelector('[data-ux-card]')) look(); }, 5000);
  later();
})();

// "Help" in the side menu, below the entries of Open WebUI: the guide in the wiki (same login). Looks like the entry above it because it uses its classes.
(() => {
  if (window.__helpEntry) return;
  window.__helpEntry = true;

  const GUIDE = 'https://wiki.holy-grail.ch/ai/guide/';
  const SVG = 'http://www.w3.org/2000/svg';

  function icon() {
    const s = document.createElementNS(SVG, 'svg');
    for (const [k, v] of Object.entries({ viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': '1.5', 'stroke-linecap': 'round', class: 'size-4', 'aria-hidden': 'true' })) s.setAttribute(k, v);
    for (const d of ['M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Z', 'M9.6 9.4a2.5 2.5 0 1 1 3.6 2.3c-.8.4-1.2.9-1.2 1.8', 'M12 16.6v.1']) {
      const p = document.createElementNS(SVG, 'path');
      p.setAttribute('d', d);
      s.append(p);
    }
    return s;
  }

  function put() {
    const list = document.querySelector('#sidebar #pinned-menu-items-list');
    const like = list?.querySelector('[data-id="newChat"]'), link = like?.querySelector('a');
    if (!link || list.parentElement.querySelector('[data-ux-help]')) return;
    const text = /^de/.test(localStorage.locale || document.documentElement.lang || navigator.language || '') ? 'Hilfe' : 'Help';
    const box = document.createElement('div'), a = document.createElement('a'), pic = document.createElement('div'), word = document.createElement('div');
    box.dataset.uxHelp = '';
    box.className = like.className;
    a.className = link.className;
    a.href = GUIDE;
    a.target = '_blank';
    a.rel = 'noopener noreferrer';
    a.draggable = false;
    pic.className = link.children[0]?.className || '';
    word.className = link.querySelector('div > div')?.className || '';
    word.textContent = text;
    pic.append(icon());
    a.append(pic, word);
    box.append(a);
    list.after(box);
  }

  let due = 0;
  const later = () => { if (!due) due = setTimeout(() => { due = 0; put(); }, 200); };
  new MutationObserver(later).observe(document.documentElement, { childList: true, subtree: true });
  later();
})();
