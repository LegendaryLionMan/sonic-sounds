/* site/workspace.js — Unified 3-pane command deck logic.
 * Zero jQuery; uses native DOM helpers (`document.querySelectorAll`) + fetch.
 */
(() => {
  'use strict';

  const LAYER_META = [
    { id: '01_brief', name: 'Concept Brief', folder: 'scripts' },
    { id: '02_lyrics', name: 'Lyrics & Prompts', folder: 'lyrics' },
    { id: '03_music', name: 'Music Generation', folder: 'music' },
    { id: '04_mastering', name: 'Loudness Master', folder: 'music' },
    { id: '05_lrc', name: 'Synced LRC', folder: 'lyrics-lrc' },
    { id: '06_cover_art', name: 'Cover Art', folder: 'cover-art' },
    { id: '07_cassette', name: 'Cassette Sticker', folder: 'merch' },
    { id: '08_posters', name: 'Posters', folder: 'posters' },
    { id: '09_social', name: 'Social Kit', folder: 'social' },
    { id: '10_spotify', name: 'Spotify Canvas', folder: 'spotify' },
    { id: '11_press', name: 'Press / EPK', folder: 'press' },
    { id: '12_finalize', name: 'ID3 & Release', folder: 'press' },
  ];

  const STYLE_CHIPS = [
    'Dream Pop',
    'Cassette Warmth',
    'Synthwave Nocturne',
    'Sho-gaze Reverb',
    'Indie Acoustic',
    'Motorik Pulse',
    'Midnight Rhodes',
    'Warm Tape Hiss',
    'Wistful Vocal',
    'Coastal Noir',
  ];

  const MMX_CARDS = [
    { modality: 'Text & Lyrics', model: 'MiniMax-M3.1-Flash', cmd: 'mmx text chat', layer: '02_lyrics' },
    { modality: 'Cover & Merch', model: 'MiniMax-H3-Image', cmd: 'mmx image generate', layer: '06_cover_art' },
    { modality: 'Canvas & Video', model: 'MiniMax-H3 (4-15s)', cmd: 'mmx video generate', layer: '10_spotify' },
    { modality: 'LRC Alignment', model: 'asr-1.0', cmd: 'mmx speech transcribe', layer: '05_lrc' },
    { modality: 'Podcast & Speech', model: 'speech-2.8-hd', cmd: 'mmx speech synthesize', layer: '11_press' },
    { modality: 'QA Vision & Search', model: 'mmx vision + search', cmd: 'mmx vision describe', layer: '06_cover_art' },
  ];

  const MAREN_SOL_FOLDERS = [
    'cover-art', 'lyrics', 'lyrics-lrc', 'merch',
    'music', 'posters', 'press', 'prompts',
    'scripts', 'social', 'spotify', 'videos',
  ];

  const appState = {
    albums: [],
    selectedAlbumId: null,
    selectedAlbum: null,
    tracks: [],
    selectedTrack: null,
    selectedLayerId: '01_brief',
    activeView: 'studio',
    createMode: 'simple',
    inspectorTab: 'track',
    lyricKind: 'markdown',
    lyricDrafts: { markdown: '', lrc: '' },
    storageInventory: null,
    selectedFolder: 'cover-art',
    selectedChips: new Set(['Dream Pop', 'Cassette Warmth']),
  };

  function byId(id) {
    return document.getElementById(id);
  }

  function all(sel, root = document) {
    return Array.from(root.querySelectorAll(sel));
  }

  function esc(str) {
    return String(str == null ? '' : str)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  function fmtDur(sec) {
    if (!sec) return '--:--';
    const s = Math.round(Number(sec));
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  }

  function fmtBytes(bytes) {
    if (!bytes) return '0 B';
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }

  async function apiJson(url, opts = {}) {
    const r = await fetch(url, opts);
    const data = await r.json().catch(() => ({}));
    if (!r.ok) {
      throw new Error(data.error || `${r.status} ${r.statusText}`);
    }
    return data;
  }

  function setView(viewName) {
    appState.activeView = viewName;
    all('.ws-nav-btn').forEach((btn) => {
      btn.classList.toggle('is-active', btn.dataset.view === viewName);
    });
    all('.ws-view').forEach((panel) => {
      panel.classList.toggle('is-active', panel.dataset.viewPanel === viewName);
    });
    if (viewName === 'vault' && appState.selectedAlbumId) {
      loadVault(appState.selectedAlbumId);
    }
  }

  function renderWaveform() {
    const wf = byId('ws-waveform');
    if (!wf) return;
    const bars = [];
    for (let i = 0; i < 36; i++) {
      const h = 18 + Math.round(Math.abs(Math.sin(i * 0.55) * 60 + Math.cos(i * 1.1) * 20));
      const hot = i >= 10 && i <= 22 ? 'is-hot' : '';
      bars.push(`<span class="ws-wave-bar ${hot}" style="height:${Math.min(100, h)}%"></span>`);
    }
    wf.innerHTML = bars.join('');
  }

  function renderLayers() {
    const el = byId('ws-layers');
    if (!el) return;
    el.innerHTML = LAYER_META.map((layer) => `
      <button type="button" class="ws-layer-pill ${layer.id === appState.selectedLayerId ? 'is-selected' : ''}" data-layer-id="${esc(layer.id)}">
        <span class="ws-layer-id">${esc(layer.id)}</span>
        <span class="ws-layer-name">${esc(layer.name)}</span>
        <span class="ws-layer-folder">/${esc(layer.folder)}/</span>
      </button>
    `).join('');
  }

  function renderStyleChips() {
    const el = byId('ws-style-chips');
    if (!el) return;
    el.innerHTML = STYLE_CHIPS.map((chip) => {
      const active = appState.selectedChips.has(chip) ? 'is-active' : '';
      return `<button type="button" class="ws-chip ${active}" data-style-chip="${esc(chip)}">${esc(chip)}</button>`;
    }).join('');
    syncDnaFromChips();
  }

  function syncDnaFromChips() {
    const dnaInput = byId('qc-dna');
    if (dnaInput && appState.selectedChips.size > 0) {
      dnaInput.value = Array.from(appState.selectedChips)
        .map((c) => c.toLowerCase().replace(/\s+/g, '-'))
        .join(', ');
    }
  }

  function renderMmxGrid() {
    const el = byId('ws-mmx-grid');
    if (!el) return;
    el.innerHTML = MMX_CARDS.map((card) => `
      <div class="ws-mmx-card">
        <span class="ws-mmx-model">${esc(card.model)}</span>
        <h4>${esc(card.modality)}</h4>
        <code style="font-size:0.74rem;color:var(--ink-muted);">${esc(card.cmd)}</code>
        <button type="button" class="ws-btn" data-jump-layer="${esc(card.layer)}">Open ${esc(card.layer)}</button>
      </div>
    `).join('');
  }

  function renderAlbums() {
    const listEl = byId('ws-album-list');
    if (listEl) {
      if (!appState.albums.length) {
        listEl.innerHTML = '<span class="ws-muted">No albums yet.</span>';
      } else {
        listEl.innerHTML = appState.albums.map((a) => `
          <button type="button" class="ws-album-item ${a.id === appState.selectedAlbumId ? 'is-active' : ''}" data-select-album="${esc(a.id)}">
            <img class="ws-album-thumb" src="/api/albums/${encodeURIComponent(a.id)}/cover" alt="${esc(a.title)}">
            <div style="min-width:0;">
              <div class="ws-album-meta-title">${esc(a.title)}</div>
              <div class="ws-album-meta-sub">${esc(a.status || 'active')} · ${esc(a.primary_artist_id || '')}</div>
            </div>
          </button>
        `).join('');
      }
    }
    renderLibraryGrid();
  }

  function renderLibraryGrid() {
    const grid = byId('ws-library-grid');
    if (!grid) return;
    const q = (byId('lib-search')?.value || '').trim().toLowerCase();
    const stFilter = byId('lib-status-filter')?.value || 'all';

    const items = appState.albums.filter((a) => {
      if (stFilter !== 'all' && a.status !== stFilter) return false;
      if (!q) return true;
      return (
        String(a.title || '').toLowerCase().includes(q) ||
        String(a.id || '').toLowerCase().includes(q) ||
        String(a.m09_sonic_dna || '').toLowerCase().includes(q)
      );
    });

    if (!items.length) {
      grid.innerHTML = '<span class="ws-muted">No matching albums.</span>';
      return;
    }

    grid.innerHTML = items.map((a) => `
      <article class="ws-lib-card">
        <img class="ws-lib-cover" src="/api/albums/${encodeURIComponent(a.id)}/cover" alt="${esc(a.title)}">
        <div>
          <div style="font-weight:700;font-size:0.95rem;">${esc(a.title)}</div>
          <div class="ws-muted">${esc(a.status || 'active')} · ${esc(a.primary_artist_id || '')}</div>
        </div>
        <div class="ws-muted" style="font-size:0.74rem;min-height:32px;">${esc(formatSonicDna(a.m09_sonic_dna).slice(0, 110))}</div>
        <div style="display:flex;gap:6px;">
          <button type="button" class="ws-btn ws-btn-primary" style="flex:1;justify-content:center;" data-lib-play="${esc(a.id)}">▷ Play</button>
          <button type="button" class="ws-btn" data-lib-vault="${esc(a.id)}">Vault</button>
        </div>
      </article>
    `).join('');
  }

  function formatSonicDna(raw) {
    if (!raw) return 'Click Create Deck to refine Sonic DNA (M09).';
    if (typeof raw === 'string' && raw.trim().startsWith('{')) {
      try {
        const parsed = JSON.parse(raw);
        const parts = [];
        if (parsed.genre) parts.push(parsed.genre);
        if (parsed.tempoProfile) parts.push(parsed.tempoProfile);
        if (parsed.mood) parts.push(parsed.mood);
        if (parsed.instruments) parts.push(parsed.instruments);
        if (parts.length) return parts.join(' · ');
      } catch (e) { /* fallback */ }
    }
    return String(raw);
  }

  function renderHero() {
    const a = appState.selectedAlbum;
    if (!a) return;
    const cover = byId('ws-hero-cover');
    if (cover) {
      cover.src = `/api/albums/${encodeURIComponent(a.id)}/cover`;
      cover.alt = a.title;
    }
    byId('ws-hero-eyebrow').textContent = `${a.id} · ${a.status || 'active'}`;
    byId('ws-hero-title').textContent = a.title;
    byId('ws-hero-dna').textContent = formatSonicDna(a.m09_sonic_dna);
  }

  function renderTracks() {
    const el = byId('ws-tracks');
    const summary = byId('ws-tracks-summary');
    if (!el) return;
    summary.textContent = `${appState.tracks.length} tracks`;
    if (!appState.tracks.length) {
      el.innerHTML = '<span class="ws-muted">No tracks for this album yet. Add tracks in Create Deck or run Layer 03.</span>';
      return;
    }
    const selId = appState.selectedTrack ? appState.selectedTrack.id : null;
    el.innerHTML = appState.tracks.map((t, idx) => `
      <div class="ws-track-row ${t.id === selId ? 'is-selected' : ''}" data-track-id="${esc(t.id)}">
        <span class="ws-track-num">${String(t.track_num || idx + 1).padStart(2, '0')}</span>
        <span class="ws-track-title">${esc(t.title)}</span>
        <span class="ws-track-mood">${esc(t.mood || 'studio')}</span>
        <span class="ws-track-dur">${fmtDur(t.duration_sec)}</span>
        <button type="button" class="ws-btn" data-play-track="${esc(t.id)}" aria-label="Play ${esc(t.title)}">▷</button>
      </div>
    `).join('');
  }

  async function selectTrack(track, autoplay = false) {
    if (!track) return;
    appState.selectedTrack = track;
    renderTracks();
    byId('ws-inspector-badge').textContent = `#${String(track.track_num || 1).padStart(2, '0')}`;
    byId('insp-track-meta').textContent = `${track.album_id} · ${fmtDur(track.duration_sec)}`;
    byId('insp-track-title').textContent = track.title;
    byId('ws-lyrics-status').textContent = 'Loading lyrics...';

    if (autoplay && window.HeaderPlayer) {
      await window.HeaderPlayer.loadAlbum(track.album_id, -1, false);
      window.HeaderPlayer.playTrackById(track.id, true);
    }

    try {
      const data = await apiJson(`/api/tracks/${encodeURIComponent(track.id)}/lyrics`);
      appState.lyricDrafts.markdown = data.markdown || '';
      appState.lyricDrafts.lrc = data.lrc || '';
      syncLyricTextarea();
      byId('ws-lyrics-status').textContent = data.has_markdown || data.has_lrc
        ? `Loaded ${data.has_markdown ? 'MD' : ''}${data.has_markdown && data.has_lrc ? ' + ' : ''}${data.has_lrc ? 'LRC' : ''}`
        : 'No lyrics file on disk yet — write below and click Save Lyrics.';
    } catch (err) {
      byId('ws-lyrics-status').textContent = err.message;
    }
  }

  function syncLyricTextarea() {
    const ta = byId('ws-lyrics-editor');
    if (ta) {
      ta.value = appState.lyricKind === 'lrc'
        ? appState.lyricDrafts.lrc
        : appState.lyricDrafts.markdown;
    }
  }

  async function selectAlbum(albumId, syncPlayer = true) {
    if (!albumId) return;
    appState.selectedAlbumId = albumId;
    appState.selectedAlbum = appState.albums.find((a) => a.id === albumId) || null;
    renderAlbums();
    renderHero();

    try {
      const tracks = await apiJson(`/api/albums/${encodeURIComponent(albumId)}/tracks`);
      appState.tracks = Array.isArray(tracks) ? tracks : [];
      if (appState.tracks.length) {
        await selectTrack(appState.tracks[0], false);
      } else {
        appState.selectedTrack = null;
        renderTracks();
        byId('ws-inspector-badge').textContent = '0 tracks';
        byId('insp-track-title').textContent = 'No tracks yet';
        byId('ws-lyrics-editor').value = '';
      }
    } catch (err) {
      console.warn('[workspace] failed tracks load:', err);
    }

    if (syncPlayer && window.HeaderPlayer) {
      window.HeaderPlayer.loadAlbum(albumId, -1, false);
    }

    loadActivity(albumId);
    if (appState.activeView === 'vault') {
      loadVault(albumId);
    }
  }

  async function loadVault(albumId) {
    const summaryEl = byId('ws-vault-summary');
    const foldersEl = byId('ws-vault-folders');
    if (!albumId || !foldersEl) return;
    summaryEl.textContent = 'Scanning canonical storage...';

    try {
      const inv = await apiJson(`/api/albums/${encodeURIComponent(albumId)}/storage`);
      appState.storageInventory = inv;
      summaryEl.textContent = `${inv.total_files} files · ${fmtBytes(inv.total_bytes)}`;
      byId('ws-vault-root-label').textContent = inv.roots && inv.roots.length ? inv.roots[0] : inv.writable_root;

      foldersEl.innerHTML = MAREN_SOL_FOLDERS.map((folder) => {
        const info = (inv.folders && inv.folders[folder]) || { count: 0 };
        const active = appState.selectedFolder === folder ? 'is-active' : '';
        return `
          <button type="button" class="ws-folder-btn ${active}" data-vault-folder="${esc(folder)}">
            <span>${esc(folder)}/</span>
            <span class="ws-badge">${info.count}</span>
          </button>
        `;
      }).join('');
      renderVaultFiles(appState.selectedFolder);
    } catch (err) {
      summaryEl.textContent = `Vault scan error: ${err.message}`;
    }
  }

  function renderVaultFiles(folderName) {
    appState.selectedFolder = folderName;
    all('.ws-folder-btn').forEach((b) => {
      b.classList.toggle('is-active', b.dataset.vaultFolder === folderName);
    });
    const listEl = byId('ws-file-list');
    const titleEl = byId('ws-vault-folder-title');
    if (titleEl) titleEl.textContent = `${folderName}/`;
    const inv = appState.storageInventory;
    const files = (inv && inv.folders && inv.folders[folderName] && inv.folders[folderName].files) || [];
    if (!files.length) {
      listEl.innerHTML = '<span class="ws-muted">Folder empty. Click "Scaffold 12 Folders" or generate assets.</span>';
      return;
    }
    listEl.innerHTML = files.map((f) => `
      <button type="button" class="ws-file-row" data-preview-rel="${esc(f.rel_path)}" data-preview-ext="${esc(f.ext || '')}">
        <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(f.name)}</span>
        <span class="ws-muted">${fmtBytes(f.size)}</span>
      </button>
    `).join('');
  }

  async function previewVaultFile(relPath, ext) {
    const box = byId('ws-preview-box');
    const albumId = appState.selectedAlbumId;
    if (!box || !albumId) return;
    all('.ws-file-row').forEach((r) => r.classList.toggle('is-active', r.dataset.previewRel === relPath));
    const url = `/api/albums/${encodeURIComponent(albumId)}/storage/file?path=${encodeURIComponent(relPath)}`;

    if (['png', 'jpg', 'jpeg', 'webp', 'gif', 'svg'].includes(ext)) {
      box.innerHTML = `<img class="ws-preview-img" src="${url}" alt="${esc(relPath)}"><p class="ws-muted">${esc(relPath)}</p>`;
      return;
    }
    if (['mp3', 'wav', 'ogg', 'm4a'].includes(ext)) {
      box.innerHTML = `<p><strong>${esc(relPath)}</strong></p><audio controls src="${url}" style="width:100%;margin-top:8px;"></audio>`;
      return;
    }
    if (['mp4', 'webm'].includes(ext)) {
      box.innerHTML = `<video controls src="${url}" style="max-width:100%;max-height:300px;border-radius:6px;"></video>`;
      return;
    }
    if (['md', 'lrc', 'txt', 'json', 'py', 'css', 'html', 'log'].includes(ext)) {
      try {
        const r = await fetch(url);
        const txt = await r.text();
        box.innerHTML = `<pre class="ws-preview-pre">${esc(txt.slice(0, 8000))}</pre>`;
      } catch (err) {
        box.innerHTML = `<span class="ws-muted">${esc(err.message)}</span>`;
      }
      return;
    }
    box.innerHTML = `<p>${esc(relPath)}</p><a class="ws-btn" href="${url}&download=1">Download File</a>`;
  }

  async function loadActivity(albumId) {
    const decEl = byId('ws-decisions-feed');
    const evEl = byId('ws-events-feed');
    try {
      const [decs, jobs, sessions] = await Promise.all([
        apiJson(`/api/albums/${encodeURIComponent(albumId)}/decisions`).catch(() => []),
        apiJson('/api/build/jobs').catch(() => []),
        apiJson(`/api/albums/${encodeURIComponent(albumId)}/sessions`).catch(() => []),
      ]);
      if (decEl) {
        decEl.innerHTML = decs.length
          ? decs.slice(0, 8).map((d) => `<div class="ws-feed-item"><strong>${esc(d.key || d.topic || 'Decision')}</strong><div>${esc(d.value || d.choice || JSON.stringify(d))}</div></div>`).join('')
          : '<span class="ws-muted">No locked decisions yet.</span>';
      }
      if (evEl) {
        const rows = [];
        jobs.slice(0, 5).forEach((j) => rows.push(`<div class="ws-feed-item"><strong>Build #${j.id} · ${esc(j.status)}</strong><div class="ws-muted">${esc(j.layer || j.command || '')}</div></div>`));
        if (sessions.length) {
          const evs = await apiJson(`/api/sessions/${encodeURIComponent(sessions[0].id)}/events`).catch(() => []);
          evs.slice(-5).reverse().forEach((ev) => rows.push(`<div class="ws-feed-item"><strong>${esc(ev.kind || 'event')}</strong><div>${esc(ev.message || '')}</div></div>`));
        }
        evEl.innerHTML = rows.length ? rows.join('') : '<span class="ws-muted">No recent build jobs or session events.</span>';
      }
    } catch (err) {
      console.warn('[workspace] activity load error:', err);
    }
  }

  async function checkMmxStatus() {
    const dot = byId('ws-mmx-dot');
    const txt = byId('ws-mmx-text');
    try {
      const data = await apiJson('/api/mmx/status');
      const ok = !!(data.available && data.authenticated);
      if (dot) dot.className = `ws-dot ${ok ? 'is-ok' : 'is-warn'}`;
      if (txt) {
        const v = String(data.version || '').trim();
        txt.textContent = v ? (v.toLowerCase().startsWith('mmx') ? v : `mmx ${v}`) : (data.available ? 'mmx ready' : 'mmx offline');
      }
    } catch (err) {
      if (dot) dot.className = 'ws-dot is-warn';
      if (txt) txt.textContent = 'mmx unavailable';
    }
  }

  function toggleCreateMode(mode) {
    appState.createMode = mode;
    all('[data-create-mode]').forEach((b) => b.classList.toggle('is-active', b.dataset.createMode === mode));
    all('[data-custom-only]').forEach((el) => {
      el.style.display = mode === 'custom' ? 'flex' : 'none';
    });
  }

  function wireEvents() {
    byId('btn-new-album')?.addEventListener('click', () => {
      setView('create');
      byId('qc-title')?.focus();
    });

    byId('btn-open-vault')?.addEventListener('click', () => setView('vault'));

    byId('btn-play-album')?.addEventListener('click', () => {
      if (appState.selectedAlbumId && window.HeaderPlayer) {
        window.HeaderPlayer.loadAlbum(appState.selectedAlbumId, 0, true);
      }
    });

    byId('btn-insp-play')?.addEventListener('click', () => {
      if (appState.selectedTrack) {
        selectTrack(appState.selectedTrack, true);
      }
    });

    byId('btn-scaffold-vault')?.addEventListener('click', async () => {
      if (!appState.selectedAlbumId) return;
      try {
        const res = await apiJson(`/api/albums/${encodeURIComponent(appState.selectedAlbumId)}/scaffold`, { method: 'POST' });
        byId('ws-pipeline-status').textContent = `Vault ready (${res.created.length} items initialized).`;
        setView('vault');
      } catch (err) {
        byId('ws-pipeline-status').textContent = err.message;
      }
    });

    byId('btn-run-layer')?.addEventListener('click', async () => {
      const albumId = appState.selectedAlbumId;
      const layer = appState.selectedLayerId;
      if (!albumId || !layer) return;
      const st = byId('ws-pipeline-status');
      st.textContent = `Queueing ${layer}...`;
      try {
        const res = await apiJson('/api/build/invoke', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ album_id: albumId, layer }),
        });
        st.textContent = `Queued job #${res.job_id || res.id || '?'} for ${layer}`;
        loadActivity(albumId);
      } catch (err) {
        st.textContent = `Layer invoke note: ${err.message}`;
      }
    });

    // Left nav clicks
    all('.ws-nav-btn').forEach((btn) => {
      btn.addEventListener('click', () => setView(btn.dataset.view));
    });

    // Delegated clicks across albums, tracks, layers, style chips, vault
    document.addEventListener('click', (e) => {
      const albumBtn = e.target.closest('[data-select-album]');
      if (albumBtn) {
        selectAlbum(albumBtn.dataset.selectAlbum, true);
        return;
      }

      const libPlay = e.target.closest('[data-lib-play]');
      if (libPlay) {
        const aid = libPlay.dataset.libPlay;
        selectAlbum(aid, false);
        if (window.HeaderPlayer) window.HeaderPlayer.loadAlbum(aid, 0, true);
        return;
      }

      const libVault = e.target.closest('[data-lib-vault]');
      if (libVault) {
        selectAlbum(libVault.dataset.libVault, false).then(() => setView('vault'));
        return;
      }

      const playTrackBtn = e.target.closest('[data-play-track]');
      if (playTrackBtn) {
        e.stopPropagation();
        const t = appState.tracks.find((x) => x.id === playTrackBtn.dataset.playTrack);
        if (t) selectTrack(t, true);
        return;
      }

      const trackRow = e.target.closest('[data-track-id]');
      if (trackRow) {
        const t = appState.tracks.find((x) => x.id === trackRow.dataset.trackId);
        if (t) selectTrack(t, false);
        return;
      }

      const layerPill = e.target.closest('[data-layer-id]');
      if (layerPill) {
        appState.selectedLayerId = layerPill.dataset.layerId;
        renderLayers();
        const meta = LAYER_META.find((m) => m.id === appState.selectedLayerId);
        if (meta) {
          byId('ws-pipeline-status').textContent = `${meta.id} → stores outputs in /${meta.folder}/`;
        }
        return;
      }

      const jumpLayer = e.target.closest('[data-jump-layer]');
      if (jumpLayer) {
        appState.selectedLayerId = jumpLayer.dataset.jumpLayer;
        renderLayers();
        setView('studio');
        return;
      }

      const chip = e.target.closest('[data-style-chip]');
      if (chip) {
        const name = chip.dataset.styleChip;
        if (appState.selectedChips.has(name)) appState.selectedChips.delete(name);
        else appState.selectedChips.add(name);
        renderStyleChips();
        return;
      }

      const vFolder = e.target.closest('[data-vault-folder]');
      if (vFolder) {
        renderVaultFiles(vFolder.dataset.vaultFolder);
        return;
      }

      const fileRow = e.target.closest('[data-preview-rel]');
      if (fileRow) {
        previewVaultFile(fileRow.dataset.previewRel, fileRow.dataset.previewExt);
        return;
      }

      const modeBtn = e.target.closest('[data-create-mode]');
      if (modeBtn) {
        toggleCreateMode(modeBtn.dataset.createMode);
        return;
      }

      const inspBtn = e.target.closest('[data-inspector-tab]');
      if (inspBtn) {
        const tab = inspBtn.dataset.inspectorTab;
        all('[data-inspector-tab]').forEach((b) => b.classList.toggle('is-active', b.dataset.inspectorTab === tab));
        byId('inspector-track').style.display = tab === 'track' ? 'flex' : 'none';
        byId('inspector-activity').style.display = tab === 'activity' ? 'flex' : 'none';
        return;
      }

      const lyricKindBtn = e.target.closest('[data-lyric-kind]');
      if (lyricKindBtn) {
        const ta = byId('ws-lyrics-editor');
        if (ta) appState.lyricDrafts[appState.lyricKind] = ta.value;
        appState.lyricKind = lyricKindBtn.dataset.lyricKind;
        all('[data-lyric-kind]').forEach((b) => b.classList.toggle('is-active', b.dataset.lyricKind === appState.lyricKind));
        syncLyricTextarea();
        return;
      }

      const tagBtn = e.target.closest('[data-tag]');
      if (tagBtn) {
        const ta = byId('ws-lyrics-editor');
        if (ta) {
          const insert = `${tagBtn.dataset.tag}\n`;
          const pos = ta.selectionStart || ta.value.length;
          ta.value = ta.value.slice(0, pos) + insert + ta.value.slice(pos);
          appState.lyricDrafts[appState.lyricKind] = ta.value;
          ta.focus();
        }
      }
    });

    // Save lyrics
    byId('btn-save-lyrics')?.addEventListener('click', async () => {
      if (!appState.selectedTrack) return;
      const ta = byId('ws-lyrics-editor');
      appState.lyricDrafts[appState.lyricKind] = ta.value;
      const body = appState.lyricKind === 'lrc'
        ? { lrc: appState.lyricDrafts.lrc }
        : { markdown: appState.lyricDrafts.markdown };
      byId('ws-lyrics-status').textContent = 'Saving...';
      try {
        const res = await apiJson(`/api/tracks/${encodeURIComponent(appState.selectedTrack.id)}/lyrics`, {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(body),
        });
        byId('ws-lyrics-status').textContent = `Saved to ${appState.lyricKind === 'lrc' ? res.lrc_path : res.lyrics_path}`;
        if (window.HeaderPlayer && window.HeaderPlayer.refreshLyrics) {
          window.HeaderPlayer.refreshLyrics();
        }
      } catch (err) {
        byId('ws-lyrics-status').textContent = `Save failed: ${err.message}`;
      }
    });

    // Quick Create form submission
    byId('ws-create-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const status = byId('qc-status');
      const title = (byId('qc-title').value || '').trim();
      if (!title) return;
      const rawTracks = (byId('qc-tracks').value || '')
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter(Boolean);
      const payload = {
        title,
        artist: (byId('qc-artist').value || 'Maren Sol').trim(),
        prompt: (byId('qc-prompt').value || '').trim(),
        sonic_dna: (byId('qc-dna').value || '').trim(),
        bpm: (byId('qc-bpm').value || '').trim(),
        tracks: rawTracks,
        scaffold: true,
        open_session: true,
      };
      status.textContent = 'Creating album + scaffolding 12-folder vault...';
      try {
        const created = await apiJson('/api/albums/quick-create', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(payload),
        });
        await bootstrapAlbums(created.album.id);
        setView('vault');
        status.textContent = `Created ${created.album.id}!`;
      } catch (err) {
        status.textContent = `Create failed: ${err.message}`;
      }
    });

    // Library filters
    byId('lib-search')?.addEventListener('input', renderLibraryGrid);
    byId('lib-status-filter')?.addEventListener('change', renderLibraryGrid);

    // Keyboard shortcuts 1-4 for views
    document.addEventListener('keydown', (e) => {
      const t = e.target;
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable)) return;
      if (e.key === '1') setView('studio');
      else if (e.key === '2') setView('create');
      else if (e.key === '3') setView('library');
      else if (e.key === '4') setView('vault');
    });

    // Sync with HeaderPlayer events
    window.addEventListener('header-player:state', (e) => {
      const detail = e.detail || {};
      if (detail.currentTrack && (!appState.selectedTrack || appState.selectedTrack.id !== detail.currentTrack.id)) {
        if (detail.currentTrack.album_id === appState.selectedAlbumId) {
          selectTrack(detail.currentTrack, false);
        }
      }
    });
  }

  async function bootstrapAlbums(preferredId = null) {
    try {
      const albums = await apiJson('/api/albums');
      appState.albums = Array.isArray(albums) ? albums : [];
      const pick = preferredId
        || (appState.albums.find((a) => a.id === 'half-light-hours') || appState.albums[0] || {}).id;
      if (pick) {
        await selectAlbum(pick, true);
      } else {
        renderAlbums();
      }
    } catch (err) {
      byId('ws-album-list').innerHTML = `<span class="ws-muted">${esc(err.message)}</span>`;
    }
  }

  document.addEventListener('DOMContentLoaded', () => {
    toggleCreateMode('simple');
    renderWaveform();
    renderLayers();
    renderStyleChips();
    renderMmxGrid();
    wireEvents();
    checkMmxStatus();
    bootstrapAlbums();
  });
})();
