(function () {
  'use strict';
  const DATA = window.__TELLUMA_DATA__;
  if (!DATA) return;

  // --- 智能明暗主题引擎（系统偏好 / 同源宿主自动跟随 / 跨源 postMessage & ?theme= / HUD 手动切换） ---
  let isDark = document.documentElement.dataset.theme === 'dark';
  let manualTheme = null; // null | 'light' | 'dark'
  let themeRenderHook = null;

  function parseThemeVal(v) {
    if (typeof v !== 'string') return null;
    const s = v.trim().toLowerCase();
    if (s === 'dark' || s === 'light' || s === 'auto') return s;
    return null;
  }

  function detectUrlTheme() {
    try {
      const p = parseThemeVal(new URLSearchParams(location.search).get('theme'));
      return (p === 'dark' || p === 'light') ? p : null;
    } catch (_e) {
      return null;
    }
  }

  function detectParentTheme() {
    if (!window.parent || window.parent === window) return null;
    try {
      const doc = window.parent.document;
      const els = [doc.documentElement, doc.body];
      for (const el of els) {
        if (!el) continue;
        const attr = (
          el.getAttribute('data-theme') ||
          el.getAttribute('data-color-mode') ||
          el.getAttribute('data-bs-theme') ||
          el.getAttribute('data-mode') ||
          ''
        ).toLowerCase();
        if (attr.includes('dark')) return 'dark';
        if (attr.includes('light')) return 'light';
        if (el.classList) {
          if (el.classList.contains('dark') || el.classList.contains('theme-dark') || el.classList.contains('dark-mode')) return 'dark';
          if (el.classList.contains('light') || el.classList.contains('theme-light') || el.classList.contains('light-mode')) return 'light';
        }
      }
      if (doc.documentElement) {
        const cs = (window.parent.getComputedStyle(doc.documentElement).colorScheme || '').trim().toLowerCase();
        if (cs === 'dark' || cs === 'light') return cs;
      }
    } catch (_e) {
      // 跨源 iframe 无法读取 parent DOM，安全回退到 ?theme= / postMessage / prefers-color-scheme
    }
    return null;
  }

  function resolveAutoTheme() {
    const urlT = detectUrlTheme();
    if (urlT) return urlT;
    const parentT = detectParentTheme();
    if (parentT) return parentT;
    if (DATA.default_theme === 'dark' || DATA.default_theme === 'light') return DATA.default_theme;
    if (window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches) return 'dark';
    return 'light';
  }

  const hudThemeBtn = document.getElementById('hud-theme');
  const themeSunIco = document.getElementById('theme-sun-ico');
  const themeMoonIco = document.getElementById('theme-moon-ico');

  function applyTheme(dark) {
    isDark = Boolean(dark);
    document.documentElement.dataset.theme = isDark ? 'dark' : 'light';
    if (themeSunIco && themeMoonIco) {
      themeSunIco.style.display = isDark ? 'block' : 'none';
      themeMoonIco.style.display = isDark ? 'none' : 'block';
    }
    if (window.parent && window.parent !== window) {
      try {
        window.parent.postMessage(
          { type: 'telluma-theme-changed', theme: isDark ? 'dark' : 'light' },
          '*'
        );
      } catch (_e) {}
    }
    if (themeRenderHook) themeRenderHook();
  }

  applyTheme(resolveAutoTheme() === 'dark');

  if (hudThemeBtn) {
    hudThemeBtn.addEventListener('click', (ev) => {
      ev.currentTarget.blur();
      manualTheme = isDark ? 'light' : 'dark';
      applyTheme(manualTheme === 'dark');
    });
  }

  // 1. 监听系统 prefers-color-scheme 变化
  const colorSchemeMql = window.matchMedia ? window.matchMedia('(prefers-color-scheme: dark)') : null;
  if (colorSchemeMql) {
    const onSysChange = () => {
      if (manualTheme === null) applyTheme(resolveAutoTheme() === 'dark');
    };
    if (colorSchemeMql.addEventListener) colorSchemeMql.addEventListener('change', onSysChange);
    else if (colorSchemeMql.addListener) colorSchemeMql.addListener(onSysChange);
  }

  // 2. 同源 iframe：自动监听宿主页面 class / data-theme 切换
  if (window.parent && window.parent !== window && typeof MutationObserver !== 'undefined') {
    try {
      const pDoc = window.parent.document;
      const syncFromParent = () => {
        const pt = detectParentTheme();
        if (pt) {
          manualTheme = null;
          applyTheme(pt === 'dark');
        }
      };
      const obs = new MutationObserver(syncFromParent);
      const opts = { attributes: true, attributeFilter: ['class', 'data-theme', 'data-color-mode', 'data-bs-theme', 'data-mode', 'style'] };
      if (pDoc.documentElement) obs.observe(pDoc.documentElement, opts);
      if (pDoc.body) obs.observe(pDoc.body, opts);
    } catch (_e) {}
  }

  // 3. 跨源 iframe：支持宿主通过 postMessage({ type: 'telluma-theme', theme: 'dark'|'light'|'auto' }) 实时同步
  window.addEventListener('message', (ev) => {
    const msg = ev && ev.data;
    if (!msg || typeof msg !== 'object') return;
    if (msg.type === 'telluma-presenter') return;
    if (msg.type && msg.type !== 'telluma-theme') return;
    const t = parseThemeVal(msg.theme);
    if (!t) return;
    if (t === 'auto') {
      manualTheme = null;
      applyTheme(resolveAutoTheme() === 'dark');
    } else {
      manualTheme = t;
      applyTheme(t === 'dark');
    }
  });

  // =========================================================================
  // 离线双屏演讲者视图（#presenter）— 通过 postMessage 100% 兼容本地 file:// 打开
  // =========================================================================
  if (location.hash === '#presenter') {
    bootPresenterWindow();
    return;
  }

  function bootPresenterWindow() {
    document.documentElement.classList.add('presenter-mode');
    const stage = document.getElementById('stage');
    if (stage) stage.style.display = 'none';

    const ui = DATA.presenter_ui || {};
    const totalSteps = DATA.steps.length;
    document.title = (ui.title || 'Presenter View') + ' — ' + (DATA.title || document.title);

    const nodeById = new Map();
    for (const n of DATA.nodes) nodeById.set(n.id, n);

    const state = {
      step: 0,
      overview: false,
      endingOverview: false,
      previewAll: false,
      fontSize: 20,
      timerRunning: true,
      timerAccumSec: 0,
      timerStartedAt: performance.now(),
      connected: Boolean(window.opener && !window.opener.closed),
    };

    const shell = document.createElement('div');
    shell.id = 'presenter-shell';
    shell.innerHTML =
      '<div class="pres-topbar">' +
        '<div class="pres-left-meta">' +
          '<span id="pres-step-pill" class="pres-step-pill">01 / 01</span>' +
          '<span id="pres-chapter-pill" class="pres-chapter-pill" style="display:none"></span>' +
          '<span id="pres-overview-pill" class="pres-overview-pill" style="display:none"></span>' +
          '<span id="pres-step-title" class="pres-step-title"></span>' +
        '</div>' +
        '<div class="pres-controls-right">' +
          '<div class="pres-group">' +
            '<span id="pres-timer" class="pres-timer-val">00:00</span>' +
            '<button id="pres-timer-toggle" class="pres-icon-btn" type="button" title="Pause / Resume">⏸</button>' +
            '<button id="pres-timer-reset" class="pres-icon-btn" type="button" title="Reset">↺</button>' +
          '</div>' +
          '<div class="pres-group">' +
            '<button id="pres-font-dec" class="pres-icon-btn" type="button">A-</button>' +
            '<button id="pres-font-inc" class="pres-icon-btn" type="button">A+</button>' +
          '</div>' +
          '<div class="pres-group">' +
            '<button id="pres-theme-btn" class="pres-icon-btn" type="button"></button>' +
          '</div>' +
        '</div>' +
      '</div>' +
      '<div class="pres-body">' +
        '<div class="pres-previews">' +
          '<div class="pres-preview-block">' +
            '<div class="pres-preview-head"><span id="pres-cur-label"></span></div>' +
            '<div id="pres-cur-box" class="pres-stage-box current"><div id="pres-cur-world" class="pres-mini-world"></div></div>' +
          '</div>' +
          '<div class="pres-preview-block">' +
            '<div class="pres-preview-head"><span id="pres-next-label"></span><span id="pres-next-sub" class="pres-preview-sub"></span></div>' +
            '<div id="pres-next-box" class="pres-stage-box next-clickable"><div id="pres-next-world" class="pres-mini-world"></div><div id="pres-next-empty" class="pres-stage-empty" style="display:none"></div></div>' +
          '</div>' +
        '</div>' +
        '<div class="pres-notes-pane">' +
          '<div class="pres-notes-head"><span id="pres-notes-label"></span><span id="pres-font-readout" class="pres-font-readout">20px</span></div>' +
          '<div id="pres-notes-scroll" class="pres-notes-scroll"></div>' +
        '</div>' +
      '</div>' +
      '<div class="pres-footer">' +
        '<div id="pres-hint" class="pres-hint"></div>' +
        '<div class="pres-nav">' +
          '<button id="pres-prev" class="pres-nav-btn" type="button"></button>' +
          '<button id="pres-overview" class="pres-nav-btn" type="button"></button>' +
          '<button id="pres-next" class="pres-nav-btn primary" type="button"></button>' +
        '</div>' +
      '</div>';
    document.body.appendChild(shell);

    const stepPillEl = document.getElementById('pres-step-pill');
    const chapterPillEl = document.getElementById('pres-chapter-pill');
    const overviewPillEl = document.getElementById('pres-overview-pill');
    const stepTitleEl = document.getElementById('pres-step-title');
    const timerEl = document.getElementById('pres-timer');
    const timerToggleBtn = document.getElementById('pres-timer-toggle');
    const timerResetBtn = document.getElementById('pres-timer-reset');
    const fontDecBtn = document.getElementById('pres-font-dec');
    const fontIncBtn = document.getElementById('pres-font-inc');
    const themeBtn = document.getElementById('pres-theme-btn');
    const curBoxEl = document.getElementById('pres-cur-box');
    const curWorldEl = document.getElementById('pres-cur-world');
    const nextBoxEl = document.getElementById('pres-next-box');
    const nextWorldEl = document.getElementById('pres-next-world');
    const nextEmptyEl = document.getElementById('pres-next-empty');
    const nextSubEl = document.getElementById('pres-next-sub');
    const notesScrollEl = document.getElementById('pres-notes-scroll');
    const fontReadoutEl = document.getElementById('pres-font-readout');
    const hintEl = document.getElementById('pres-hint');
    const prevBtn = document.getElementById('pres-prev');
    const overviewBtn = document.getElementById('pres-overview');
    const nextBtn = document.getElementById('pres-next');

    document.getElementById('pres-cur-label').textContent = ui.current || 'Current';
    document.getElementById('pres-next-label').textContent = ui.up_next || 'Up Next';
    document.getElementById('pres-notes-label').textContent = ui.notes || 'Speaker Notes';
    overviewPillEl.textContent = ui.overview || 'Overview';
    prevBtn.textContent = '‹';
    prevBtn.title = ui.prev || 'Previous';
    overviewBtn.textContent = ui.overview || 'Overview';
    nextBtn.textContent = '›';
    nextBtn.title = ui.next || 'Next';
    themeBtn.title = ui.theme || 'Theme';

    function updateThemeBtnIcon() {
      themeBtn.textContent = isDark ? '☀' : '☾';
    }
    updateThemeBtnIcon();
    themeRenderHook = () => {
      updateThemeBtnIcon();
    };

    function formatElapsed(sec) {
      const s = Math.max(0, Math.floor(sec));
      const h = Math.floor(s / 3600);
      const m = Math.floor((s % 3600) / 60);
      const r = s % 60;
      const pad = (v) => String(v).padStart(2, '0');
      return h > 0 ? h + ':' + pad(m) + ':' + pad(r) : pad(m) + ':' + pad(r);
    }

    function currentElapsedSec() {
      if (!state.timerRunning) return state.timerAccumSec;
      return state.timerAccumSec + (performance.now() - state.timerStartedAt) / 1000;
    }

    function updateTimerUI() {
      timerEl.textContent = formatElapsed(currentElapsedSec());
      timerEl.classList.toggle('paused', !state.timerRunning);
      timerToggleBtn.textContent = state.timerRunning ? '⏸' : '▶';
    }

    setInterval(() => {
      if (state.timerRunning) updateTimerUI();
    }, 500);

    function findChapterTitle(stepIdx) {
      if (!Array.isArray(DATA.chapters)) return '';
      for (const ch of DATA.chapters) {
        if (stepIdx >= ch.start_step && stepIdx <= ch.end_step) return ch.title || '';
      }
      return '';
    }

    function collectNodesForPreview(stepIdx, isOverview) {
      const ids = [];
      const seen = new Set();
      if (isOverview) {
        const upto = Math.min(stepIdx, totalSteps - 1);
        for (let i = 0; i <= upto; i++) {
          for (const nid of (DATA.steps[i] || [])) {
            if (!seen.has(nid)) { seen.add(nid); ids.push(nid); }
          }
        }
      } else {
        for (const nid of (DATA.steps[stepIdx] || [])) {
          if (!seen.has(nid)) { seen.add(nid); ids.push(nid); }
        }
      }
      return ids.map((id) => nodeById.get(id)).filter(Boolean);
    }

    const miniHtmlCache = new Map();
    function sanitizeMiniStageHtml(n) {
      if (miniHtmlCache.has(n.id)) return miniHtmlCache.get(n.id);
      let html = n.html || '';
      if (n.kind === 'video' && html.indexOf('<video') !== -1) {
        html = html.replace(/<video\b([^>]*)>[\s\S]*?<\/video>/gi, (_match, attrs) => {
          const posterMatch = attrs.match(/\bposter\s*=\s*(?:"([^"]*)"|'([^']*)')/i);
          const posterSrc = posterMatch ? (posterMatch[1] || posterMatch[2] || '') : '';
          if (posterSrc) {
            return '<img class="video-media" src="' + posterSrc + '" alt="" draggable="false">';
          }
          return '<div class="video-placeholder"><span class="video-placeholder-badge" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><polygon points="8.5,5.5 19.5,12 8.5,18.5"/></svg></span></div>';
        });
      }
      miniHtmlCache.set(n.id, html);
      return html;
    }

    function renderMiniStage(boxEl, worldEl, nodes, highlightCurrent) {
      worldEl.innerHTML = '';
      if (!nodes.length) return;
      const boxW = Math.max(160, boxEl.clientWidth || 320);
      const boxH = Math.max(90, boxEl.clientHeight || 180);

      let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
      for (const n of nodes) {
        const el = document.createElement('div');
        const kindCls = n.kind === 'code'
          ? 'card-code'
          : (n.kind === 'video'
            ? (n.no_ring ? 'node-video node-video-seamless' : 'node-video')
            : ('style-' + n.style));
        el.className = 'card-node ' + kindCls + ((highlightCurrent && !n.no_ring) ? ' is-current' : '');
        if (n.kind === 'video' && n.no_ring) el.dataset.suppressChrome = '1';
        el.style.left = n.x + 'px';
        el.style.top = n.y + 'px';
        el.style.width = n.w + 'px';
        el.style.minHeight = n.min_h + 'px';
        el.style.borderRadius = n.radius + 'px';
        el.style.opacity = '1';
        el.style.transform = (n.kind !== 'video' && n.rotation) ? ('rotate(' + n.rotation + 'deg)') : 'none';
        el.innerHTML = sanitizeMiniStageHtml(n);
        worldEl.appendChild(el);
        const h = Math.max(n.min_h || 80, el.offsetHeight || n.min_h || 120);
        minX = Math.min(minX, n.x);
        minY = Math.min(minY, n.y);
        maxX = Math.max(maxX, n.x + n.w);
        maxY = Math.max(maxY, n.y + h);
      }

      const bw = Math.max(1, maxX - minX);
      const bh = Math.max(1, maxY - minY);
      const pad = 16;
      const scale = Math.min((boxW - pad * 2) / bw, (boxH - pad * 2) / bh, 1.0);
      const tx = (boxW - bw * scale) * 0.5 - minX * scale;
      const ty = (boxH - bh * scale) * 0.5 - minY * scale;
      worldEl.style.transform = 'translate(' + tx.toFixed(1) + 'px,' + ty.toFixed(1) + 'px) scale(' + scale.toFixed(4) + ')';
    }

    function renderPresenter() {
      const idx = Math.max(0, Math.min(state.step, Math.max(0, totalSteps - 1)));
      const pad2 = (v) => String(v).padStart(2, '0');
      stepPillEl.textContent = pad2(idx + 1) + ' / ' + pad2(Math.max(1, totalSteps));

      const chTitle = findChapterTitle(idx);
      if (chTitle) {
        chapterPillEl.textContent = chTitle;
        chapterPillEl.style.display = '';
      } else {
        chapterPillEl.style.display = 'none';
      }

      overviewPillEl.style.display = (state.overview && !state.endingOverview) ? '' : 'none';

      const stepTitle = state.endingOverview
        ? (ui.ending_overview || 'Ending Overview')
        : ((DATA.step_titles && DATA.step_titles[idx]) || DATA.title || '');
      stepTitleEl.textContent = stepTitle;

      // Current live mini preview
      const curNodes = collectNodesForPreview(idx, state.overview || state.endingOverview);
      renderMiniStage(curBoxEl, curWorldEl, curNodes, !state.overview && !state.endingOverview);

      // Next live mini preview
      if (state.endingOverview || totalSteps === 0) {
        nextWorldEl.innerHTML = '';
        nextEmptyEl.textContent = ui.end_of_deck || 'End of presentation';
        nextEmptyEl.style.display = 'flex';
        nextSubEl.textContent = '';
        nextBoxEl.classList.remove('next-clickable');
      } else if (idx + 1 < totalSteps) {
        nextEmptyEl.style.display = 'none';
        nextBoxEl.classList.add('next-clickable');
        nextSubEl.textContent = (DATA.step_titles && DATA.step_titles[idx + 1]) || '';
        renderMiniStage(nextBoxEl, nextWorldEl, collectNodesForPreview(idx + 1, false), true);
      } else {
        nextEmptyEl.style.display = 'none';
        nextBoxEl.classList.add('next-clickable');
        nextSubEl.textContent = ui.ending_overview || 'Ending Overview';
        renderMiniStage(nextBoxEl, nextWorldEl, collectNodesForPreview(totalSteps - 1, true), false);
      }

      // Speaker notes
      notesScrollEl.innerHTML = '';
      fontReadoutEl.textContent = state.fontSize + 'px';
      const note = state.endingOverview
        ? ''
        : ((Array.isArray(DATA.step_notes) && DATA.step_notes[idx]) ? String(DATA.step_notes[idx]).trim() : '');
      if (state.endingOverview) {
        const empty = document.createElement('div');
        empty.className = 'pres-note-empty';
        empty.textContent = ui.ending_overview || 'Ending Overview';
        notesScrollEl.appendChild(empty);
      } else if (!note) {
        const empty = document.createElement('div');
        empty.className = 'pres-note-empty';
        empty.textContent = ui.empty_note || 'No speaker notes for this step';
        notesScrollEl.appendChild(empty);
      } else {
        for (const rawLine of note.split('\n')) {
          const p = document.createElement('p');
          p.className = 'pres-note-line';
          p.style.fontSize = state.fontSize + 'px';
          p.textContent = rawLine || '\u00A0';
          notesScrollEl.appendChild(p);
        }
      }

      prevBtn.disabled = (idx <= 0 && !state.overview && !state.endingOverview);
      overviewBtn.classList.toggle('active', Boolean(state.overview));
      hintEl.textContent = state.connected
        ? '← / →  ·  Space  ·  F  ·  Home / End'
        : (ui.standalone_hint || 'Standalone mode');
    }

    function sendCmd(cmd) {
      if (window.opener && !window.opener.closed) {
        try {
          window.opener.postMessage({ type: 'telluma-presenter', kind: 'cmd', cmd }, '*');
          return;
        } catch (_e) {}
      }
      // 独立打开（无主窗连接）时仍保持本地可用
      state.connected = false;
      if (cmd === 'next') {
        if (state.overview) {
          state.overview = false; state.endingOverview = false;
        } else if (state.step + 1 < totalSteps) {
          state.step += 1;
        } else {
          state.overview = true; state.endingOverview = true;
        }
      } else if (cmd === 'prev') {
        if (state.overview) {
          state.overview = false; state.endingOverview = false;
        } else if (state.step > 0) {
          state.step -= 1;
        }
      } else if (cmd === 'overview') {
        state.overview = !state.overview;
        state.endingOverview = false;
      } else if (cmd === 'home') {
        state.step = 0; state.overview = false; state.endingOverview = false;
      } else if (cmd === 'end') {
        state.step = Math.max(0, totalSteps - 1); state.overview = false; state.endingOverview = false;
      } else if (cmd === 'theme') {
        manualTheme = isDark ? 'light' : 'dark';
        applyTheme(manualTheme === 'dark');
      }
      renderPresenter();
    }

    window.addEventListener('message', (ev) => {
      const msg = ev && ev.data;
      if (!msg || typeof msg !== 'object' || msg.type !== 'telluma-presenter') return;
      if (msg.kind === 'state') {
        state.connected = true;
        if (typeof msg.step === 'number') state.step = msg.step;
        state.overview = Boolean(msg.overview);
        state.endingOverview = Boolean(msg.endingOverview);
        state.previewAll = Boolean(msg.previewAll);
        if (msg.theme === 'dark' || msg.theme === 'light') {
          manualTheme = msg.theme;
          applyTheme(msg.theme === 'dark');
        }
        renderPresenter();
      }
    });

    timerToggleBtn.addEventListener('click', () => {
      if (state.timerRunning) {
        state.timerAccumSec = currentElapsedSec();
        state.timerRunning = false;
      } else {
        state.timerStartedAt = performance.now();
        state.timerRunning = true;
      }
      updateTimerUI();
    });
    timerResetBtn.addEventListener('click', () => {
      state.timerAccumSec = 0;
      state.timerStartedAt = performance.now();
      updateTimerUI();
    });
    fontDecBtn.addEventListener('click', () => {
      state.fontSize = Math.max(14, state.fontSize - 2);
      renderPresenter();
    });
    fontIncBtn.addEventListener('click', () => {
      state.fontSize = Math.min(34, state.fontSize + 2);
      renderPresenter();
    });
    themeBtn.addEventListener('click', () => sendCmd('theme'));
    prevBtn.addEventListener('click', () => sendCmd('prev'));
    overviewBtn.addEventListener('click', () => sendCmd('overview'));
    nextBtn.addEventListener('click', () => sendCmd('next'));
    nextBoxEl.addEventListener('click', () => {
      if (!state.endingOverview) sendCmd('next');
    });

    window.addEventListener('keydown', (ev) => {
      if (ev.metaKey || ev.ctrlKey || ev.altKey) return;
      const k = ev.key;
      if (k === 'ArrowRight' || k === 'ArrowDown' || k === ' ' || k === 'Enter' || k === 'PageDown') {
        ev.preventDefault(); sendCmd('next');
      } else if (k === 'ArrowLeft' || k === 'ArrowUp' || k === 'Backspace' || k === 'PageUp') {
        ev.preventDefault(); sendCmd('prev');
      } else if (k === 'f' || k === 'F' || k === 'o' || k === 'O') {
        ev.preventDefault(); sendCmd('overview');
      } else if (k === 'Home') {
        ev.preventDefault(); sendCmd('home');
      } else if (k === 'End') {
        ev.preventDefault(); sendCmd('end');
      } else if (k === 'Escape') {
        ev.preventDefault(); sendCmd('escape');
      } else if (k === 'p' || k === 'P') {
        ev.preventDefault();
        if (window.opener && !window.opener.closed) {
          try { window.opener.postMessage({ type: 'telluma-presenter', kind: 'closed' }, '*'); } catch (_e) {}
        }
        try { window.close(); } catch (_e) {}
      } else if (k === 'r' || k === 'R') {
        ev.preventDefault(); sendCmd('video-replay');
      } else if (k === 'k' || k === 'K') {
        ev.preventDefault(); sendCmd('video-pause');
      } else if (k === 'm' || k === 'M') {
        ev.preventDefault(); sendCmd('video-mute');
      } else if (k === '+' || k === '=') {
        ev.preventDefault(); state.fontSize = Math.min(34, state.fontSize + 2); renderPresenter();
      } else if (k === '-' || k === '_') {
        ev.preventDefault(); state.fontSize = Math.max(14, state.fontSize - 2); renderPresenter();
      }
    });

    window.addEventListener('resize', () => renderPresenter());
    window.addEventListener('beforeunload', () => {
      if (window.opener && !window.opener.closed) {
        try { window.opener.postMessage({ type: 'telluma-presenter', kind: 'closed' }, '*'); } catch (_e) {}
      }
    });

    updateTimerUI();
    renderPresenter();
    if (window.opener && !window.opener.closed) {
      try {
        window.opener.postMessage({ type: 'telluma-presenter', kind: 'ready' }, '*');
      } catch (_e) {}
    }
  }

  const MIN_ZOOM = 0.1;
  const MAX_ZOOM = 3.0;
  const BASE_DOT_SPACING = 28.0;
  const DOT_FADE_MIN = 0.20;
  const DOT_FADE_MAX = 0.40;
  const GHOST_NODE_OPACITY = 0.16;
  const GHOST_EDGE_ARROW_OPACITY = 0.45;
  const GHOST_EDGE_LABEL_OPACITY = 0.18;

  const MOTION = {
    cameraPlay: 1.25,
    stepStagger: 0.0,
    nodeFade: 0.50,
    nodeFadeDelay: 0.58,
    nodeScale: 0.60,
    nodeScaleDelay: 0.58,
    edgeDraw: 0.72,
    edgeDrawDelay: 0.22,
    edgeArrowFade: 0.22,
    edgeArrowDelay: 0.84,
    edgeLabelFade: 0.32,
    edgeLabelDelay: 0.68,
    freeFade: 0.48,
    freeFadeDelay: 0.46,
    hudFade: 0.30,
    hudInitialShow: 0.0,
    fHoldThreshold: 0.45,
    highlightFade: 0.40,
    ghostFadeDelay: 0.20,
    ghostFade: 0.38,
    ghostHide: 0.24
  };

  function makeBezier(x1, y1, x2, y2) {
    function comp(u, p1, p2) {
      const inv = 1 - u;
      return 3 * inv * inv * u * p1 + 3 * inv * u * u * p2 + u * u * u;
    }
    function deriv(u, p1, p2) {
      const inv = 1 - u;
      return 3 * inv * inv * p1 + 6 * inv * u * (p2 - p1) + 3 * u * u * (1 - p2);
    }
    return function (t) {
      if (t <= 0) return 0;
      if (t >= 1) return 1;
      let u = t;
      for (let i = 0; i < 6; i++) {
        const err = comp(u, x1, x2) - t;
        if (Math.abs(err) < 1e-6) return comp(u, y1, y2);
        const d = deriv(u, x1, x2);
        if (Math.abs(d) < 1e-6) break;
        u = Math.max(0, Math.min(1, u - err / d));
      }
      let lo = 0, hi = 1;
      for (let i = 0; i < 16; i++) {
        const mid = (lo + hi) * 0.5;
        const x = comp(mid, x1, x2);
        if (Math.abs(x - t) < 1e-6) { u = mid; break; }
        if (x < t) lo = mid; else hi = mid;
        u = mid;
      }
      return comp(u, y1, y2);
    };
  }

  const EASE_CAMERA = makeBezier(0.45, 0.0, 0.15, 1.0);
  const EASE_STD = makeBezier(0.25, 0.1, 0.25, 1.0);
  const EASE_SPRING = makeBezier(0.2, 0.8, 0.2, 1.0);
  const EASE_EDGE = makeBezier(0.4, 0.0, 0.2, 1.0);

  function clamp(v, lo, hi) { return Math.max(lo, Math.min(hi, v)); }
  function nowSecs() { return performance.now() / 1000.0; }

  const stageEl = document.getElementById('stage');
  const dotGridEl = document.getElementById('dot-grid');
  const worldEl = document.getElementById('world');
  const framesLayer = document.getElementById('frames-layer');
  const edgesSvg = document.getElementById('edges-svg');
  const edgeLabelsLayer = document.getElementById('edge-labels-layer');
  const nodesLayer = document.getElementById('nodes-layer');
  const fgFreesLayer = document.getElementById('fg-frees-layer');
  const hudWrap = document.getElementById('hud-wrap');
  const hudBar = document.getElementById('hud-bar');
  const hudPrevBtn = document.getElementById('hud-prev');
  const hudNextBtn = document.getElementById('hud-next');
  const hudDotsEl = document.getElementById('hud-dots');
  const hudCurEl = document.getElementById('hud-cur');
  const hudTotalEl = document.getElementById('hud-total');
  const hudOverviewBtn = document.getElementById('hud-overview');
  const hudFsBtn = document.getElementById('hud-fullscreen');
  const fsEnterIco = document.getElementById('fs-enter-ico');
  const fsExitIco = document.getElementById('fs-exit-ico');
  const hudVideoGroup = document.getElementById('hud-video-group');
  const hudVideoPlayPauseBtn = document.getElementById('hud-video-play-pause');
  const hudVideoReplayBtn = document.getElementById('hud-video-replay');
  const hudVideoMuteBtn = document.getElementById('hud-video-mute');
  const vidPlayIco = document.getElementById('vid-play-ico');
  const vidPauseIco = document.getElementById('vid-pause-ico');
  const vidVolOffIco = document.getElementById('vid-vol-off-ico');
  const vidVolOnIco = document.getElementById('vid-vol-on-ico');
  const hudZoomEl = document.getElementById('hud-zoom');
  const emptyHintEl = document.getElementById('empty-hint');

  if (!DATA.steps || DATA.steps.length === 0) {
    emptyHintEl.style.display = 'flex';
    hudWrap.style.display = 'none';
    return;
  }

  // 索引节点步骤 rank
  const nodeMap = new Map();
  const rankMap = new Map();
  DATA.nodes.forEach((n) => nodeMap.set(n.id, n));
  DATA.steps.forEach((group, stepIdx) => {
    group.forEach((nid) => {
      if (!rankMap.has(nid)) rankMap.set(nid, stepIdx);
    });
  });

  // =========================================================================
  // 1. 构建 DOM 元素
  // =========================================================================
  const nodeEls = new Map();
  const nodePeekEls = new Map();
  const nodeGhostEls = new Map();
  const nodeRects = new Map();
  const allVideoEls = [];

  for (const n of DATA.nodes) {
    const el = document.createElement('div');
    el.className = 'card-node' + (n.kind === 'video' ? (n.no_ring ? ' node-video node-video-seamless' : ' node-video') : '');
    if (n.kind === 'video' && n.no_ring) el.dataset.suppressChrome = '1';
    el.dataset.id = n.id;
    el.style.left = n.x + 'px';
    el.style.top = n.y + 'px';
    el.style.width = n.w + 'px';
    if (n.min_h > 0) el.style.minHeight = n.min_h + 'px';
    el.style.setProperty('--card-radius', n.radius + 'px');
    el.style.borderRadius = n.radius + 'px';
    el.innerHTML = n.html;

    if (n.kind === 'video') {
      el.querySelectorAll('video.video-media').forEach((v) => {
        allVideoEls.push(v);
        v.addEventListener('play', () => {
          v.dataset.trimEnded = '';
          v.dataset.pendingTrimPlay = '';
          ensureVideoTrimRaf();
          updateVideoHud();
        });
        v.addEventListener('pause', () => updateVideoHud());
        v.addEventListener('ended', () => {
          const trim = getVideoTrim(v);
          const playback = v.dataset.videoPlayback || 'hold';
          if (playback === 'loop') {
            v.dataset.trimEnded = '';
            try { v.currentTime = trim.start; } catch (_e) {}
            playVideoSafe(v);
            return;
          }
          updateVideoHud();
        });
        v.addEventListener('timeupdate', () => enforceVideoTrimBounds(v));
        v.addEventListener('volumechange', () => updateVideoHud());
        v.addEventListener('loadedmetadata', () => {
          const trim = getVideoTrim(v);
          if (trim.start > 0 && v.currentTime < trim.start - 0.05) {
            try { v.currentTime = trim.start; } catch (_e) {}
          }
          if (v.dataset.pendingTrimPlay === '1') {
            v.dataset.pendingTrimPlay = '';
            const activeVideos = getActiveStepVideos();
            if (activeVideos.includes(v)) {
              configureVideoEl(v);
              playVideoSafe(v);
              updateVideoHud();
            }
          }
          const slot = v.closest('.video-slot');
          if (slot && !slot.dataset.hasDims && v.videoWidth > 0 && v.videoHeight > 0) {
            const innerW = Math.max(20, slot.clientWidth || n.w);
            const h = clamp(innerW * (v.videoHeight / v.videoWidth), 120, 960);
            slot.style.minHeight = h.toFixed(1) + 'px';
            slot.style.flex = `1 0 ${h.toFixed(1)}px`;
            slot.dataset.hasDims = '1';
            recalibrateLayout();
          }
        });
      });
    }

    const peekRing = document.createElement('div');
    peekRing.className = 'card-peek-ring';
    el.appendChild(peekRing);

    const ghostRing = document.createElement('div');
    ghostRing.className = 'card-ghost-ring';
    el.appendChild(ghostRing);

    el.addEventListener('click', (ev) => {
      if (ev.target && ev.target.closest && ev.target.closest('a.md-link')) {
        ev.stopPropagation();
        if (performance.now() < suppressClickUntil) ev.preventDefault();
        return;
      }
      ev.stopPropagation();
      handleClickNode(n.id);
    });

    nodesLayer.appendChild(el);
    nodeEls.set(n.id, el);
    nodePeekEls.set(n.id, peekRing);
    nodeGhostEls.set(n.id, ghostRing);
    nodeRects.set(n.id, { x: n.x, y: n.y, w: n.w, h: Math.max(n.min_h, 1) });
  }

  const freeEls = new Map();
  const freeRects = new Map();
  const SVG_NS = 'http://www.w3.org/2000/svg';

  for (const f of DATA.frees) {
    if (f.kind === 'frame') {
      const el = document.createElement('div');
      const frameSlot = (f.style && f.style !== 'default') ? (' frame-' + f.style) : '';
      el.className = 'free-frame' + frameSlot;
      el.style.left = f.x + 'px';
      el.style.top = f.y + 'px';
      el.style.width = f.w + 'px';
      el.style.height = f.h + 'px';
      if (f.text && f.text.trim().length > 0) {
        const pill = document.createElement('div');
        pill.className = 'free-frame-pill';
        pill.textContent = f.text;
        el.appendChild(pill);
      }
      framesLayer.appendChild(el);
      freeEls.set(f.id, el);
      freeRects.set(f.id, { x: f.x, y: f.y, w: f.w, h: f.h });
    } else if (f.kind === 'label') {
      const el = document.createElement('div');
      el.className = 'free-label';
      el.style.left = f.x + 'px';
      el.style.top = f.y + 'px';
      el.textContent = f.text;
      fgFreesLayer.appendChild(el);
      freeEls.set(f.id, el);
      freeRects.set(f.id, { x: f.x, y: f.y, w: f.w, h: f.h });
    } else if (f.kind === 'ellipse') {
      const svg = document.createElementNS(SVG_NS, 'svg');
      svg.setAttribute('class', 'free-ellipse');
      svg.style.left = f.x + 'px';
      svg.style.top = f.y + 'px';
      svg.setAttribute('width', String(f.w));
      svg.setAttribute('height', String(f.h));
      svg.setAttribute('viewBox', `0 0 ${f.w} ${f.h}`);
      const ell = document.createElementNS(SVG_NS, 'ellipse');
      ell.setAttribute('cx', String(f.w * 0.5));
      ell.setAttribute('cy', String(f.h * 0.5));
      ell.setAttribute('rx', String(Math.max(0.5, f.w * 0.5 - 1.5)));
      ell.setAttribute('ry', String(Math.max(0.5, f.h * 0.5 - 1.5)));
      ell.setAttribute('fill', 'none');
      ell.setAttribute('stroke', 'var(--shape-stroke)');
      ell.setAttribute('stroke-width', '3');
      svg.appendChild(ell);
      fgFreesLayer.appendChild(svg);
      freeEls.set(f.id, svg);
      freeRects.set(f.id, { x: f.x, y: f.y, w: f.w, h: f.h });
    }
  }

  const edgeDom = new Map();
  for (const e of DATA.edges) {
    const path = document.createElementNS(SVG_NS, 'path');
    path.setAttribute('fill', 'none');
    path.setAttribute('stroke-width', '2.5');
    path.setAttribute('stroke-linecap', 'round');
    edgesSvg.appendChild(path);

    const arrow = document.createElementNS(SVG_NS, 'polygon');
    edgesSvg.appendChild(arrow);

    let labelEl = null;
    if (e.label && e.label.length > 0) {
      labelEl = document.createElement('div');
      labelEl.className = 'edge-label';
      labelEl.textContent = e.label;
      edgeLabelsLayer.appendChild(labelEl);
    }
    edgeDom.set(e.id, { path, arrow, labelEl });
  }

  // 构建 HUD 进度圆点（超过 24 步自动收敛为紧凑进度胶囊，防止窄窗溢出）
  const HUD_DOTS_MAX_STEPS = 24;
  const hudDotEls = [];
  let hudBarFillEl = null;
  if (DATA.steps.length <= HUD_DOTS_MAX_STEPS) {
    for (let i = 0; i < DATA.steps.length; i++) {
      const dot = document.createElement('div');
      dot.className = 'hud-dot';
      hudDotsEl.appendChild(dot);
      hudDotEls.push(dot);
    }
  } else {
    const track = document.createElement('div');
    track.className = 'hud-bar-track';
    const fill = document.createElement('div');
    fill.className = 'hud-bar-fill';
    track.appendChild(fill);
    hudDotsEl.appendChild(track);
    hudBarFillEl = fill;
  }
  hudTotalEl.textContent = ' / ' + String(DATA.steps.length).padStart(2, '0');

  // =========================================================================
  // 2. 连线几何（与 engine/geometry.rs 完全同算法）
  // =========================================================================
  const SIDE_NORMAL = {
    top:    { x:  0, y: -1 },
    right:  { x:  1, y:  0 },
    bottom: { x:  0, y:  1 },
    left:   { x: -1, y:  0 }
  };
  const SIDE_TANGENT = {
    top:    { x: 1, y: 0 },
    bottom: { x: 1, y: 0 },
    left:   { x: 0, y: 1 },
    right:  { x: 0, y: 1 }
  };
  function anchorPoint(side, r, t) {
    if (side === 'top') return { x: r.x + r.w * t, y: r.y };
    if (side === 'bottom') return { x: r.x + r.w * t, y: r.y + r.h };
    if (side === 'left') return { x: r.x, y: r.y + r.h * t };
    return { x: r.x + r.w, y: r.y + r.h * t };
  }
  function rectsIntersect(a, b) {
    return a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y;
  }
  function isSideBlocked(ownerId, ownerGid, rect, side, otherId, otherGid, nodeGroupMap) {
    const PROBE = 84.0, GAP = 2.0;
    let probe;
    if (side === 'bottom') probe = { x: rect.x + rect.w * 0.1, y: rect.y + rect.h + GAP, w: rect.w * 0.8, h: PROBE };
    else if (side === 'top') probe = { x: rect.x + rect.w * 0.1, y: rect.y - GAP - PROBE, w: rect.w * 0.8, h: PROBE };
    else if (side === 'right') probe = { x: rect.x + rect.w + GAP, y: rect.y + rect.h * 0.1, w: PROBE, h: rect.h * 0.8 };
    else probe = { x: rect.x - GAP - PROBE, y: rect.y + rect.h * 0.1, w: PROBE, h: rect.h * 0.8 };
    for (const [id, other] of nodeRects.entries()) {
      if (id === ownerId || id === otherId) continue;
      const gid = nodeGroupMap.get(id) || null;
      if ((ownerGid && gid === ownerGid) || (otherGid && gid === otherGid)) continue;
      if (rectsIntersect(probe, other)) return true;
    }
    return false;
  }
  function orthoAlts(primary, dx, dy) {
    if (primary === 'top' || primary === 'bottom') return dx >= 0 ? ['right', 'left'] : ['left', 'right'];
    return dy >= 0 ? ['bottom', 'top'] : ['top', 'bottom'];
  }
  function resolveSides(fromId, fromGid, a, toId, toGid, b, fromPref, toPref, nodeGroupMap) {
    const dx = (b.x + b.w * 0.5) - (a.x + a.w * 0.5);
    const dy = (b.y + b.h * 0.5) - (a.y + a.h * 0.5);
    const horiz = Math.abs(dx) / Math.max(a.w + b.w, 1) >= Math.abs(dy) / Math.max(a.h + b.h, 1);
    let af, at;
    if (horiz) {
      if (dx >= 0) { af = 'right'; at = 'left'; } else { af = 'left'; at = 'right'; }
    } else {
      if (dy >= 0) { af = 'bottom'; at = 'top'; } else { af = 'top'; at = 'bottom'; }
    }
    if (fromPref === 'auto' && isSideBlocked(fromId, fromGid, a, af, toId, toGid, nodeGroupMap)) {
      for (const alt of orthoAlts(af, dx, dy)) {
        if (!isSideBlocked(fromId, fromGid, a, alt, toId, toGid, nodeGroupMap)) { af = alt; break; }
      }
    }
    if (toPref === 'auto' && isSideBlocked(toId, toGid, b, at, fromId, fromGid, nodeGroupMap)) {
      for (const alt of orthoAlts(at, -dx, -dy)) {
        if (!isSideBlocked(toId, toGid, b, alt, fromId, fromGid, nodeGroupMap)) { at = alt; break; }
      }
    }
    return [fromPref === 'auto' ? af : fromPref, toPref === 'auto' ? at : toPref];
  }
  function sidePolarAngle(side, origin, target) {
    const vx = target.x - origin.x;
    const vy = target.y - origin.y;
    const n = SIDE_NORMAL[side];
    const u = SIDE_TANGENT[side];
    return Math.atan2(vx * u.x + vy * u.y, vx * n.x + vy * n.y);
  }
  function evalCubic(p0, p1, p2, p3, t) {
    const inv = 1 - t;
    const inv2 = inv * inv;
    const t2 = t * t;
    const w0 = inv2 * inv, w1 = 3 * inv2 * t, w2 = 3 * inv * t2, w3 = t2 * t;
    return {
      x: w0 * p0.x + w1 * p1.x + w2 * p2.x + w3 * p3.x,
      y: w0 * p0.y + w1 * p1.y + w2 * p2.y + w3 * p3.y
    };
  }

  let edgeGeos = new Map();
  let freeNearestMap = new Map();

  function recomputeGeometry() {
    // 1. 读取实际 DOM 卡片与标签尺寸（无缩放世界坐标）
    for (const n of DATA.nodes) {
      const el = nodeEls.get(n.id);
      const w = el.offsetWidth || n.w;
      const h = Math.max(el.offsetHeight || n.min_h || 1, n.min_h || 1);
      nodeRects.set(n.id, { x: n.x, y: n.y, w, h });
    }
    for (const f of DATA.frees) {
      if (f.kind === 'label') {
        const el = freeEls.get(f.id);
        freeRects.set(f.id, {
          x: f.x,
          y: f.y,
          w: el.offsetWidth || f.w,
          h: el.offsetHeight || f.h
        });
      }
    }

    // 2. 计算自由元素最近节点映射
    freeNearestMap.clear();
    for (const f of DATA.frees) {
      const fr = freeRects.get(f.id);
      const fcx = fr.x + fr.w * 0.5, fcy = fr.y + fr.h * 0.5;
      let bestId = null, bestDist = Infinity;
      for (const n of DATA.nodes) {
        const nr = nodeRects.get(n.id);
        const d = Math.hypot(fcx - (nr.x + nr.w * 0.5), fcy - (nr.y + nr.h * 0.5));
        if (d < bestDist) { bestDist = d; bestId = n.id; }
      }
      if (bestId) freeNearestMap.set(f.id, bestId);
    }

    // 3. 解析所有连线端口、弧长与 SVG 路径（锁定组对外连线锚定到整组外框）
    const nodeGroupMap = new Map();
    const groupBounds = new Map();
    function expandGroupRect(gid, r) {
      if (!gid || !r) return;
      const cur = groupBounds.get(gid);
      if (!cur) {
        groupBounds.set(gid, { x: r.x, y: r.y, w: r.w, h: r.h });
      } else {
        const minX = Math.min(cur.x, r.x);
        const minY = Math.min(cur.y, r.y);
        const maxX = Math.max(cur.x + cur.w, r.x + r.w);
        const maxY = Math.max(cur.y + cur.h, r.y + r.h);
        groupBounds.set(gid, { x: minX, y: minY, w: maxX - minX, h: maxY - minY });
      }
    }
    for (const n of DATA.nodes) {
      if (n.group_id) {
        nodeGroupMap.set(n.id, n.group_id);
        expandGroupRect(n.group_id, nodeRects.get(n.id));
      }
    }
    for (const f of DATA.frees) {
      if (f.group_id) expandGroupRect(f.group_id, freeRects.get(f.id));
    }

    const resolved = [];
    DATA.edges.forEach((edge, edgeIndex) => {
      const rawA = nodeRects.get(edge.from);
      const rawB = nodeRects.get(edge.to);
      if (!rawA || !rawB) return;
      const fromGid = nodeGroupMap.get(edge.from) || null;
      const toGid = nodeGroupMap.get(edge.to) || null;
      const sameGroup = Boolean(fromGid && fromGid === toGid);
      const a = (!sameGroup && fromGid && groupBounds.get(fromGid)) || rawA;
      const b = (!sameGroup && toGid && groupBounds.get(toGid)) || rawB;
      const fromKey = (!sameGroup && fromGid) ? ('g:' + fromGid) : ('n:' + edge.from);
      const toKey = (!sameGroup && toGid) ? ('g:' + toGid) : ('n:' + edge.to);
      const [fromSide, toSide] = resolveSides(
        edge.from, sameGroup ? null : fromGid, a,
        edge.to, sameGroup ? null : toGid, b,
        edge.from_side, edge.to_side, nodeGroupMap
      );
      resolved.push({ edgeIndex, edge, a, b, fromKey, toKey, fromSide, toSide });
    });

    const sideGroups = new Map();
    function pushSlot(key, item) {
      let arr = sideGroups.get(key);
      if (!arr) { arr = []; sideGroups.set(key, arr); }
      arr.push(item);
    }
    resolved.forEach((r, idx) => {
      const pa = anchorPoint(r.fromSide, r.a, 0.5);
      const pb = anchorPoint(r.toSide, r.b, 0.5);
      pushSlot(r.fromKey + '|' + r.fromSide, {
        idx, isTo: false, sortCoord: sidePolarAngle(r.fromSide, pa, pb), edgeIndex: r.edgeIndex
      });
      pushSlot(r.toKey + '|' + r.toSide, {
        idx, isTo: true, sortCoord: sidePolarAngle(r.toSide, pb, pa), edgeIndex: r.edgeIndex
      });
    });

    const fromRatios = new Array(resolved.length).fill(0.5);
    const toRatios = new Array(resolved.length).fill(0.5);
    for (const slots of sideGroups.values()) {
      slots.sort((a, b) => (a.sortCoord - b.sortCoord) || (a.edgeIndex - b.edgeIndex) || (Number(a.isTo) - Number(b.isTo)));
      const m = slots.length;
      slots.forEach((slot, j) => {
        const t = m === 1 ? 0.5 : 0.25 + 0.5 * j / (m - 1);
        if (slot.isTo) toRatios[slot.idx] = t; else fromRatios[slot.idx] = t;
      });
    }

    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    function expandBounds(x, y) {
      if (x < minX) minX = x;
      if (y < minY) minY = y;
      if (x > maxX) maxX = x;
      if (y > maxY) maxY = y;
    }

    edgeGeos.clear();
    resolved.forEach((r, idx) => {
      const a = r.a;
      const b = r.b;
      const p = anchorPoint(r.fromSide, a, fromRatios[idx]);
      const q = anchorPoint(r.toSide, b, toRatios[idx]);
      const np = SIDE_NORMAL[r.fromSide];
      const nq = SIDE_NORMAL[r.toSide];

      const start = { x: p.x + np.x * 10, y: p.y + np.y * 10 };
      const tip = { x: q.x + nq.x * 8, y: q.y + nq.y * 8 };
      const notch = { x: tip.x + nq.x * 11, y: tip.y + nq.y * 11 };
      const end = notch;
      const dist = Math.hypot(end.x - start.x, end.y - start.y);
      const k = Math.max(dist * 0.42, 70);
      const ctrl1 = { x: start.x + np.x * k, y: start.y + np.y * k };
      const ctrl2 = { x: end.x + nq.x * k, y: end.y + nq.y * k };

      const baseCenter = { x: tip.x + nq.x * 15, y: tip.y + nq.y * 15 };
      const perp = { x: -nq.y, y: nq.x };
      const arrow = [
        tip,
        { x: baseCenter.x + perp.x * 5.8, y: baseCenter.y + perp.y * 5.8 },
        notch,
        { x: baseCenter.x - perp.x * 5.8, y: baseCenter.y - perp.y * 5.8 }
      ];

      let totalLen = 0;
      let prevPt = start;
      for (let i = 1; i <= 40; i++) {
        const pt = evalCubic(start, ctrl1, ctrl2, end, i / 40);
        totalLen += Math.hypot(pt.x - prevPt.x, pt.y - prevPt.y);
        expandBounds(pt.x, pt.y);
        prevPt = pt;
      }
      expandBounds(start.x, start.y);
      for (const av of arrow) expandBounds(av.x, av.y);

      const labelCenter = evalCubic(start, ctrl1, ctrl2, end, 0.5);
      const d = `M ${start.x.toFixed(2)} ${start.y.toFixed(2)} C ${ctrl1.x.toFixed(2)} ${ctrl1.y.toFixed(2)}, ${ctrl2.x.toFixed(2)} ${ctrl2.y.toFixed(2)}, ${end.x.toFixed(2)} ${end.y.toFixed(2)}`;
      const dom = edgeDom.get(r.edge.id);
      dom.path.setAttribute('d', d);
      dom.arrow.setAttribute('points', arrow.map((pt) => `${pt.x.toFixed(2)},${pt.y.toFixed(2)}`).join(' '));
      if (dom.labelEl) {
        dom.labelEl.style.left = labelCenter.x.toFixed(2) + 'px';
        dom.labelEl.style.top = labelCenter.y.toFixed(2) + 'px';
      }
      const exactLen = typeof dom.path.getTotalLength === 'function' ? dom.path.getTotalLength() : totalLen;
      edgeGeos.set(r.edge.id, { totalLen: Math.max(exactLen, totalLen, 1) });
    });

    if (Number.isFinite(minX)) {
      const pad = 200;
      const vx = minX - pad, vy = minY - pad;
      const vw = Math.max(10, (maxX - minX) + pad * 2);
      const vh = Math.max(10, (maxY - minY) + pad * 2);
      edgesSvg.style.left = vx + 'px';
      edgesSvg.style.top = vy + 'px';
      edgesSvg.setAttribute('width', String(vw));
      edgesSvg.setAttribute('height', String(vh));
      edgesSvg.setAttribute('viewBox', `${vx} ${vy} ${vw} ${vh}`);
    }
  }

  // =========================================================================
  // 3. 镜头与播放状态机（与 engine/camera.rs & player.rs 完全同公式）
  // =========================================================================
  function viewportSize() {
    return { w: Math.max(1, window.innerWidth), h: Math.max(1, window.innerHeight) };
  }
  function unionRects(list) {
    if (!list.length) return null;
    let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
    for (const r of list) {
      if (r.x < x0) x0 = r.x;
      if (r.y < y0) y0 = r.y;
      if (r.x + r.w > x1) x1 = r.x + r.w;
      if (r.y + r.h > y1) y1 = r.y + r.h;
    }
    return { x: x0, y: y0, w: Math.max(1, x1 - x0), h: Math.max(1, y1 - y0) };
  }
  function freeVisualRect(f) {
    const r = freeRects.get(f.id);
    const topPad = (f.kind === 'frame' && f.text && f.text.trim().length > 0) ? 18.0 : 0.0;
    return { x: r.x, y: r.y - topPad, w: r.w, h: r.h + topPad };
  }
  function rectEdgeDist(a, b) {
    const dx = Math.max(a.x - (b.x + b.w), b.x - (a.x + a.w), 0);
    const dy = Math.max(a.y - (b.y + b.h), b.y - (a.y + a.h), 0);
    return Math.hypot(dx, dy);
  }
  function rectContains(r, px, py) {
    return px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h;
  }
  let showProgress = Boolean(DATA.show_progress && DATA.chapters && DATA.chapters.length > 0);
  function overlayViewportScale(vp) {
    const v = vp || viewportSize();
    const refH = Math.min(v.h, v.w * (9 / 16));
    return clamp(refH / 810, 0.78, 2.2);
  }
  function topProgressInset(vp) {
    if (!(showProgress && DATA.chapters && DATA.chapters.length > 0)) return 0;
    return Math.round(46 * overlayViewportScale(vp));
  }
  function focusBoundsCamera(vp, b, multiNode) {
    const top = topProgressInset(vp);
    const isPortrait = vp.h > vp.w;
    const safeTop = top > 0 ? top + 20 : 32;
    const safeBottom = isPortrait ? clamp(vp.h * 0.12, 48, 140) : 32;
    const availH = Math.max(1, vp.h - safeTop - safeBottom);
    const availW = isPortrait
      ? (multiNode ? vp.w * 0.90 : vp.w * 0.86)
      : (multiNode ? vp.w * 0.86 : vp.w * 0.60);
    const s = Math.max(MIN_ZOOM, Math.min(1.6, Math.min(availW / b.w, availH / b.h)));
    const cx = b.x + b.w * 0.5, cy = b.y + b.h * 0.5;
    const targetCy = safeTop + availH * 0.5;
    return { s, tx: vp.w * 0.5 - cx * s, ty: targetCy - cy * s };
  }
  function overviewBoundsCamera(vp, b) {
    const top = topProgressInset(vp);
    const isPortrait = vp.h > vp.w;
    const availW = isPortrait ? vp.w * 0.90 : vp.w * 0.86;
    const availH = isPortrait
      ? Math.max(1, vp.h - 120 - top) * 0.88
      : Math.max(1, vp.h - 140 - top) * 0.9;
    const s = Math.max(MIN_ZOOM, Math.min(1.2, Math.min(availW / b.w, availH / b.h)));
    const cx = b.x + b.w * 0.5, cy = b.y + b.h * 0.5;
    return { s, tx: vp.w * 0.5 - cx * s, ty: (vp.h * 0.5 + top * 0.5 - 10) - cy * s };
  }
  function interpolateCamera(a, b, vp, t) {
    const s0 = Math.max(a.s, MIN_ZOOM), s1 = Math.max(b.s, MIN_ZOOM);
    if (Math.abs(s1 - s0) < 1e-4) {
      return { s: a.s + (b.s - a.s) * t, tx: a.tx + (b.tx - a.tx) * t, ty: a.ty + (b.ty - a.ty) * t };
    }
    const hw = vp.w * 0.5, hh = vp.h * 0.5;
    const cx0 = (hw - a.tx) / s0, cy0 = (hh - a.ty) / s0;
    const cx1 = (hw - b.tx) / s1, cy1 = (hh - b.ty) / s1;
    const s = s0 * Math.pow(s1 / s0, t);
    const cx = cx0 + (cx1 - cx0) * t;
    const cy = cy0 + (cy1 - cy0) * t;
    return { s, tx: hw - cx * s, ty: hh - cy * s };
  }
  function recommendedPlayDuration(a, b, vp, baseSecs) {
    const s0 = Math.max(a.s, MIN_ZOOM), s1 = Math.max(b.s, MIN_ZOOM);
    const zoomDelta = Math.abs(Math.log(s1 / s0));
    const hw = vp.w * 0.5, hh = vp.h * 0.5;
    const dx = (hw - b.tx) / s1 - (hw - a.tx) / s0;
    const dy = (hh - b.ty) / s1 - (hh - a.ty) / s0;
    const avgS = Math.sqrt(s0 * s1);
    const panScreens = (Math.hypot(dx, dy) * avgS) / vp.w;
    const effort = clamp(zoomDelta * 0.75 + panScreens * 0.55, 0, 1.25);
    return baseSecs * (0.92 + 0.24 * effort);
  }

  const player = {
    step: 0,
    overview: false,
    peek: null,
    previewAll: false,
    endingOverview: false
  };

  function isNodeRevealed(nid) {
    const r = rankMap.get(nid);
    return r !== undefined && r <= player.step;
  }
  function isFreeRevealed(fid) {
    if (player.previewAll) return true;
    const nearest = freeNearestMap.get(fid);
    return nearest ? isNodeRevealed(nearest) : false;
  }
  function isInCurrentStep(nid) {
    const g = DATA.steps[player.step] || [];
    return g.includes(nid);
  }
  function isInFocusSet(nid) {
    if (player.peek) return player.peek === nid;
    return isInCurrentStep(nid);
  }
  function nodeVisual(nid) {
    const r = rankMap.get(nid);
    if (r === undefined) return 'hidden';
    if (r > player.step) return player.previewAll ? 'ghost' : 'hidden';
    if (player.overview) return 'revealed';
    if (player.peek === nid) return 'peeking';
    if (isInCurrentStep(nid)) return player.peek ? 'current_dimmed' : 'current';
    return 'revealed';
  }
  function edgeVisual(e) {
    const ok = isNodeRevealed(e.from) && isNodeRevealed(e.to);
    if (!ok) return player.previewAll ? 'pending_ghost' : 'hidden';
    if (!player.overview && isInFocusSet(e.to)) return 'highlighted';
    return 'revealed';
  }
  function targetHighlightStrength(vis) {
    if (vis === 'current') return 1.0;
    if (vis === 'current_dimmed') return 0.35;
    return 0.0;
  }
  function targetCamera() {
    const vp = viewportSize();
    if (player.overview) {
      const rects = [];
      for (const n of DATA.nodes) {
        if (player.previewAll || isNodeRevealed(n.id)) rects.push(nodeRects.get(n.id));
      }
      for (const f of DATA.frees) {
        if (isFreeRevealed(f.id)) rects.push(freeVisualRect(f));
      }
      const u = unionRects(rects);
      return u ? overviewBoundsCamera(vp, u) : { s: 1, tx: vp.w * 0.5, ty: vp.h * 0.5 };
    } else {
      const focus = player.peek ? [player.peek] : (DATA.steps[player.step] || []);
      const focusSet = new Set(focus);
      const focusGroups = new Set();
      for (const nid of focus) {
        const n = nodeMap.get(nid);
        if (n && n.group_id) focusGroups.add(n.group_id);
      }
      const rects = focus.map((id) => nodeRects.get(id)).filter(Boolean);
      for (const f of DATA.frees) {
        const lockedWithFocus = f.group_id && focusGroups.has(f.group_id);
        let companion = false;
        if (f.kind === 'frame') {
          const fr = freeRects.get(f.id);
          let hasFocus = false, hasOther = false;
          for (const n of DATA.nodes) {
            const nr = nodeRects.get(n.id);
            if (rectContains(fr, nr.x + nr.w * 0.5, nr.y + nr.h * 0.5)) {
              if (focusSet.has(n.id)) hasFocus = true;
              else if (isNodeRevealed(n.id)) hasOther = true;
            }
          }
          companion = hasFocus && !hasOther;
        } else if (f.kind === 'label') {
          const nearest = freeNearestMap.get(f.id);
          if (nearest && focusSet.has(nearest)) {
            const nr = nodeRects.get(nearest);
            if (nr && rectEdgeDist(freeRects.get(f.id), nr) <= 140) companion = true;
          }
        }
        if (lockedWithFocus || companion) rects.push(freeVisualRect(f));
      }
      const u = unionRects(rects);
      return u ? focusBoundsCamera(vp, u, focus.length > 1) : { s: 1, tx: vp.w * 0.5, ty: vp.h * 0.5 };
    }
  }

  // =========================================================================
  // 4. 动画轨道（与 ui/play_anim.rs 完全同时间线）
  // =========================================================================
  function settledTrack(vis) {
    return { targetVisible: vis, startedAt: -100, stagger: 0, fromValue: vis ? 1 : 0 };
  }
  function evalTrack(tr, now, delay, dur, easeFn) {
    const effDelay = tr.targetVisible ? delay + tr.stagger : 0;
    const elapsed = now - tr.startedAt - effDelay;
    if (elapsed <= 0) return tr.fromValue;
    if (dur <= 0 || elapsed >= dur) return tr.targetVisible ? 1 : 0;
    const eased = easeFn(clamp(elapsed / dur, 0, 1));
    const to = tr.targetVisible ? 1 : 0;
    return tr.fromValue + (to - tr.fromValue) * eased;
  }
  function trackActive(tr, now, maxDelay, maxDur) {
    const effDelay = tr.targetVisible ? maxDelay + tr.stagger : 0;
    return (now - tr.startedAt) < (effDelay + maxDur);
  }
  function evalScalar(sc, now, dur, easeFn) {
    const elapsed = now - sc.startedAt;
    if (elapsed <= 0) return sc.from;
    if (dur <= 0 || elapsed >= dur) return sc.to;
    return sc.from + (sc.to - sc.from) * easeFn(clamp(elapsed / dur, 0, 1));
  }

  const anim = {
    nodes: new Map(),
    highlights: new Map(),
    edges: new Map(),
    frees: new Map(),
    ghostPreview: settledTrack(false),
    hud: { targetVisible: true, startedAt: 0, stagger: 0, fromValue: 0 }
  };

  const camAnim = {
    from: { s: 1, tx: 0, ty: 0 },
    to: { s: 1, tx: 0, ty: 0 },
    vp: viewportSize(),
    startSecs: 0,
    durationSecs: 0,
    active: false
  };

  function sampleCam(now) {
    if (!camAnim.active || camAnim.durationSecs <= 0) return camAnim.to;
    const raw = clamp((now - camAnim.startSecs) / camAnim.durationSecs, 0, 1);
    if (raw >= 1) {
      camAnim.active = false;
      return camAnim.to;
    }
    return interpolateCamera(camAnim.from, camAnim.to, camAnim.vp, EASE_CAMERA(raw));
  }
  function animateCamTo(target, now) {
    const vp = viewportSize();
    const cur = sampleCam(now);
    const dur = recommendedPlayDuration(cur, target, vp, MOTION.cameraPlay);
    camAnim.from = cur;
    camAnim.to = target;
    camAnim.vp = vp;
    camAnim.startSecs = now;
    camAnim.durationSecs = dur;
    camAnim.active = true;
  }
  function snapCamTo(target) {
    camAnim.from = target;
    camAnim.to = target;
    camAnim.vp = viewportSize();
    camAnim.active = false;
  }

  function initAnim(now) {
    for (const n of DATA.nodes) {
      anim.nodes.set(n.id, settledTrack(isNodeRevealed(n.id)));
      const hl = targetHighlightStrength(nodeVisual(n.id));
      anim.highlights.set(n.id, { from: 0, to: hl, startedAt: now });
    }
    for (const e of DATA.edges) {
      const vis = isNodeRevealed(e.from) && isNodeRevealed(e.to);
      anim.edges.set(e.id, settledTrack(vis));
    }
    for (const f of DATA.frees) {
      anim.frees.set(f.id, settledTrack(isFreeRevealed(f.id)));
    }
    anim.ghostPreview = settledTrack(false);
    anim.hud = settledTrack(isEmbeddedPassive());
  }

  function snapAnimToState() {
    anim.ghostPreview = settledTrack(player.previewAll);
    for (const n of DATA.nodes) {
      anim.nodes.set(n.id, settledTrack(isNodeRevealed(n.id)));
      const hl = targetHighlightStrength(nodeVisual(n.id));
      anim.highlights.set(n.id, { from: hl, to: hl, startedAt: -100 });
    }
    for (const e of DATA.edges) {
      anim.edges.set(e.id, settledTrack(isNodeRevealed(e.from) && isNodeRevealed(e.to)));
    }
    for (const f of DATA.frees) {
      anim.frees.set(f.id, settledTrack(isFreeRevealed(f.id)));
    }
  }

  function ghostFactor(now) {
    if (anim.ghostPreview.targetVisible) {
      return evalTrack(anim.ghostPreview, now, MOTION.ghostFadeDelay, MOTION.ghostFade, EASE_STD);
    }
    return evalTrack(anim.ghostPreview, now, 0, MOTION.ghostHide, EASE_STD);
  }

  function syncAnim(now) {
    const curGroup = DATA.steps[player.step] || [];
    const staggerFor = (nid) => {
      const pos = curGroup.indexOf(nid);
      return pos >= 0 ? pos * MOTION.stepStagger : 0;
    };

    if (anim.ghostPreview.targetVisible !== player.previewAll) {
      anim.ghostPreview = {
        targetVisible: player.previewAll,
        startedAt: now,
        stagger: 0,
        fromValue: ghostFactor(now)
      };
    }

    for (const n of DATA.nodes) {
      const target = isNodeRevealed(n.id);
      const prev = anim.nodes.get(n.id) || settledTrack(false);
      if (prev.targetVisible !== target) {
        const curVal = evalTrack(prev, now, MOTION.nodeFadeDelay, MOTION.nodeFade, EASE_STD);
        anim.nodes.set(n.id, {
          targetVisible: target,
          startedAt: now,
          stagger: target ? staggerFor(n.id) : 0,
          fromValue: curVal
        });
      }
      const targetHl = targetHighlightStrength(nodeVisual(n.id));
      const prevHl = anim.highlights.get(n.id) || { from: 0, to: 0, startedAt: -100 };
      if (Math.abs(prevHl.to - targetHl) > 1e-3) {
        anim.highlights.set(n.id, {
          from: evalScalar(prevHl, now, MOTION.highlightFade, EASE_STD),
          to: targetHl,
          startedAt: now
        });
      }
    }

    for (const e of DATA.edges) {
      const target = isNodeRevealed(e.from) && isNodeRevealed(e.to);
      const prev = anim.edges.get(e.id) || settledTrack(false);
      if (prev.targetVisible !== target) {
        const curVal = evalTrack(prev, now, MOTION.edgeDrawDelay, MOTION.edgeDraw, EASE_EDGE);
        anim.edges.set(e.id, {
          targetVisible: target,
          startedAt: now,
          stagger: target ? staggerFor(e.to) : 0,
          fromValue: curVal
        });
      }
    }

    for (const f of DATA.frees) {
      const nearest = freeNearestMap.get(f.id);
      const target = nearest ? isNodeRevealed(nearest) : false;
      const prev = anim.frees.get(f.id) || settledTrack(false);
      if (prev.targetVisible !== target) {
        const curVal = evalTrack(prev, now, MOTION.freeFadeDelay, MOTION.freeFade, EASE_STD);
        anim.frees.set(f.id, {
          targetVisible: target,
          startedAt: now,
          stagger: target && nearest ? staggerFor(nearest) : 0,
          fromValue: curVal
        });
      }
    }
  }

  function setHudVisible(vis, now) {
    if (anim.hud.targetVisible !== vis) {
      const cur = evalTrack(anim.hud, now, 0, MOTION.hudFade, EASE_STD);
      anim.hud = { targetVisible: vis, startedAt: now, stagger: 0, fromValue: cur };
      scheduleFrame();
    }
  }

  function anyAnimating(now) {
    if (camAnim.active && (now - camAnim.startSecs) < camAnim.durationSecs) return true;
    if (trackActive(anim.hud, now, 0, MOTION.hudFade)) return true;
    const gDur = anim.ghostPreview.targetVisible ? MOTION.ghostFade : MOTION.ghostHide;
    if (trackActive(anim.ghostPreview, now, MOTION.ghostFadeDelay, gDur)) return true;
    for (const sc of anim.highlights.values()) {
      if ((now - sc.startedAt) < MOTION.highlightFade) return true;
    }
    for (const tr of anim.nodes.values()) {
      if (trackActive(tr, now, MOTION.nodeScaleDelay, Math.max(MOTION.nodeScale, MOTION.nodeFade))) return true;
    }
    for (const tr of anim.edges.values()) {
      if (trackActive(tr, now, MOTION.edgeArrowDelay, Math.max(MOTION.edgeArrowFade, MOTION.edgeDraw))) return true;
    }
    for (const tr of anim.frees.values()) {
      if (trackActive(tr, now, MOTION.freeFadeDelay, MOTION.freeFade)) return true;
    }
    return false;
  }

  // =========================================================================
  // 5. 帧渲染
  // =========================================================================
  function updateHudControls() {
    const canPrev = player.step > 0 || player.overview || player.peek !== null || freeCamera;
    hudPrevBtn.disabled = !canPrev;
    hudCurEl.textContent = String(player.step + 1).padStart(2, '0');
    hudOverviewBtn.classList.toggle('active', player.overview);
    hudZoomEl.classList.toggle('free', freeCamera);
    if (hudBarFillEl) {
      const pct = clamp(((player.step + 1) / Math.max(1, DATA.steps.length)) * 100, 0, 100);
      hudBarFillEl.style.width = pct.toFixed(2) + '%';
    } else {
      for (let i = 0; i < hudDotEls.length; i++) {
        const dot = hudDotEls[i];
        if (i === player.step) {
          dot.style.width = '14px';
          dot.style.background = 'var(--ui-accent)';
        } else if (i < player.step) {
          dot.style.width = '5px';
          dot.style.background = isDark ? '#aeaeb2' : '#8e8e93';
        } else {
          dot.style.width = '5px';
          dot.style.background = isDark ? '#48484a' : '#d1d1d6';
        }
      }
    }
  }

  let rafId = null;
  function scheduleFrame() {
    if (rafId === null) {
      rafId = requestAnimationFrame(renderFrame);
    }
  }
  themeRenderHook = () => {
    updateHudControls();
    scheduleFrame();
  };

  function renderFrame() {
    rafId = null;
    const now = nowSecs();
    const cam = sampleCam(now);
    const ghost = ghostFactor(now);

    // 1. 世界变换与世界锁定点阵网格
    worldEl.style.transform = `translate3d(${cam.tx.toFixed(3)}px, ${cam.ty.toFixed(3)}px, 0) scale(${cam.s.toFixed(6)})`;
    const gridSpacing = BASE_DOT_SPACING * cam.s;
    const gridOpacity = clamp((cam.s - DOT_FADE_MIN) / (DOT_FADE_MAX - DOT_FADE_MIN), 0, 1);
    if (gridOpacity > 0.01 && gridSpacing > 0.5) {
      dotGridEl.style.opacity = gridOpacity.toFixed(3);
      dotGridEl.style.backgroundSize = `${gridSpacing.toFixed(3)}px ${gridSpacing.toFixed(3)}px`;
      dotGridEl.style.backgroundPosition = `${(cam.tx - gridSpacing * 0.5).toFixed(3)}px ${(cam.ty - gridSpacing * 0.5).toFixed(3)}px`;
    } else {
      dotGridEl.style.opacity = '0';
    }

    // 2. 卡片
    for (const n of DATA.nodes) {
      const el = nodeEls.get(n.id);
      const vis = nodeVisual(n.id);
      const tr = anim.nodes.get(n.id);
      let opacity, offsetY;
      if (vis === 'ghost') {
        opacity = GHOST_NODE_OPACITY * ghost;
        offsetY = 0;
      } else {
        opacity = evalTrack(tr, now, MOTION.nodeFadeDelay, MOTION.nodeFade, EASE_STD);
        if (!tr.targetVisible && ghost > 0.005) {
          opacity = Math.max(opacity, GHOST_NODE_OPACITY * ghost);
          offsetY = 0;
        } else {
          const slide = evalTrack(tr, now, MOTION.nodeScaleDelay, MOTION.nodeScale, EASE_SPRING);
          offsetY = (1 - slide) * 14.0;
        }
      }

      if (opacity <= 0.003) {
        el.style.visibility = 'hidden';
        el.style.pointerEvents = 'none';
        continue;
      }
      el.style.visibility = 'visible';
      el.style.opacity = opacity.toFixed(4);
      const clickable = player.previewAll || isNodeRevealed(n.id);
      el.style.pointerEvents = clickable ? 'auto' : 'none';
      el.classList.toggle('clickable', clickable);

      const rotPart = (n.kind !== 'video' && Math.abs(n.rotation) > 0.01) ? ` rotate(${n.rotation}deg)` : '';
      el.style.transform = `translate3d(0, ${offsetY.toFixed(2)}px, 0)${rotPart}`;

      const hl = clamp(evalScalar(anim.highlights.get(n.id), now, MOTION.highlightFade, EASE_STD), 0, 1);
      const isPeeking = vis === 'peeking';
      const shadowAlpha = isPeeking ? 1.0 : clamp((hl - 0.35) / 0.65, 0, 1);

      const FOCUS_RING_LIGHT = {
        default: '125, 122, 114',
        soft: '156, 146, 130',
        dark: '74, 72, 67',
        accent: '184, 92, 63',
        sticky: '196, 154, 82',
        sage: '106, 148, 111',
        sky: '100, 139, 176',
        rose: '194, 118, 110',
        lavender: '138, 119, 176',
        code: '90, 87, 81'
      };
      const FOCUS_RING_DARK = {
        default: '142, 138, 128',
        soft: '158, 149, 133',
        dark: '184, 178, 166',
        accent: '212, 122, 93',
        sticky: '201, 165, 92',
        sage: '127, 168, 134',
        sky: '124, 166, 204',
        rose: '207, 134, 126',
        lavender: '166, 146, 204',
        code: '138, 134, 124'
      };
      const ringKey = n.kind === 'code' ? 'code' : (n.style || 'default');
      const ringMap = isDark ? FOCUS_RING_DARK : FOCUS_RING_LIGHT;
      const ringRgb = ringMap[ringKey] || ringMap.default;

      const shadows = [];
      if (!n.no_ring) {
        if (hl > 0.01) {
          const gapRgb = isDark ? '23, 22, 20' : '250, 249, 245';
          shadows.push(`0 0 0 3px rgba(${gapRgb}, ${clamp(hl * 2.5, 0, 1).toFixed(3)})`);
          shadows.push(`0 0 0 5px rgba(${ringRgb}, ${hl.toFixed(3)})`);
        }
        if (shadowAlpha > 0.01) {
          const shRgb = isDark ? '0, 0, 0' : '20, 20, 19';
          const shBase = isDark ? 0.36 : 0.10;
          shadows.push(`0 12px 32px rgba(${shRgb}, ${(shBase * shadowAlpha).toFixed(4)})`);
        }
      }
      el.style.boxShadow = shadows.length ? shadows.join(', ') : 'none';
      const peekEl = nodePeekEls.get(n.id);
      peekEl.style.borderColor = `rgb(${ringRgb})`;
      peekEl.style.opacity = isPeeking ? '1' : '0';
      nodeGhostEls.get(n.id).style.opacity = vis === 'ghost' ? '1' : '0';
    }

    // 3. 连线
    for (const e of DATA.edges) {
      const dom = edgeDom.get(e.id);
      const geo = edgeGeos.get(e.id);
      if (!dom || !geo) continue;
      const vis = edgeVisual(e);
      const tr = anim.edges.get(e.id);
      let draw, arrowOp, labelOp;
      if (vis === 'pending_ghost') {
        if (ghost > 0.005) {
          draw = 1; arrowOp = GHOST_EDGE_ARROW_OPACITY * ghost; labelOp = GHOST_EDGE_LABEL_OPACITY * ghost;
        } else {
          draw = 0; arrowOp = 0; labelOp = 0;
        }
      } else {
        draw = evalTrack(tr, now, MOTION.edgeDrawDelay, MOTION.edgeDraw, EASE_EDGE);
        arrowOp = evalTrack(tr, now, MOTION.edgeArrowDelay, MOTION.edgeArrowFade, EASE_STD);
        labelOp = evalTrack(tr, now, MOTION.edgeLabelDelay, MOTION.edgeLabelFade, EASE_STD);
        if (!tr.targetVisible && ghost > 0.005) {
          draw = 1;
          arrowOp = Math.max(arrowOp, GHOST_EDGE_ARROW_OPACITY * ghost);
          labelOp = Math.max(labelOp, GHOST_EDGE_LABEL_OPACITY * ghost);
        }
      }

      const isGhostEdge = (vis === 'pending_ghost' || vis === 'hidden') && ghost > 0.005;
      const tplId = document.documentElement.dataset.template || 'beige';
      const edgePal = tplId === 'slate'
        ? { hlD: '#60a5fa', hlL: '#3b6fe8', revD: 'rgba(96, 165, 250, 0.50)', revL: 'rgba(59, 111, 232, 0.42)', pendD: '57, 70, 89', pendL: '203, 213, 225' }
        : tplId === 'editorial'
        ? { hlD: '#d4d4d8', hlL: '#18181b', revD: 'rgba(212, 212, 216, 0.48)', revL: 'rgba(24, 24, 27, 0.40)', pendD: '63, 63, 70', pendL: '212, 212, 216' }
        : { hlD: '#d98468', hlL: '#cc785c', revD: 'rgba(217, 132, 104, 0.50)', revL: 'rgba(204, 120, 92, 0.42)', pendD: '73, 69, 62', pendL: '212, 202, 187' };
      let strokeColor;
      if (vis === 'highlighted') strokeColor = isDark ? edgePal.hlD : edgePal.hlL;
      else if (isGhostEdge) {
        const pendRgb = isDark ? edgePal.pendD : edgePal.pendL;
        strokeColor = `rgba(${pendRgb}, ${(0.55 * ghost).toFixed(4)})`;
      } else {
        strokeColor = isDark ? edgePal.revD : edgePal.revL;
      }

      if (draw <= 0.003) {
        dom.path.style.visibility = 'hidden';
      } else {
        dom.path.style.visibility = 'visible';
        dom.path.setAttribute('stroke', strokeColor);
        dom.path.setAttribute('stroke-width', Math.max(2.5, 0.8 / Math.max(cam.s, 0.08)).toFixed(2));
        if (isGhostEdge) {
          const dashW = clamp(5.5 / Math.max(cam.s, 0.08), 8, 26);
          const gapW = clamp(5.0 / Math.max(cam.s, 0.08), 7, 22);
          dom.path.setAttribute('stroke-dasharray', `${dashW.toFixed(1)} ${gapW.toFixed(1)}`);
          dom.path.setAttribute('stroke-dashoffset', '0');
        } else if (draw >= 0.999) {
          dom.path.removeAttribute('stroke-dasharray');
          dom.path.removeAttribute('stroke-dashoffset');
        } else {
          dom.path.setAttribute('stroke-dasharray', String(geo.totalLen));
          dom.path.setAttribute('stroke-dashoffset', String(geo.totalLen * (1 - draw)));
        }
      }

      if (arrowOp <= 0.01) {
        dom.arrow.style.visibility = 'hidden';
      } else {
        dom.arrow.style.visibility = 'visible';
        dom.arrow.setAttribute('fill', strokeColor);
        dom.arrow.setAttribute('fill-opacity', arrowOp.toFixed(3));
      }

      if (dom.labelEl) {
        if (labelOp <= 0.01) {
          dom.labelEl.style.visibility = 'hidden';
        } else {
          dom.labelEl.style.visibility = 'visible';
          dom.labelEl.style.opacity = labelOp.toFixed(3);
        }
      }
    }

    // 4. 自由元素
    for (const f of DATA.frees) {
      const el = freeEls.get(f.id);
      const tr = anim.frees.get(f.id);
      let op = evalTrack(tr, now, MOTION.freeFadeDelay, MOTION.freeFade, EASE_STD);
      if (!tr.targetVisible && ghost > 0.005) op = Math.max(op, GHOST_NODE_OPACITY * ghost);
      if (op <= 0.005) {
        el.style.visibility = 'hidden';
      } else {
        el.style.visibility = 'visible';
        el.style.opacity = op.toFixed(3);
      }
    }

    // 5. HUD 与缩放百分比
    const hudOp = evalTrack(anim.hud, now, 0, MOTION.hudFade, EASE_STD);
    hudWrap.style.opacity = hudOp.toFixed(3);
    const hudInteractive = hudOp > 0.05 ? 'auto' : 'none';
    hudBar.style.pointerEvents = hudInteractive;
    hudZoomEl.style.pointerEvents = hudInteractive;
    hudZoomEl.textContent = Math.round(cam.s * 100) + '%';

    if (anyAnimating(now)) scheduleFrame();
  }

  // =========================================================================
  // 6. 交互逻辑（1:1 播放状态机 + 方案 A 自由缩放平移与一键归位）
  // =========================================================================
  let freeCamera = false;
  let lastViewport = viewportSize();
  // 全视口套壳 iframe 可传 ?standalone=1 显式启用完整独立播放手感（滚轮缩放、HUD 自动隐藏、上滑全景）
  const isStandaloneParam = (() => {
    try {
      const v = (new URLSearchParams(location.search).get('standalone') || '').trim().toLowerCase();
      return v === '1' || v === 'true';
    } catch (_e) {
      return false;
    }
  })();
  const isEmbedded = (() => {
    if (isStandaloneParam) return false;
    try { return window.self !== window.top; }
    catch (_) { return true; }
  })();
  function isEmbeddedPassive() {
    return isEmbedded && !isFullscreen();
  }
  function setFreeCamera(next) {
    const changed = freeCamera !== next;
    freeCamera = next;
    stageEl.style.touchAction = (isEmbeddedPassive() && !freeCamera) ? 'pan-y' : 'none';
    if (changed) updateHudControls();
  }
  setFreeCamera(false);

  function zoomCameraAround(cam, ax, ay, factor) {
    const newS = clamp(cam.s * factor, MIN_ZOOM, MAX_ZOOM);
    const wx = (ax - cam.tx) / cam.s;
    const wy = (ay - cam.ty) / cam.s;
    return { s: newS, tx: ax - wx * newS, ty: ay - wy * newS };
  }

  function panCameraBy(dx, dy) {
    const cam = sampleCam(nowSecs());
    snapCamTo({ s: cam.s, tx: cam.tx + dx, ty: cam.ty + dy });
    setFreeCamera(true);
    scheduleFrame();
  }

  function zoomCameraAt(ax, ay, factor) {
    const cam = sampleCam(nowSecs());
    snapCamTo(zoomCameraAround(cam, ax, ay, factor));
    setFreeCamera(true);
    scheduleFrame();
  }

  function resetFreeCamera() {
    setFreeCamera(false);
    animateCamTo(targetCamera(), nowSecs());
    scheduleFrame();
  }

  const cpRootEl = document.getElementById('chapter-progress');
  const cpSegEls = Array.from(document.querySelectorAll('#chapter-progress .cp-seg'));
  const cpLabelEl = document.getElementById('cp-label');
  const cpTitleEl = document.getElementById('cp-title');
  const hudProgressBtn = document.getElementById('hud-progress');

  function updateChapterProgress() {
    const hasProgress = Boolean(showProgress && DATA.chapters && DATA.chapters.length > 0 && cpSegEls.length > 0);
    stageEl.classList.toggle('has-progress', hasProgress);
    if (!DATA.chapters || DATA.chapters.length === 0 || cpSegEls.length === 0) return;
    if (cpRootEl) {
      cpRootEl.style.display = showProgress ? 'flex' : 'none';
    }
    if (hudProgressBtn) {
      hudProgressBtn.classList.toggle('active', showProgress);
    }
    let activeTitle = '';
    DATA.chapters.forEach((ch, idx) => {
      const segEl = cpSegEls[idx];
      if (!segEl) return;
      const fillEl = segEl.querySelector('.cp-fill');
      let fill = 0;
      let isActive = false;
      if (player.step >= ch.end_step) {
        fill = 100;
      } else if (player.step >= ch.start_step) {
        isActive = true;
        fill = clamp(((player.step - ch.start_step + 1) / Math.max(1, ch.step_count)) * 100, 0, 100);
        if (ch.title) activeTitle = ch.title;
      }
      segEl.classList.toggle('active', isActive);
      if (fillEl) fillEl.style.width = fill.toFixed(2) + '%';
    });
    if (cpLabelEl && cpTitleEl) {
      if (activeTitle) {
        cpTitleEl.textContent = activeTitle;
        cpLabelEl.style.display = 'flex';
      } else {
        cpLabelEl.style.display = 'none';
      }
    }
  }

  if (hudProgressBtn) {
    hudProgressBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      showProgress = !showProgress;
      updateChapterProgress();
      if (!freeCamera) {
        animateCamTo(targetCamera(), nowSecs());
        scheduleFrame();
      }
    });
  }

  cpSegEls.forEach((segEl) => {
    segEl.addEventListener('click', (ev) => {
      ev.stopPropagation();
      const targetStep = Number(segEl.getAttribute('data-start'));
      if (!Number.isFinite(targetStep) || targetStep < 0 || targetStep >= DATA.steps.length) return;
      player.step = targetStep;
      player.overview = false;
      player.previewAll = false;
      player.endingOverview = false;
      player.peek = null;
      syncPlayback(true);
    });
  });

  // =========================================================================
  // 6b. 视频卡片播放编排（自动起播、200ms 缓冲、R/K/M 快捷键与条件 HUD）
  // =========================================================================
  let activeVideoStep = null;
  let videoLeadTimer = null;
  let videoSessionMuteOverride = null; // null | boolean

  function clearVideoLeadTimer() {
    if (videoLeadTimer !== null) {
      clearTimeout(videoLeadTimer);
      videoLeadTimer = null;
    }
  }

  function getActiveStepVideos() {
    if (player.overview || player.previewAll || player.endingOverview) return [];
    const ids = DATA.steps[player.step] || [];
    const vids = [];
    for (const nid of ids) {
      const el = nodeEls.get(nid);
      if (!el) continue;
      el.querySelectorAll('video.video-media').forEach((v) => vids.push(v));
    }
    return vids;
  }

  let videoTrimRafId = null;

  function getVideoTrim(v) {
    const startRaw = parseFloat(v.dataset.videoTrimStart || '0');
    const endRaw = parseFloat(v.dataset.videoTrimEnd || '0');
    const start = (Number.isFinite(startRaw) && startRaw > 0) ? startRaw : 0;
    let end = (Number.isFinite(endRaw) && endRaw > 0) ? endRaw : 0;
    if (end > 0 && end <= start) end = 0;
    return { start, end };
  }

  function getVideoSpeed(v) {
    const rate = parseFloat(v.dataset.videoSpeed || '1');
    return (Number.isFinite(rate) && rate >= 0.25 && rate <= 4) ? rate : 1;
  }

  function isVideoEnded(v) {
    return v.ended || v.dataset.trimEnded === '1';
  }

  function enforceVideoTrimBounds(v) {
    if (v.paused || v.seeking) return;
    const trim = getVideoTrim(v);
    if (trim.end > 0 && v.currentTime >= trim.end - 0.03) {
      const playback = v.dataset.videoPlayback || 'hold';
      if (playback === 'loop') {
        v.dataset.trimEnded = '';
        try { v.currentTime = trim.start; } catch (_e) {}
        playVideoSafe(v);
      } else {
        v.dataset.trimEnded = '1';
        try { v.pause(); } catch (_e) {}
        try { v.currentTime = trim.end; } catch (_e) {}
        updateVideoHud();
      }
    }
  }

  function ensureVideoTrimRaf() {
    if (videoTrimRafId !== null) return;
    const tick = () => {
      videoTrimRafId = null;
      const activeVideos = getActiveStepVideos();
      let needNext = false;
      for (const v of activeVideos) {
        const trim = getVideoTrim(v);
        if (trim.end > 0 && !v.paused && !isVideoEnded(v)) {
          enforceVideoTrimBounds(v);
          if (!v.paused && !isVideoEnded(v)) {
            needNext = true;
          }
        }
      }
      if (needNext) {
        videoTrimRafId = requestAnimationFrame(tick);
      }
    };
    videoTrimRafId = requestAnimationFrame(tick);
  }

  function pauseAllVideos(exceptSet) {
    for (const v of allVideoEls) {
      if (exceptSet && exceptSet.has(v)) continue;
      v.dataset.pendingTrimPlay = '';
      if (!v.paused) {
        try { v.pause(); } catch (_e) {}
      }
    }
  }

  function configureVideoEl(v) {
    const playback = v.dataset.videoPlayback || 'hold';
    const defaultMuted = v.dataset.videoMuted !== '0';
    const trim = getVideoTrim(v);
    const speed = getVideoSpeed(v);
    v.loop = (playback === 'loop' && trim.start <= 0 && trim.end <= 0);
    v.muted = (videoSessionMuteOverride !== null) ? videoSessionMuteOverride : defaultMuted;
    try {
      v.defaultPlaybackRate = speed;
      v.playbackRate = speed;
    } catch (_e) {}
  }

  function playVideoSafe(v) {
    try {
      const trim = getVideoTrim(v);
      if (trim.start > 0 && v.readyState < 1) {
        // Defer playback until metadata is ready so Safari/Firefox never flash trimmed-out intro frames.
        v.dataset.pendingTrimPlay = '1';
        if (v.networkState === 0 || v.networkState === 3) {
          try { v.load(); } catch (_e0) {}
        }
        return;
      }
      if (trim.start > 0 && v.currentTime < trim.start - 0.05) {
        try { v.currentTime = trim.start; } catch (_e1) {}
      }
      const p = v.play();
      if (p && typeof p.catch === 'function') {
        p.catch(() => {
          // 浏览器自动播放策略拦截有声播放时，优雅降级为静音重播以确保画面流畅不冻结
          if (!v.muted) {
            v.muted = true;
            updateVideoHud();
            try {
              const retry = v.play();
              if (retry && typeof retry.catch === 'function') retry.catch(() => {});
            } catch (_e2) {}
          }
        });
      }
    } catch (_e) {}
  }

  function updateVideoHud() {
    if (!hudVideoGroup) return;
    const activeVideos = getActiveStepVideos();
    if (activeVideos.length === 0) {
      hudVideoGroup.hidden = true;
      return;
    }
    hudVideoGroup.hidden = false;
    const isPlaying = (videoLeadTimer !== null) || activeVideos.some((v) => v.dataset.pendingTrimPlay === '1' || (!v.paused && !isVideoEnded(v)));
    const isMuted = activeVideos.every((v) => v.muted);
    if (vidPlayIco && vidPauseIco) {
      vidPlayIco.style.display = isPlaying ? 'none' : 'block';
      vidPauseIco.style.display = isPlaying ? 'block' : 'none';
    }
    if (hudVideoPlayPauseBtn) {
      const tip = isPlaying
        ? hudVideoPlayPauseBtn.dataset.titlePause
        : hudVideoPlayPauseBtn.dataset.titlePlay;
      if (tip) hudVideoPlayPauseBtn.title = tip;
    }
    if (vidVolOffIco && vidVolOnIco) {
      vidVolOffIco.style.display = isMuted ? 'block' : 'none';
      vidVolOnIco.style.display = isMuted ? 'none' : 'block';
    }
    if (hudVideoMuteBtn) {
      hudVideoMuteBtn.classList.toggle('active', !isMuted);
      const tip = isMuted
        ? hudVideoMuteBtn.dataset.titleMuted
        : hudVideoMuteBtn.dataset.titleUnmuted;
      if (tip) hudVideoMuteBtn.title = tip;
    }
  }

  function syncPlayVideos(instantStart) {
    const desiredStep = (player.overview || player.previewAll || player.endingOverview) ? null : player.step;
    if (desiredStep === activeVideoStep) {
      updateVideoHud();
      return;
    }
    clearVideoLeadTimer();
    activeVideoStep = desiredStep;
    videoSessionMuteOverride = null;

    const activeVideos = desiredStep === null ? [] : getActiveStepVideos();
    const activeSet = new Set(activeVideos);
    pauseAllVideos(activeSet);

    if (activeVideos.length === 0) {
      updateVideoHud();
      return;
    }

    for (const v of activeVideos) {
      const trim = getVideoTrim(v);
      v.dataset.trimEnded = '';
      configureVideoEl(v);
      try { v.pause(); } catch (_e) {}
      try { v.currentTime = trim.start; } catch (_e) {}
    }

    const startNowFn = () => {
      videoLeadTimer = null;
      if (activeVideoStep !== desiredStep) return;
      for (const v of activeVideos) {
        configureVideoEl(v);
        playVideoSafe(v);
      }
      updateVideoHud();
    };

    if (instantStart) {
      startNowFn();
    } else {
      // 常规切步给卡片淡入留 ~200ms 缓冲，避免首帧被淡入吃掉
      videoLeadTimer = setTimeout(startNowFn, 200);
      updateVideoHud();
    }
  }

  function doReplayVideo() {
    const activeVideos = getActiveStepVideos();
    if (activeVideos.length === 0) return;
    clearVideoLeadTimer();
    for (const v of activeVideos) {
      const trim = getVideoTrim(v);
      v.dataset.trimEnded = '';
      configureVideoEl(v);
      try { v.currentTime = trim.start; } catch (_e) {}
      playVideoSafe(v);
    }
    updateVideoHud();
  }

  function doTogglePauseVideo() {
    const activeVideos = getActiveStepVideos();
    if (activeVideos.length === 0) return;
    const anyRunning = (videoLeadTimer !== null) || activeVideos.some((v) => v.dataset.pendingTrimPlay === '1' || (!v.paused && !isVideoEnded(v)));
    clearVideoLeadTimer();
    if (anyRunning) {
      for (const v of activeVideos) {
        v.dataset.pendingTrimPlay = '';
        try { v.pause(); } catch (_e) {}
      }
    } else {
      for (const v of activeVideos) {
        const trim = getVideoTrim(v);
        configureVideoEl(v);
        if (isVideoEnded(v) || (trim.end > 0 && v.currentTime >= trim.end - 0.04)) {
          v.dataset.trimEnded = '';
          try { v.currentTime = trim.start; } catch (_e) {}
        }
        playVideoSafe(v);
      }
    }
    updateVideoHud();
  }

  function doToggleMuteVideo() {
    const activeVideos = getActiveStepVideos();
    if (activeVideos.length === 0) return;
    const allMuted = activeVideos.every((v) => v.muted);
    const nextMuted = !allMuted;
    videoSessionMuteOverride = nextMuted;
    for (const v of activeVideos) {
      v.muted = nextMuted;
    }
    updateVideoHud();
  }

  if (hudVideoPlayPauseBtn) {
    hudVideoPlayPauseBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      ev.currentTarget.blur();
      doTogglePauseVideo();
    });
  }
  if (hudVideoReplayBtn) {
    hudVideoReplayBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      ev.currentTarget.blur();
      doReplayVideo();
    });
  }
  if (hudVideoMuteBtn) {
    hudVideoMuteBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      ev.currentTarget.blur();
      doToggleMuteVideo();
    });
  }

  function syncPlayback(instantElements) {
    setFreeCamera(false);
    const now = nowSecs();
    if (instantElements) snapAnimToState();
    else syncAnim(now);
    animateCamTo(targetCamera(), now);
    updateHudControls();
    updateChapterProgress();
    syncPlayVideos(instantElements);
    pushPresenterState();
    scheduleFrame();
  }

  // --- 主窗口 ⇄ 离线双屏演讲者副窗（#presenter）postMessage 双向同步 ---
  const hudPresenterBtn = document.getElementById('hud-presenter');
  let presenterWin = null;

  function isPresenterOpen() {
    return Boolean(presenterWin && !presenterWin.closed);
  }

  function updatePresenterBtnState() {
    if (hudPresenterBtn) hudPresenterBtn.classList.toggle('active', isPresenterOpen());
  }

  function pushPresenterState() {
    if (!isPresenterOpen()) {
      presenterWin = null;
      updatePresenterBtnState();
      return;
    }
    try {
      presenterWin.postMessage({
        type: 'telluma-presenter',
        kind: 'state',
        step: player.step,
        overview: player.overview,
        endingOverview: player.endingOverview,
        previewAll: player.previewAll,
        theme: isDark ? 'dark' : 'light',
      }, '*');
    } catch (_e) {}
    updatePresenterBtnState();
  }

  function openOrTogglePresenter() {
    if (isPresenterOpen()) {
      try { presenterWin.close(); } catch (_e) {}
      presenterWin = null;
      updatePresenterBtnState();
      return;
    }
    const baseUrl = location.href.split('#')[0];
    try {
      presenterWin = window.open(
        baseUrl + '#presenter',
        'telluma-presenter',
        'width=1040,height=680,resizable=yes,scrollbars=no'
      );
    } catch (_e) {
      presenterWin = null;
    }
    updatePresenterBtnState();
    if (isPresenterOpen()) {
      setTimeout(pushPresenterState, 120);
      setTimeout(pushPresenterState, 420);
    }
  }

  if (hudPresenterBtn) {
    hudPresenterBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      ev.currentTarget.blur();
      openOrTogglePresenter();
    });
  }

  window.addEventListener('message', (ev) => {
    const msg = ev && ev.data;
    if (!msg || typeof msg !== 'object' || msg.type !== 'telluma-presenter') return;
    if (ev.source && ev.source !== window && (!presenterWin || presenterWin.closed)) {
      presenterWin = ev.source;
    }
    if (msg.kind === 'closed') {
      presenterWin = null;
      updatePresenterBtnState();
    } else if (msg.kind === 'ready') {
      pushPresenterState();
    } else if (msg.kind === 'cmd') {
      if (msg.cmd === 'next') doNext();
      else if (msg.cmd === 'prev') doPrev();
      else if (msg.cmd === 'overview') doToggleOverview();
      else if (msg.cmd === 'home') doHome();
      else if (msg.cmd === 'end') doEnd();
      else if (msg.cmd === 'escape') {
        if (freeCamera) resetFreeCamera();
        else if (player.overview || player.previewAll) {
          if (!player.endingOverview || player.previewAll) {
            player.overview = false;
            player.previewAll = false;
            player.endingOverview = false;
            syncPlayback(false);
          }
        } else if (player.peek !== null) {
          player.peek = null;
          syncPlayback(false);
        }
      } else if (msg.cmd === 'theme') {
        manualTheme = isDark ? 'light' : 'dark';
        applyTheme(manualTheme === 'dark');
        pushPresenterState();
      } else if (msg.cmd === 'video-replay') {
        doReplayVideo();
      } else if (msg.cmd === 'video-pause') {
        doTogglePauseVideo();
      } else if (msg.cmd === 'video-mute') {
        doToggleMuteVideo();
      }
    }
  });

  const prevThemeHook = themeRenderHook;
  themeRenderHook = () => {
    if (prevThemeHook) prevThemeHook();
    pushPresenterState();
  };

  window.addEventListener('beforeunload', () => {
    if (isPresenterOpen()) {
      try { presenterWin.close(); } catch (_e) {}
    }
  });

  function advanceProgress() {
    if (player.step + 1 < DATA.steps.length) {
      player.step += 1;
      player.overview = false;
      player.endingOverview = false;
      player.peek = null;
    } else {
      player.overview = true;
      player.endingOverview = true;
    }
  }

  function doNext() {
    if (player.peek !== null && !player.overview) {
      player.peek = null;
      if (player.step + 1 < DATA.steps.length) advanceProgress();
      syncPlayback(false);
      return;
    }
    if (player.overview) {
      player.overview = false;
      player.previewAll = false;
      player.endingOverview = false;
      syncPlayback(false);
      return;
    }
    advanceProgress();
    syncPlayback(false);
  }

  function doPrev() {
    if (player.overview) {
      player.overview = false;
      player.previewAll = false;
      player.endingOverview = false;
    } else if (player.peek !== null) {
      player.peek = null;
    } else if (player.step > 0) {
      player.step -= 1;
    } else if (freeCamera) {
      resetFreeCamera();
      return;
    } else {
      return;
    }
    syncPlayback(false);
  }

  function doHome() {
    player.step = 0;
    player.overview = false;
    player.peek = null;
    player.previewAll = false;
    player.endingOverview = false;
    syncPlayback(true);
  }

  function doEnd() {
    player.step = DATA.steps.length - 1;
    player.overview = false;
    player.peek = null;
    player.previewAll = false;
    player.endingOverview = false;
    syncPlayback(true);
  }

  function doToggleOverview() {
    if (player.overview || player.previewAll) {
      player.overview = false;
      player.previewAll = false;
      player.endingOverview = false;
    } else {
      player.overview = true;
      player.endingOverview = false;
    }
    syncPlayback(false);
  }

  function doEnterPreviewAll() {
    if (player.previewAll && player.overview) return;
    player.previewAll = true;
    player.overview = true;
    player.endingOverview = false;
    syncPlayback(false);
  }

  let suppressClickUntil = 0;

  function handleClickNode(nid) {
    if (performance.now() < suppressClickUntil) return;
    const rank = rankMap.get(nid);
    if (rank === undefined) return;
    if (player.previewAll) {
      player.step = rank;
      player.previewAll = false;
      player.overview = false;
      player.endingOverview = false;
      player.peek = null;
      syncPlayback(true);
      return;
    }
    if (rank > player.step) return;
    if (isInCurrentStep(nid)) {
      if (player.peek !== null || player.overview || freeCamera) {
        player.peek = null;
        player.overview = false;
        player.endingOverview = false;
        syncPlayback(false);
      }
    } else {
      if (player.overview || player.peek !== nid || freeCamera) {
        player.overview = false;
        player.endingOverview = false;
        player.peek = nid;
        syncPlayback(false);
      }
    }
  }

  // 鼠标空闲/键盘翻页隐藏光标 + 底部边缘 HUD 触发（兼容桌面与触屏）
  let hudInitialLocked = false;
  let hudHovered = false;
  let pointerNearBottom = false;
  let touchHudActive = false;
  let touchHudTimer = null;
  let lastMouseX = -1, lastMouseY = -1;

  function refreshHud() {
    setHudVisible(isEmbeddedPassive() || hudInitialLocked || hudHovered || pointerNearBottom || touchHudActive, nowSecs());
  }
  function showTouchHud(autoHideMs) {
    touchHudActive = true;
    refreshHud();
    if (touchHudTimer) clearTimeout(touchHudTimer);
    touchHudTimer = setTimeout(() => {
      touchHudActive = false;
      touchHudTimer = null;
      refreshHud();
    }, autoHideMs || 3200);
  }
  function hideTouchHud() {
    touchHudActive = false;
    if (touchHudTimer) { clearTimeout(touchHudTimer); touchHudTimer = null; }
    refreshHud();
  }
  function hideCursorOnFlip() {
    stageEl.classList.add('cursor-hidden');
  }

  // 桌面左键拖拽平移 + 双击空白归位 + 点击右下角缩放比归位
  let mouseDrag = null;
  stageEl.addEventListener('mousedown', (ev) => {
    if (ev.button !== 0) return;
    if (ev.target && ev.target.closest && (ev.target.closest('#hud-bar') || ev.target.closest('#hud-zoom') || ev.target.closest('#chapter-progress'))) return;
    mouseDrag = {
      startX: ev.clientX,
      startY: ev.clientY,
      lastX: ev.clientX,
      lastY: ev.clientY,
      dragging: false
    };
  });

  stageEl.addEventListener('click', () => {
    if (performance.now() < suppressClickUntil) return;
    if (player.peek !== null) {
      player.peek = null;
      syncPlayback(false);
    }
  });

  stageEl.addEventListener('dblclick', (ev) => {
    if (ev.target && ev.target.closest && (ev.target.closest('#hud-bar') || ev.target.closest('#hud-zoom') || ev.target.closest('.card-node.clickable'))) return;
    if (freeCamera) {
      resetFreeCamera();
    }
  });

  hudZoomEl.title = '点击恢复当前步视角 (0 / Esc)';
  hudZoomEl.addEventListener('click', (ev) => {
    ev.stopPropagation();
    resetFreeCamera();
  });

  window.addEventListener('mousemove', (ev) => {
    if (Math.abs(ev.clientX - lastMouseX) > 2 || Math.abs(ev.clientY - lastMouseY) > 2) {
      stageEl.classList.remove('cursor-hidden');
      lastMouseX = ev.clientX;
      lastMouseY = ev.clientY;
    }
    if (mouseDrag) {
      const totalDist = Math.hypot(ev.clientX - mouseDrag.startX, ev.clientY - mouseDrag.startY);
      if (!mouseDrag.dragging && totalDist >= 5) {
        mouseDrag.dragging = true;
        stageEl.classList.add('grabbing');
      }
      if (mouseDrag.dragging) {
        const dx = ev.clientX - mouseDrag.lastX;
        const dy = ev.clientY - mouseDrag.lastY;
        mouseDrag.lastX = ev.clientX;
        mouseDrag.lastY = ev.clientY;
        panCameraBy(dx, dy);
      }
    }
    const near = (window.innerHeight - ev.clientY) <= 54;
    if (near !== pointerNearBottom) {
      pointerNearBottom = near;
      refreshHud();
    }
  });

  window.addEventListener('mouseup', () => {
    if (!mouseDrag) return;
    if (mouseDrag.dragging) {
      suppressClickUntil = performance.now() + 260;
      stageEl.classList.remove('grabbing');
    }
    mouseDrag = null;
  });

  // 方案 A：外接鼠标滚轮直接缩放 · Mac 触控板双指捏合缩放 + 双指滑动平移
  let wheelStreamMode = null; // 'zoom' | 'pan'
  let wheelStreamLastAt = 0;

  stageEl.addEventListener('wheel', (ev) => {
    // iframe 嵌入态（非全屏）：普通滚轮 / 触控板双指滑直接放行给外层网页原生滚动，仅 ⌘/Ctrl + 滚轮或双指捏合缩放
    if (isEmbeddedPassive() && !ev.ctrlKey && !ev.metaKey) {
      return;
    }
    ev.preventDefault();
    stageEl.classList.remove('cursor-hidden');
    const nowMs = performance.now();

    // 1. 触控板双指捏合（ctrlKey）或按住 ⌘/Ctrl + 滚轮：始终以指针为中心缩放
    if (ev.ctrlKey || ev.metaKey) {
      wheelStreamMode = 'zoom';
      wheelStreamLastAt = nowMs;
      const dy = ev.deltaMode === 1 ? ev.deltaY * 24 : (ev.deltaMode === 2 ? ev.deltaY * 240 : ev.deltaY);
      const factor = Math.exp(clamp(-dy * 0.01, -0.35, 0.35));
      zoomCameraAt(ev.clientX, ev.clientY, factor);
      return;
    }

    // 2. 区分外接鼠标滚轮与触控板双指滑动（带 180ms 惯性流锁定，避免触控板尾帧跳变）
    if (nowMs - wheelStreamLastAt > 180 || !wheelStreamMode) {
      if (ev.deltaMode !== 0) {
        wheelStreamMode = 'zoom';
      } else if (Math.abs(ev.deltaX) > 0 || !Number.isInteger(ev.deltaY) || (Math.abs(ev.deltaY) > 0 && Math.abs(ev.deltaY) < 48)) {
        wheelStreamMode = 'pan';
      } else {
        wheelStreamMode = 'zoom';
      }
    }
    wheelStreamLastAt = nowMs;

    if (wheelStreamMode === 'pan') {
      panCameraBy(-ev.deltaX, -ev.deltaY);
    } else {
      const dy = ev.deltaMode === 1 ? ev.deltaY * 24 : (ev.deltaMode === 2 ? ev.deltaY * 240 : ev.deltaY);
      const factor = Math.exp(clamp(-dy * 0.0025, -0.35, 0.35));
      zoomCameraAt(ev.clientX, ev.clientY, factor);
    }
  }, { passive: false });

  // 阻止旧版 Safari 触控板双指手势触发整页浏览器缩放
  stageEl.addEventListener('gesturestart', (ev) => ev.preventDefault(), { passive: false });
  stageEl.addEventListener('gesturechange', (ev) => ev.preventDefault(), { passive: false });

  hudBar.addEventListener('mouseenter', () => { hudHovered = true; refreshHud(); });
  hudBar.addEventListener('mouseleave', () => { hudHovered = false; refreshHud(); });
  hudZoomEl.addEventListener('mouseenter', () => { hudHovered = true; refreshHud(); });
  hudZoomEl.addEventListener('mouseleave', () => { hudHovered = false; refreshHud(); });
  hudBar.addEventListener('click', (ev) => ev.stopPropagation());
  hudPrevBtn.addEventListener('click', (ev) => { ev.currentTarget.blur(); doPrev(); });
  hudNextBtn.addEventListener('click', (ev) => { ev.currentTarget.blur(); doNext(); });

  // HUD 全景按钮：短按切换已揭示全景，触屏长按 >= 450ms 进入全部幽灵全景（对应桌面长按 F）
  let ovHoldTimer = null;
  let ovHoldFired = false;
  hudOverviewBtn.addEventListener('touchstart', () => {
    ovHoldFired = false;
    if (ovHoldTimer) clearTimeout(ovHoldTimer);
    ovHoldTimer = setTimeout(() => {
      ovHoldFired = true;
      suppressClickUntil = performance.now() + 400;
      doEnterPreviewAll();
    }, MOTION.fHoldThreshold * 1000);
  }, { passive: true });
  hudOverviewBtn.addEventListener('touchend', () => {
    if (ovHoldTimer) { clearTimeout(ovHoldTimer); ovHoldTimer = null; }
  }, { passive: true });
  hudOverviewBtn.addEventListener('touchcancel', () => {
    if (ovHoldTimer) { clearTimeout(ovHoldTimer); ovHoldTimer = null; }
  }, { passive: true });
  hudOverviewBtn.addEventListener('click', (ev) => {
    ev.currentTarget.blur();
    if (ovHoldFired) { ovHoldFired = false; return; }
    doToggleOverview();
  });

  // 全屏切换（iPhone Safari 等不支持 Fullscreen API 的环境自动隐藏该按钮）
  const supportsFullscreen = Boolean(
    document.documentElement.requestFullscreen || document.documentElement.webkitRequestFullscreen
  );
  if (!supportsFullscreen) {
    hudFsBtn.style.display = 'none';
  }
  function isFullscreen() {
    return Boolean(document.fullscreenElement || document.webkitFullscreenElement);
  }
  function updateFullscreenIcon() {
    const fs = isFullscreen();
    fsEnterIco.style.display = fs ? 'none' : 'block';
    fsExitIco.style.display = fs ? 'block' : 'none';
    hudFsBtn.classList.toggle('active', fs);
  }
  function toggleFullscreen() {
    if (isFullscreen()) {
      const fn = document.exitFullscreen || document.webkitExitFullscreen;
      if (fn) fn.call(document);
    } else {
      const el = document.documentElement;
      const fn = el.requestFullscreen || el.webkitRequestFullscreen;
      if (fn) fn.call(el);
    }
  }
  hudFsBtn.addEventListener('click', (ev) => { ev.currentTarget.blur(); toggleFullscreen(); });
  document.addEventListener('fullscreenchange', () => {
    updateFullscreenIcon();
    setFreeCamera(false);
    refreshHud();
    lastViewport = viewportSize();
    snapCamTo(targetCamera());
    scheduleFrame();
  });
  document.addEventListener('webkitfullscreenchange', () => {
    updateFullscreenIcon();
    setFreeCamera(false);
    refreshHud();
    lastViewport = viewportSize();
    snapCamTo(targetCamera());
    scheduleFrame();
  });

  // 手机 / 平板触屏手势：双指无级捏合缩放+平移、放大时单指自由拖动、常规态左右滑翻页、双击空白归位
  let touchState = null;
  let lastEmptyTapAt = 0;
  function touchDist(t0, t1) {
    return Math.hypot(t1.clientX - t0.clientX, t1.clientY - t0.clientY);
  }
  function touchMid(t0, t1) {
    return { x: (t0.clientX + t1.clientX) * 0.5, y: (t0.clientY + t1.clientY) * 0.5 };
  }
  stageEl.addEventListener('touchstart', (ev) => {
    if (ev.target && ev.target.closest && (ev.target.closest('#hud-bar') || ev.target.closest('#hud-zoom') || ev.target.closest('#chapter-progress'))) return;
    if (ev.touches.length === 1) {
      const t = ev.touches[0];
      touchState = {
        mode: freeCamera ? 'free-pan' : 'swipe',
        startX: t.clientX,
        startY: t.clientY,
        lastX: t.clientX,
        lastY: t.clientY,
        moved: false,
        startTime: performance.now(),
        targetCard: Boolean(ev.target && ev.target.closest && ev.target.closest('.card-node.clickable'))
      };
    } else if (ev.touches.length === 2) {
      const mid = touchMid(ev.touches[0], ev.touches[1]);
      touchState = {
        mode: 'pinch',
        lastDist: Math.max(10, touchDist(ev.touches[0], ev.touches[1])),
        lastX: mid.x,
        lastY: mid.y
      };
    }
  }, { passive: true });

  stageEl.addEventListener('touchmove', (ev) => {
    if (!touchState) return;
    if (ev.touches.length === 2) {
      const dist = Math.max(10, touchDist(ev.touches[0], ev.touches[1]));
      const mid = touchMid(ev.touches[0], ev.touches[1]);
      if (touchState.mode !== 'pinch') {
        touchState = { mode: 'pinch', lastDist: dist, lastX: mid.x, lastY: mid.y };
        return;
      }
      const dx = mid.x - touchState.lastX;
      const dy = mid.y - touchState.lastY;
      const ratio = dist / Math.max(10, touchState.lastDist);
      touchState.lastDist = dist;
      touchState.lastX = mid.x;
      touchState.lastY = mid.y;
      const cam = sampleCam(nowSecs());
      const panned = { s: cam.s, tx: cam.tx + dx, ty: cam.ty + dy };
      snapCamTo(zoomCameraAround(panned, mid.x, mid.y, ratio));
      setFreeCamera(true);
      suppressClickUntil = performance.now() + 350;
      scheduleFrame();
      return;
    }
    if (ev.touches.length === 1) {
      const t = ev.touches[0];
      if (touchState.mode === 'free-pan') {
        const dx = t.clientX - touchState.lastX;
        const dy = t.clientY - touchState.lastY;
        touchState.lastX = t.clientX;
        touchState.lastY = t.clientY;
        if (!touchState.moved && Math.hypot(t.clientX - touchState.startX, t.clientY - touchState.startY) >= 6) {
          touchState.moved = true;
        }
        if (touchState.moved) {
          panCameraBy(dx, dy);
        }
      } else if (touchState.mode === 'swipe') {
        touchState.lastX = t.clientX;
        touchState.lastY = t.clientY;
      }
    }
  }, { passive: true });

  stageEl.addEventListener('touchcancel', () => {
    touchState = null;
  }, { passive: true });

  stageEl.addEventListener('touchend', (ev) => {
    if (!touchState) return;
    const st = touchState;
    if (ev.touches.length === 1 && st.mode === 'pinch') {
      // 从双指松开剩单指时平滑衔接单指拖动
      const t = ev.touches[0];
      touchState = {
        mode: 'free-pan',
        startX: t.clientX,
        startY: t.clientY,
        lastX: t.clientX,
        lastY: t.clientY,
        moved: true,
        startTime: performance.now(),
        targetCard: false
      };
      return;
    }
    if (ev.touches.length > 0) return;
    touchState = null;

    if (st.mode === 'pinch') {
      suppressClickUntil = performance.now() + 350;
      return;
    }

    const dx = st.lastX - st.startX;
    const dy = st.lastY - st.startY;
    const absX = Math.abs(dx);
    const absY = Math.abs(dy);
    const dt = performance.now() - st.startTime;

    if (st.mode === 'free-pan') {
      if (st.moved) {
        suppressClickUntil = performance.now() + 300;
        return;
      }
      if (!st.targetCard && dt < 350) {
        const nowMs = performance.now();
        if (nowMs - lastEmptyTapAt < 320) {
          lastEmptyTapAt = 0;
          suppressClickUntil = nowMs + 350;
          resetFreeCamera();
          return;
        }
        lastEmptyTapAt = nowMs;
        if (touchHudActive || hudInitialLocked) {
          hudInitialLocked = false;
          hideTouchHud();
        } else {
          showTouchHud(3200);
        }
      }
      return;
    }

    if (absX >= 45 && absX > absY * 1.2 && dt < 900) {
      suppressClickUntil = performance.now() + 350;
      if (dx < 0) doNext();
      else doPrev();
    } else if (!isEmbeddedPassive() && absY >= 55 && absY > absX * 1.3 && dt < 900) {
      suppressClickUntil = performance.now() + 350;
      if (dy < 0) {
        if (!player.overview) doToggleOverview();
      } else if (player.overview) {
        doToggleOverview();
      } else {
        showTouchHud(3200);
      }
    } else if (absX < 12 && absY < 12 && dt < 350 && !st.targetCard) {
      if (player.peek !== null) {
        suppressClickUntil = performance.now() + 350;
        player.peek = null;
        syncPlayback(false);
      } else if (touchHudActive || hudInitialLocked) {
        hudInitialLocked = false;
        hideTouchHud();
      } else {
        showTouchHud(3200);
      }
    }
  }, { passive: true });

  stageEl.addEventListener('touchcancel', () => {
    touchState = null;
  }, { passive: true });

  // 键盘与翻页笔控制（含短按/长按 F）
  let fDown = false;
  let fHoldTriggered = false;
  let fHoldTimer = null;

  window.addEventListener('keydown', (ev) => {
    if (ev.metaKey || ev.ctrlKey || ev.altKey) return;
    const key = ev.key;
    if (key === 'ArrowRight' || key === 'ArrowDown' || key === ' ' || key === 'Enter' || key === 'PageDown') {
      ev.preventDefault();
      hideCursorOnFlip();
      doNext();
    } else if (key === 'ArrowLeft' || key === 'ArrowUp' || key === 'Backspace' || key === 'PageUp') {
      ev.preventDefault();
      hideCursorOnFlip();
      doPrev();
    } else if (key === 'Home') {
      ev.preventDefault();
      hideCursorOnFlip();
      doHome();
    } else if (key === 'End') {
      ev.preventDefault();
      hideCursorOnFlip();
      doEnd();
    } else if (key === 'o' || key === 'O') {
      ev.preventDefault();
      hideCursorOnFlip();
      doToggleOverview();
    } else if (key === 'p' || key === 'P') {
      if (!isEmbeddedPassive()) {
        ev.preventDefault();
        openOrTogglePresenter();
      }
    } else if (key === 'r' || key === 'R') {
      if (getActiveStepVideos().length > 0) {
        ev.preventDefault();
        doReplayVideo();
      }
    } else if (key === 'k' || key === 'K') {
      if (getActiveStepVideos().length > 0) {
        ev.preventDefault();
        doTogglePauseVideo();
      }
    } else if (key === 'm' || key === 'M') {
      if (getActiveStepVideos().length > 0) {
        ev.preventDefault();
        doToggleMuteVideo();
      }
    } else if (key === 'f' || key === 'F') {
      ev.preventDefault();
      if (ev.repeat || fDown) return;
      fDown = true;
      fHoldTriggered = false;
      fHoldTimer = setTimeout(() => {
        if (fDown) {
          fHoldTriggered = true;
          hideCursorOnFlip();
          doEnterPreviewAll();
        }
      }, MOTION.fHoldThreshold * 1000);
    } else if (key === '+' || key === '=') {
      ev.preventDefault();
      const vp = viewportSize();
      zoomCameraAt(vp.w * 0.5, vp.h * 0.5, 1.25);
    } else if (key === '-' || key === '_') {
      ev.preventDefault();
      const vp = viewportSize();
      zoomCameraAt(vp.w * 0.5, vp.h * 0.5, 0.8);
    } else if (key === '0') {
      ev.preventDefault();
      resetFreeCamera();
    } else if (key === 'Escape') {
      if (freeCamera) {
        ev.preventDefault();
        resetFreeCamera();
      } else if (player.overview || player.previewAll) {
        if (!player.endingOverview || player.previewAll) {
          ev.preventDefault();
          player.overview = false;
          player.previewAll = false;
          player.endingOverview = false;
          syncPlayback(false);
        }
      } else if (player.peek !== null) {
        ev.preventDefault();
        player.peek = null;
        syncPlayback(false);
      }
    }
  });

  window.addEventListener('keyup', (ev) => {
    if (ev.key === 'f' || ev.key === 'F') {
      if (!fDown) return;
      fDown = false;
      if (fHoldTimer) { clearTimeout(fHoldTimer); fHoldTimer = null; }
      if (fHoldTriggered) {
        fHoldTriggered = false;
      } else {
        hideCursorOnFlip();
        doToggleOverview();
      }
    }
  });

  window.addEventListener('blur', () => {
    fDown = false;
    fHoldTriggered = false;
    if (fHoldTimer) { clearTimeout(fHoldTimer); fHoldTimer = null; }
    if (mouseDrag && mouseDrag.dragging) stageEl.classList.remove('grabbing');
    mouseDrag = null;
  });

  window.addEventListener('resize', () => {
    recomputeGeometry();
    const newVp = viewportSize();
    if (freeCamera) {
      const cur = sampleCam(nowSecs());
      const wcX = (lastViewport.w * 0.5 - cur.tx) / cur.s;
      const wcY = (lastViewport.h * 0.5 - cur.ty) / cur.s;
      const oldArea = Math.max(1, lastViewport.w) * Math.max(1, lastViewport.h);
      const newArea = Math.max(1, newVp.w) * Math.max(1, newVp.h);
      const ratio = Math.sqrt(newArea / oldArea);
      const newS = clamp(cur.s * ratio, MIN_ZOOM, MAX_ZOOM);
      snapCamTo({ s: newS, tx: newVp.w * 0.5 - wcX * newS, ty: newVp.h * 0.5 - wcY * newS });
    } else {
      const target = targetCamera();
      if (camAnim.active) {
        camAnim.to = target;
        camAnim.vp = newVp;
      } else {
        snapCamTo(target);
      }
    }
    lastViewport = newVp;
    scheduleFrame();
  });

  // =========================================================================
  // 7. 启动初始化
  // =========================================================================
  recomputeGeometry();
  const startNow = nowSecs();
  initAnim(startNow);
  snapCamTo(targetCamera());
  updateHudControls();
  updateChapterProgress();
  updateFullscreenIcon();
  syncPlayVideos(true);
  scheduleFrame();

  setTimeout(() => {
    hudInitialLocked = false;
    refreshHud();
  }, MOTION.hudInitialShow * 1000);

  // 字体与图片就绪后再校准一次高度与连线端口，防跨平台字体细微偏差
  function recalibrateLayout() {
    recomputeGeometry();
    if (!camAnim.active) snapCamTo(targetCamera());
    scheduleFrame();
  }
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(recalibrateLayout);
  }
  document.querySelectorAll('.img-slot img').forEach((img) => {
    if (!img.complete) img.addEventListener('load', recalibrateLayout, { once: true });
  });
})();
