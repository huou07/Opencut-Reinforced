/* OR — native web client.
 *
 * No framework and no build step. This page is a client of the same OR Core
 * host the desktop window drives: every edit is an application command and
 * every read is an application query, so a browser and a window observe one
 * workspace, one history and one revision.
 */
'use strict';

const VERSION = '20261220.3';
const PAGE_SIZE = 100;
const root = document.getElementById('root');
const toastRoot = document.getElementById('toast-root');
const overlayRoot = document.createElement('div');
overlayRoot.id = 'overlay-root';
document.body.appendChild(overlayRoot);

const TOOLS = [
  { id: 'media', label: 'Media library', short: 'Media', icon: 'media' },
  { id: 'text', label: 'Titles and captions', short: 'Text', icon: 'text' },
  { id: 'audio', label: 'Audio tools', short: 'Audio', icon: 'audio' },
  { id: 'motion', label: 'Illustration video', short: 'Motion', icon: 'motion' },
  { id: 'scene3d', label: '3D scene', short: '3D', icon: 'scene3d' },
  { id: 'scopes', label: 'Scopes', short: 'Scopes', icon: 'scopes' },
  { id: 'levels', label: 'Levels', short: 'Levels', icon: 'levels' },
];

const compactShellQuery = window.matchMedia('(max-width: 759px)');
const compactEditorQuery = window.matchMedia('(max-width: 979px)');
const isCompactEditor = () => compactEditorQuery.matches;
const isCompactShell = () => compactShellQuery.matches;

const ICONS = {
  back: 'M15 18l-6-6 6-6',
  search: 'M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16zM21 21l-4.35-4.35',
  save: 'M5 3h11l3 3v15H5zM8 3v5h8V3M8 21v-7h8v7',
  undo: 'M9 14l-4-4 4-4M5 10h9a5 5 0 0 1 0 10h-2',
  redo: 'M15 14l4-4-4-4M19 10h-9a5 5 0 0 0 0 10h2',
  close: 'M6 6l12 12M18 6L6 18',
  export: 'M12 15V3M8 7l4-4 4 4M5 15v5h14v-5',
  import: 'M12 3v12M8 11l4 4 4-4M5 15v5h14v-5',
  folder: 'M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
  play: 'M8 5l11 7-11 7z',
  pause: 'M8 5v14M16 5v14',
  stepBack: 'M6 5v14M18 6l-9 6 9 6z',
  stepForward: 'M18 5v14M6 6l9 6-9 6z',
  plus: 'M12 5v14M5 12h14',
  minus: 'M5 12h14',
  more: 'M12 5h.01M12 12h.01M12 19h.01',
  eye: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z',
  eyeOff: 'M3 3l18 18M10.6 10.6a3 3 0 0 0 4.2 4.2M9.9 5.1A10.5 10.5 0 0 1 12 5c6 0 10 7 10 7a18 18 0 0 1-3 3.7M6.4 6.4C3.6 8 2 12 2 12s4 7 10 7c1 0 1.9-.2 2.7-.5',
  volume: 'M4 9v6h4l5 4V5L8 9zM16 9a4 4 0 0 1 0 6M19 6a8 8 0 0 1 0 12',
  mute: 'M4 9v6h4l5 4V5L8 9zM16 9l5 6M21 9l-5 6',
  solo: 'M12 3l2.6 5.3L20 9l-4 3.9.9 5.6L12 15.9 7.1 18.5 8 12.9 4 9l5.4-.7z',
  lock: 'M6 11h12v9H6zM8 11V8a4 4 0 0 1 8 0v3',
  unlock: 'M6 11h12v9H6zM8 11V8a4 4 0 0 1 7.5-2',
  scissors: 'M6 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM20 4L8.1 15.9M14.5 14.5L20 20M8.1 8.1L12 12',
  zoomIn: 'M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16zM21 21l-4.35-4.35M11 8v6M8 11h6',
  zoomOut: 'M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16zM21 21l-4.35-4.35M8 11h6',
  fit: 'M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5',
  snap: 'M4 7h16M4 17h16M8 3v4M16 3v4M8 17v4M16 17v4',
  refresh: 'M20 11a8 8 0 0 0-14.9-3M4 4v4h4M4 13a8 8 0 0 0 14.9 3M20 20v-4h-4',
  chevron: 'M9 6l6 6-6 6',
  remove: 'M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12',
  wifiOff: 'M3 3l18 18M8.8 13.2A4 4 0 0 1 12 12c1.2 0 2.3.5 3.1 1.4M5.5 9.5A10 10 0 0 1 12 7c2 0 3.9.6 5.5 1.7M2 6a15 15 0 0 1 4-2.3M22 6a15 15 0 0 0-11.7-3.6',
  media: 'M3 5h18v14H3zM8 11a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3zM21 15l-5-5-9 9',
  text: 'M4 6h16M12 6v13M8 19h8',
  audio: 'M4 10v4M8 7v10M12 4v16M16 7v10M20 10v4',
  scene3d: 'M12 2l9 5v10l-9 5-9-5V7zM3 7l9 5 9-5M12 12v10',
  motion: 'M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8zM19 16l.8 2.2L22 19l-2.2.8L19 22l-.8-2.2L16 19l2.2-.8z',
  scopes: 'M4 20V10M8 20V4M12 20v-8M16 20V6M20 20v-5',
  levels: 'M4 7h10M18 7h2M4 12h4M12 12h8M4 17h12M20 17h0M14 5v4M8 10v4M16 15v4',
  settings: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.2a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.9.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.2a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.9.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.2a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.9-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.9V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.2a1.7 1.7 0 0 0-1.4 1z',
  download: 'M12 3v12M8 11l4 4 4-4M5 19h14',
  upload: 'M12 17V5M8 9l4-4 4 4M5 19h14',
  home: 'M3 11l9-8 9 8M5 10v10h5v-6h4v6h5V10',
  device: 'M7 3h10a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM11 18h2',
  host: 'M4 4h16v14H4zM8 7h.01M8 11h.01M8 15h.01M11 10h6M11 14h6',
  sparkle: 'M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z',
  panel: 'M4 5h16v14H4zM15 5v14',
  tab: 'M3 5h18v14H3zM3 9h18M9 9v10',
};

function icon(name) {
  const path = ICONS[name] || '';
  return `<svg class="icon" viewBox="0 0 24 24" aria-hidden="true">${path
    .split('M')
    .filter(Boolean)
    .map((part) => `<path d="M${part}"/>`)
    .join('')}</svg>`;
}

function esc(value) {
  return String(value ?? '').replace(/[&<>"']/g, (ch) => ({
    '&': '&amp;',
    '<': '&lt;',
    '>': '&gt;',
    '"': '&quot;',
    "'": '&#39;',
  })[ch]);
}
function escAttr(value) {
  return esc(value).replace(/\n/g, '&#10;');
}

const pad = (n) => String(n).padStart(2, '0');
function formatClock(seconds) {
  const whole = Math.max(0, Number(seconds) || 0);
  const h = Math.floor(whole / 3600);
  const m = Math.floor((whole % 3600) / 60);
  const s = Math.floor(whole % 60);
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}
function formatTimecode(seconds, fps = 30) {
  const value = Math.max(0, Number(seconds) || 0);
  const totalFrames = Math.round(value * fps);
  const frames = totalFrames % fps;
  const whole = Math.floor(totalFrames / fps);
  const h = Math.floor(whole / 3600);
  const m = Math.floor((whole % 3600) / 60);
  const s = whole % 60;
  return `${pad(h)}:${pad(m)}:${pad(s)}:${pad(frames)}`;
}
function formatDuration(seconds) {
  return `${Number((Number(seconds) || 0).toFixed(3))} s`;
}
function rationalSeconds(value) {
  if (!value || !value.denominator) return 0;
  return Number(value.numerator) / Number(value.denominator);
}
function gcd(a, b) {
  while (b) [a, b] = [b, a % b];
  return a || 1;
}
function rationalAt(seconds, fps = 30, frameAligned = true) {
  if (frameAligned) {
    const numerator = Math.round(seconds * fps);
    const denominator = fps;
    const g = gcd(Math.abs(numerator), denominator);
    return { numerator: numerator / g, denominator: denominator / g };
  }
  const numerator = Math.round(seconds * 1000);
  const denominator = 1000;
  const g = gcd(Math.abs(numerator), denominator);
  return { numerator: numerator / g, denominator: denominator / g };
}
function rationalAdd(a, b) {
  const an = BigInt(a?.numerator ?? 0);
  const ad = BigInt(a?.denominator ?? 1);
  const bn = BigInt(b?.numerator ?? 0);
  const bd = BigInt(b?.denominator ?? 1);
  let n = an * bd + bn * ad;
  let d = ad * bd;
  let x = n < 0n ? -n : n;
  let y = d < 0n ? -d : d;
  while (y) [x, y] = [y, x % y];
  const g = x || 1n;
  n /= g;
  d /= g;
  return { numerator: Number(n), denominator: Number(d) };
}
function freshId() {
  if (crypto?.randomUUID) return crypto.randomUUID();
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = [...bytes].map((b) => b.toString(16).padStart(2, '0')).join('');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

const state = {
  info: null,
  session: null,
  tabs: [],
  projects: [],
  recent: [],
  views: new Map(),
  activeKey: null,
  page: 'home',
  tool: 'media',
  rightTab: 'inspector',
  mobileLeftOpen: false,
  mobileRightOpen: false,
  mobileTabsOpen: false,
  openMenu: null,
  modal: null,
  palette: { open: false, query: '', index: 0 },
  lowData: localStorage.getItem('or.lowData') === '1',
  online: navigator.onLine !== false,
  sseStatus: 'connecting',
  eventSource: null,
  refreshTimer: null,
  workspaceTimer: null,
  modules: {},
  moduleStates: new Map(),
  installPrompt: null,
  drag: null,
  suppressClickUntil: 0,
  curveChannel: 'x_milli_canvas',
  panels: { mediaFilter: '' },
  projectFilter: '',
  pendingRefreshRevision: 0,
};

function moduleState(key, initial) {
  if (!state.moduleStates.has(key)) state.moduleStates.set(key, initial);
  return state.moduleStates.get(key);
}

const assetCache = {
  db: null,
  opening: null,
  maxEntries: 56,
  maxBytes: 24 * 1024 * 1024,
};

function openAssetCache() {
  if (!('indexedDB' in window)) return Promise.resolve(null);
  if (assetCache.db) return Promise.resolve(assetCache.db);
  if (assetCache.opening) return assetCache.opening;
  assetCache.opening = new Promise((resolve) => {
    let request;
    try {
      request = indexedDB.open('or-web-cache-v1', 1);
    } catch {
      resolve(null);
      return;
    }
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains('blobs')) {
        db.createObjectStore('blobs', { keyPath: 'key' });
      }
    };
    request.onsuccess = () => {
      assetCache.db = request.result;
      resolve(request.result);
    };
    request.onerror = () => resolve(null);
    request.onblocked = () => resolve(null);
  });
  return assetCache.opening;
}

async function idbGetBlob(key) {
  const db = await openAssetCache();
  if (!db) return null;
  return new Promise((resolve) => {
    try {
      const tx = db.transaction('blobs', 'readonly');
      const request = tx.objectStore('blobs').get(key);
      request.onsuccess = () => {
        const record = request.result;
        if (!record?.blob) {
          resolve(null);
          return;
        }
        try {
          const touch = db.transaction('blobs', 'readwrite');
          touch.objectStore('blobs').put({ ...record, at: Date.now() });
        } catch {}
        resolve(record.blob);
      };
      request.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
}

async function idbPutBlob(key, blob, kind) {
  if (!blob || blob.size === 0 || blob.size > 6 * 1024 * 1024) return;
  const db = await openAssetCache();
  if (!db) return;
  const maxEntries = state.lowData ? 24 : assetCache.maxEntries;
  const maxBytes = state.lowData ? 8 * 1024 * 1024 : assetCache.maxBytes;
  try {
    await new Promise((resolve) => {
      const tx = db.transaction('blobs', 'readwrite');
      tx.objectStore('blobs').put({ key, blob, size: blob.size, kind: kind || 'asset', at: Date.now() });
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
      tx.onabort = () => resolve();
    });
    const prune = db.transaction('blobs', 'readwrite');
    const store = prune.objectStore('blobs');
    const all = store.getAll();
    all.onsuccess = () => {
      const records = (all.result || []).sort((a, b) => (a.at || 0) - (b.at || 0));
      let total = records.reduce((sum, record) => sum + (record.size || 0), 0);
      let remaining = records.length;
      for (const record of records) {
        if (remaining <= maxEntries && total <= maxBytes) break;
        if (record.key === key && remaining === 1) break;
        store.delete(record.key);
        remaining -= 1;
        total -= record.size || 0;
      }
    };
  } catch {}
}

function getView(key) {
  return key ? state.views.get(key) : null;
}
function activeView() {
  return state.activeKey ? state.views.get(state.activeKey) : null;
}
function ensureView(tab) {
  const key = tab.project_instance_id || tab.project_id || tab.path;
  let view = state.views.get(key);
  if (!view) {
    view = {
      key,
      project_id: tab.project_id || '',
      project_instance_id: tab.project_instance_id || '',
      name: tab.name || 'Untitled',
      path: tab.path || '',
      revision: 0,
      dirty: false,
      ready: false,
      media: [],
      mediaById: new Map(),
      mediaTotal: 0,
      mediaNext: null,
      mediaLoading: false,
      mediaLoaded: false,
      mediaDirty: false,
      mediaQuery: '',
      thumbUrls: new Map(),
      thumbPending: new Map(),
      tracks: [],
      clips: new Map(),
      trackLabels: new Map(),
      markers: [],
      markerNext: null,
      sequences: [],
      settings: null,
      selectedClipId: null,
      selectedTrackId: null,
      selectedMediaId: null,
      playhead: 0,
      duration: 0,
      zoom: 1,
      snap: true,
      playing: false,
      playStart: 0,
      playFrom: 0,
      frameKey: null,
      frameBusy: false,
      frameError: '',
      frameUrls: new Map(),
      frameTimer: null,
      audio: null,
      audioAnchor: 0,
      audioStart: 0,
      leftPanelOpen: false,
      labelCache: new Map(),
      thumbUnavailable: new Set(),
      mediaRefreshing: false,
    };
    state.views.set(key, view);
  }
  return view;
}

/* ── Transport ─────────────────────────────────────────────────────────── */

async function apiRequest(method, path, body, headers = {}) {
  const init = { method, headers: { ...headers } };
  if (state.lowData) init.headers['X-OR-Low-Data'] = '1';
  if (body !== undefined) {
    init.headers['Content-Type'] = 'application/json';
    init.body = JSON.stringify(body);
  }
  let response;
  try {
    response = await fetch(path, init);
  } catch (error) {
    state.online = false;
    const failure = new Error('Cannot reach the host. Is the VPN connected?');
    failure.code = 'WEB_OFFLINE';
    failure.status = 0;
    throw failure;
  }
  if (!state.online) {
    state.online = true;
    scheduleRender();
  }
  const text = await response.text();
  let decoded = null;
  try {
    decoded = text ? JSON.parse(text) : null;
  } catch {
    decoded = { code: 'WEB_BAD_REPLY', message: text.slice(0, 400) };
  }
  if (!response.ok) {
    const error = new Error(decoded?.message || `request failed (${response.status})`);
    error.code = decoded?.code || 'WEB_HTTP_ERROR';
    error.status = response.status;
    error.body = decoded;
    throw error;
  }
  return decoded;
}
const get = (path, headers) => apiRequest('GET', path, undefined, headers);
const post = (path, body = {}, headers) => apiRequest('POST', path, body, headers);

function queryFor(view, id, args = {}, schemaVersion = 1) {
  return post('/api/query', {
    kind: 'query',
    request: {
      query_id: id,
      schema_version: schemaVersion,
      project_id: view.project_id,
      project_instance_id: view.project_instance_id,
      arguments: args,
    },
  }).then((reply) => reply?.result ?? reply);
}

async function commandFor(view, id, args = {}, schemaVersion = 1) {
  const result = await post('/api/command', {
    kind: 'command',
    request: {
      command_id: id,
      schema_version: schemaVersion,
      project_id: view.project_id,
      project_instance_id: view.project_instance_id,
      expected_project_revision: view.revision,
      arguments: args,
    },
  }).then((reply) => reply?.result ?? reply);
  if (result && Number.isFinite(Number(result.after_revision))) {
    view.revision = Number(result.after_revision);
    if (result.changed) view.dirty = true;
  }
  return result;
}

const query = async (id, args = {}, schemaVersion = 1) => {
  const view = activeView();
  if (!view) throw Object.assign(new Error('No project is open.'), { code: 'WEB_NO_PROJECT' });
  return queryFor(view, id, args, schemaVersion);
};

const command = async (id, args = {}, schemaVersion = 1) => {
  const view = activeView();
  if (!view) throw Object.assign(new Error('No project is open.'), { code: 'WEB_NO_PROJECT' });
  return commandFor(view, id, args, schemaVersion);
};

const edit = async (id, args = {}, schemaVersion = 1) => {
  const view = activeView();
  if (!view) return null;
  try {
    const result = await command(id, args, schemaVersion);
    await refreshProject(view);
    renderRoot();
    return result;
  } catch (error) {
    await reportError(error);
    return null;
  }
};

async function reportError(error) {
  if (error?.code === 'REVISION_CONFLICT') {
    toast('Another client edited this project — reloaded the latest revision.', 'warn', 5000);
    try {
      await refreshWorkspace({ reloadActive: true });
    } catch {}
    return;
  }
  toast(error?.message || String(error), 'error', 5500);
}

let toastTimer = 0;
function toast(message, kind = '', duration = 4200) {
  const node = document.createElement('div');
  node.className = `toast ${kind}`.trim();
  node.textContent = message;
  toastRoot.append(node);
  setTimeout(() => node.remove(), duration);
}

/* ── Workspace & project views ─────────────────────────────────────────── */

async function refreshWorkspace({ reloadActive = true } = {}) {
  const [session, projectsReply, recentReply] = await Promise.all([
    get('/api/session'),
    get('/api/projects'),
    get('/api/projects/recent'),
  ]);
  state.session = session;
  state.projects = projectsReply.projects || [];
  state.recent = recentReply.projects || [];
  const openTabs = state.projects.filter((entry) => entry.project_id && entry.open !== false);
  state.tabs = openTabs.length ? openTabs : (session.tabs || []).filter((entry) => entry.project_id);
  for (const tab of state.tabs) ensureView(tab);

  if (session.project_id && session.project_instance_id) {
    const key = session.project_instance_id;
    if (!state.tabs.some((tab) => tab.project_instance_id === key)) {
      state.tabs.unshift({
        project_id: session.project_id,
        project_instance_id: key,
        name: session.name,
        path: session.path,
        active: true,
        open: true,
      });
    }
    const view = ensureView({
      project_id: session.project_id,
      project_instance_id: key,
      name: session.name,
      path: session.path,
    });
    view.name = session.name || view.name;
    view.path = session.path || view.path;
    view.project_id = session.project_id;
    view.project_instance_id = session.project_instance_id;
    if (Number.isFinite(Number(session.project_revision))) {
      view.revision = Number(session.project_revision);
    }
    view.dirty = Boolean(session.dirty);
    state.activeKey = key;
  } else {
    state.activeKey = null;
  }
  for (const key of [...state.views.keys()]) {
    if (!state.tabs.some((tab) => tab.project_instance_id === key || tab.project_id === key)) {
      const view = state.views.get(key);
      if (view) disposeView(view);
      state.views.delete(key);
    }
  }
  if (state.page === 'editor' && !state.activeKey) state.page = 'home';
  if (reloadActive && activeView()) await refreshProject(activeView());
  renderRoot();
}

function disposeView(view) {
  if (view.audio) {
    try { view.audio.pause(); } catch {}
    view.audio = null;
  }
  for (const url of view.frameUrls.values()) {
    try { URL.revokeObjectURL(url); } catch {}
  }
  view.frameUrls.clear();
  for (const url of view.thumbUrls.values()) {
    try { URL.revokeObjectURL(url); } catch {}
  }
  view.thumbUrls.clear();
}

function computeDuration(view) {
  let end = 0;
  for (const clips of view.clips.values()) {
    for (const clip of clips) {
      end = Math.max(end, rationalSeconds(clip.timeline_start) + rationalSeconds(clip.timeline_duration));
    }
  }
  return end;
}

function fpsOf(view) {
  const rate = view?.settings?.sequence_frame_rate;
  const value = rate ? rationalSeconds(rate) : 30;
  return value > 0 ? value : 30;
}

async function refreshProject(view) {
  if (!view || !view.project_id) return;
  try {
    const [sequences, settingsReply, tracksReply, markersFirst] = await Promise.all([
      queryFor(view, 'project.sequences'),
      queryFor(view, 'timeline.sequence.settings'),
      queryFor(view, 'timeline.tracks', {}, 2),
      queryFor(view, 'timeline.markers', { offset: 0, limit: PAGE_SIZE }),
    ]);
    view.sequences = sequences.project_sequences || [];
    view.settings = settingsReply.timeline_sequence_settings || null;
    view.tracks = tracksReply.timeline_tracks_v2 || [];
    const markers = [...(markersFirst.timeline_marker_page?.items || [])];
    let next = markersFirst.timeline_marker_page?.next_offset;
    while (next != null) {
      const page = await queryFor(view, 'timeline.markers', { offset: next, limit: PAGE_SIZE });
      const items = page.timeline_marker_page?.items || [];
      markers.push(...items);
      next = page.timeline_marker_page?.next_offset;
      if (!items.length) break;
    }
    view.markers = markers;
    if (tracksReply.project_revision != null) view.revision = Number(tracksReply.project_revision);
    if (tracksReply.name) view.name = tracksReply.name;
    view.trackLabels = trackLabels(view);
    const clips = new Map();
    await Promise.all(
      view.tracks.map(async (track) => {
        const collected = [];
        let offset = 0;
        for (;;) {
          const page = await queryFor(
            view,
            'timeline.clips',
            { track_id: track.track_id, offset, limit: PAGE_SIZE },
            2,
          );
          const items = page.timeline_clip_page_v2?.items || [];
          collected.push(...items);
          const nextOffset = page.timeline_clip_page_v2?.next_offset;
          if (nextOffset == null || !items.length) break;
          offset = nextOffset;
        }
        clips.set(track.track_id, collected);
      }),
    );
    view.clips = clips;
    view.duration = computeDuration(view);
    if (view.playhead > view.duration) view.playhead = Math.max(0, view.duration);
    if (view.selectedClipId && !findClip(view, view.selectedClipId)) {
      view.selectedClipId = null;
      view.selectedTrackId = null;
    }
    if (!view.mediaLoaded || view.mediaDirty) await loadMediaPage(view, false);
    view.ready = true;
  } catch (error) {
    view.ready = true;
    if (error?.code !== 'REVISION_CONFLICT') throw error;
  }
}

async function loadMediaPage(view, append) {
  if (!view || view.mediaLoading) return;
  view.mediaLoading = true;
  try {
    const args = { offset: append ? view.media.length : 0, limit: PAGE_SIZE };
    if (view.mediaQuery) args.query = view.mediaQuery;
    const result = await queryFor(view, 'media.list', args);
    const page = result.media_page || { items: [], total_count: 0, next_offset: null };
    if (Number.isFinite(Number(result.project_revision)) && Number(result.project_revision) > Number(view.revision)) {
      view.revision = Number(result.project_revision);
    }
    if (result.name) view.name = result.name;
    if (!append) {
      for (const url of view.thumbUrls.values()) {
        try { URL.revokeObjectURL(url); } catch {}
      }
      view.thumbUrls.clear();
      view.thumbPending.clear();
      view.media = [];
      view.mediaById = new Map();
    }
    for (const item of page.items || []) {
      view.media.push(item);
      view.mediaById.set(item.id, item);
      view.labelCache.delete(item.id);
    }
    view.mediaTotal = page.total_count ?? view.media.length;
    view.mediaNext = page.next_offset ?? null;
    view.mediaLoaded = true;
    view.mediaDirty = false;
  } finally {
    view.mediaLoading = false;
  }
}

async function refreshMediaOnly(view) {
  if (!view) return;
  view.mediaDirty = false;
  view.mediaRefreshing = true;
  if (state.refreshTimer) {
    clearTimeout(state.refreshTimer);
    state.refreshTimer = null;
  }
  try {
    await loadMediaPage(view, false);
  } finally {
    view.mediaRefreshing = false;
    if (state.pendingRefreshRevision && Number(view.revision) >= Number(state.pendingRefreshRevision)) {
      if (state.refreshTimer) {
        clearTimeout(state.refreshTimer);
        state.refreshTimer = null;
      }
      state.pendingRefreshRevision = 0;
    }
    view.dirty = true;
    renderRoot();
  }
}

async function activateTab(key) {
  const view = getView(key);
  if (!view) return;
  state.mobileTabsOpen = false;
  if (state.activeKey === key) {
    state.page = 'editor';
    renderRoot();
    return;
  }
  try {
    await post('/api/projects/activate', { project_instance_id: view.project_instance_id });
    state.page = 'editor';
    state.mobileLeftOpen = false;
    state.mobileRightOpen = false;
    state.mobileTabsOpen = false;
    await refreshWorkspace({ reloadActive: true });
    subscribeEvents();
    if (state.modules.assistant?.onViewActivated && activeView()) {
      state.modules.assistant.onViewActivated(ctx, activeView());
    }
  } catch (error) {
    await reportError(error);
  }
}

async function saveActive() {
  const view = activeView();
  if (!view) return;
  try {
    const result = await post('/api/save', {});
    view.dirty = false;
    if (result.project_revision != null) view.revision = Number(result.project_revision);
    toast('Project saved to the host.', 'success', 2200);
    renderRoot();
  } catch (error) {
    await reportError(error);
  }
}

async function createProject(name, path) {
  try {
    await post('/api/projects/create', { path, name });
    state.page = 'editor';
    await refreshWorkspace({ reloadActive: true });
    subscribeEvents();
    toast(`Created ${name}.`, 'success');
  } catch (error) {
    await reportError(error);
  }
}

async function openProject(path) {
  try {
    await post('/api/projects/open', { path });
    state.page = 'editor';
    await refreshWorkspace({ reloadActive: true });
    subscribeEvents();
    toast('Project opened.', 'success', 2200);
  } catch (error) {
    await reportError(error);
  }
}

async function closeProject(view, discard = false) {
  if (!view) return;
  try {
    await post('/api/close', {
      project_instance_id: view.project_instance_id,
      discard_unsaved: discard,
    });
    if (state.activeKey === view.key) {
      state.activeKey = null;
      state.page = 'home';
    }
    await refreshWorkspace({ reloadActive: true });
    subscribeEvents();
    toast('Project closed.', '', 2200);
  } catch (error) {
    if (error?.code === 'WEB_UNSAVED_CHANGES') {
      showConfirm({
        title: 'Close without saving?',
        body: '<p>This project has unsaved changes. Closing it will discard them.</p>',
        confirmLabel: 'Discard and close',
        danger: true,
        onConfirm: () => closeProject(view, true),
      });
    } else {
      await reportError(error);
    }
  }
}

/* ── Media helpers ─────────────────────────────────────────────────────── */

function mediaStreams(item) {
  return item?.metadata?.streams || [];
}
function mediaHasVideo(item) {
  return mediaStreams(item).some((stream) => stream.kind === 'video');
}
function mediaHasAudio(item) {
  return mediaStreams(item).some((stream) => stream.kind === 'audio');
}
function mediaSourceKind(item) {
  return item?.source?.kind || '';
}
function mediaSceneName(item) {
  if (mediaSourceKind(item) === 'scene3d') {
    try {
      const scene = JSON.parse(item.source.scene || '{}');
      if (scene.name) return scene.name;
    } catch {}
    return '3D scene';
  }
  return '';
}
function mediaRawPath(item) {
  const source = item?.source || {};
  if (typeof source.uri === 'string') return source.uri;
  if (source.uri?.path) return source.uri.path;
  return '';
}
function mediaName(item) {
  if (!item) return 'Media';
  const scene = mediaSceneName(item);
  if (scene) return scene;
  const raw = mediaRawPath(item) || item.id || '';
  let text = String(raw);
  try { text = decodeURIComponent(text); } catch {}
  const leaf = text.split('/').pop();
  return leaf || 'clip';
}
function mediaDetails(item) {
  const metadata = item?.metadata || {};
  const parts = [];
  if (metadata.format_names?.length) parts.push(metadata.format_names.slice(0, 2).join(', '));
  if (metadata.duration?.denominator) {
    parts.push(formatDuration(metadata.duration.numerator / metadata.duration.denominator));
  }
  for (const stream of metadata.streams || []) {
    const data = stream.metadata || {};
    if (stream.kind === 'video') {
      const codec = data.codec_name ? ` ${data.codec_name}` : '';
      if (data.width && data.height) parts.push(`${data.width}×${data.height}${codec}`);
    } else if (stream.kind === 'audio') {
      parts.push(data.codec_name ? `Audio ${data.codec_name}` : 'Audio');
    }
  }
  return parts.join(' · ');
}
function mediaDuration(item) {
  const duration = item?.metadata?.duration;
  return duration?.denominator ? duration.numerator / duration.denominator : 0;
}
function lookupMedia(view, id) {
  let item = view.mediaById.get(id);
  if (item) return item;
  return null;
}
function sceneClipMedia(view, clip) {
  if (clip?.content?.type !== 'media') return null;
  return lookupMedia(view, clip.content.media_id);
}

async function loadThumb(view, item, img) {
  if (!item || !img) return;
  if (img.dataset.loaded === '1') return;
  if (view.thumbUnavailable?.has(item.id)) return;
  const kind = mediaHasVideo(item) ? 'thumbnail' : (mediaHasAudio(item) ? 'waveform' : '');
  if (!kind) return;
  const existing = view.thumbUrls.get(`${kind}:${item.id}`);
  if (existing) {
    img.src = existing;
    img.style.display = 'block';
    img.dataset.loaded = '1';
    return;
  }
  const pendingKey = `${kind}:${item.id}`;
  if (view.thumbPending.has(pendingKey)) {
    view.thumbPending.get(pendingKey).push(img);
    return;
  }
  const waiters = [img];
  view.thumbPending.set(pendingKey, waiters);
  const idbKey = `thumb:${kind}:${item.id}:${item.metadata?.file_size_bytes || 0}:${state.lowData ? 'low' : 'std'}`;
  const assign = (blob) => {
    const url = URL.createObjectURL(blob);
    view.thumbUrls.set(pendingKey, url);
    if (view.thumbUrls.size > 96) {
      const oldest = view.thumbUrls.keys().next().value;
      if (oldest && oldest !== pendingKey) {
        try { URL.revokeObjectURL(view.thumbUrls.get(oldest)); } catch {}
        view.thumbUrls.delete(oldest);
      }
    }
    for (const pendingImg of waiters) {
      pendingImg.src = url;
      pendingImg.style.display = 'block';
      pendingImg.dataset.loaded = '1';
    }
  };
  try {
    const cached = await idbGetBlob(idbKey);
    if (cached) {
      assign(cached);
      return;
    }
    let cacheKey = null;
    try {
      const answer = await post('/api/media/artifact', { kind, media_id: item.id });
      if (answer?.state === 'not_applicable' || answer?.state === 'failed') {
        view.thumbUnavailable?.add(item.id);
        return;
      }
      cacheKey = answer?.cache_key || null;
    } catch {
      return;
    }
    if (!cacheKey) {
      view.thumbUnavailable?.add(item.id);
      return;
    }
    for (let attempt = 0; attempt < 8; attempt += 1) {
      const params = new URLSearchParams({ kind, key: cacheKey, ...(state.lowData ? { low_data: '1' } : {}) });
      try {
        const response = await fetch(`/api/media/artifact?${params}`, {
          headers: {
            Accept: 'image/avif,image/webp,image/png;q=0.9,*/*;q=0.5',
            ...(state.lowData ? { 'X-OR-Low-Data': '1' } : {}),
          },
        });
        if (response.ok) {
          const blob = await response.blob();
          if (!blob.size) return;
          assign(blob);
          idbPutBlob(idbKey, blob, kind);
          return;
        }
        if (response.status === 404) {
          await new Promise((resolve) => setTimeout(resolve, 500 + attempt * 250));
          continue;
        }
        return;
      } catch {
        return;
      }
    }
  } finally {
    view.thumbPending.delete(pendingKey);
  }
}

/* ── Tracks, clips, markers ────────────────────────────────────────────── */

function trackLabels(view) {
  const counts = { video: 0, audio: 0, text: 0, caption: 0 };
  const prefix = { video: 'V', audio: 'A', text: 'T', caption: 'C' };
  const labels = new Map();
  for (const track of view.tracks) {
    const kind = counts[track.kind] != null ? track.kind : 'video';
    counts[kind] += 1;
    labels.set(track.track_id, `${prefix[kind] || 'V'}${counts[kind]}`);
  }
  return labels;
}
function trackLabel(view, trackId) {
  return view.trackLabels.get(trackId) || '—';
}
function findTrack(view, trackId) {
  return view.tracks.find((track) => track.track_id === trackId) || null;
}
function findClip(view, clipId) {
  for (const [trackId, clips] of view.clips) {
    const clip = clips.find((candidate) => candidate.clip_id === clipId);
    if (clip) return { clip, trackId, track: findTrack(view, trackId) };
  }
  return null;
}
function clipAtPlayhead(view) {
  for (const [trackId, clips] of view.clips) {
    for (const clip of clips) {
      const start = rationalSeconds(clip.timeline_start);
      const end = start + rationalSeconds(clip.timeline_duration);
      if (view.playhead > start && view.playhead < end) return { clip, trackId };
    }
  }
  return null;
}
function clipLabel(view, clip) {
  const content = clip?.content || {};
  if (content.type === 'text') return content.text || 'Text';
  if (content.type === 'caption') return content.text || 'Caption';
  if (content.type === 'media') {
    const item = lookupMedia(view, content.media_id);
    if (item) return mediaName(item);
    return view.labelCache.get(content.media_id) || 'Media';
  }
  if (content.type === 'compound' || content.type === 'sequence') return 'Sequence';
  return content.type || 'Clip';
}
function selectedClip(view) {
  if (!view?.selectedClipId) return null;
  return findClip(view, view.selectedClipId);
}

/* ── Event stream ──────────────────────────────────────────────────────── */

function subscribeEvents() {
  if (state.eventSource) {
    try { state.eventSource.close(); } catch {}
    state.eventSource = null;
  }
  const source = new EventSource('/api/events');
  state.eventSource = source;
  state.sseStatus = 'connecting';
  source.onopen = () => {
    const reconnected = state.sseStatus === 'reconnecting';
    state.sseStatus = 'live';
    state.online = true;
    updateConnectionPill();
    if (reconnected) scheduleWorkspaceReload();
  };
  source.onerror = () => {
    state.sseStatus = 'reconnecting';
    updateConnectionPill();
  };
  source.addEventListener('project_changed', (event) => {
    let payload = {};
    try { payload = JSON.parse(event.data); } catch { return; }
    const view = activeView();
    if (!view) return;
    if (payload.kind === 'project_changed') {
      if (view.mediaRefreshing) {
        if (payload.project_revision != null && Number(payload.project_revision) > Number(view.revision)) {
          view.revision = Number(payload.project_revision);
        }
        view.dirty = Boolean(payload.dirty);
        return;
      }
      if (payload.project_revision != null && Number(payload.project_revision) > Number(view.revision)) {
        view.dirty = Boolean(payload.dirty);
        state.pendingRefreshRevision = Math.max(Number(state.pendingRefreshRevision) || 0, Number(payload.project_revision));
        scheduleActiveRefresh();
        updateDirtyIndicators(view);
      } else if (payload.project_revision != null) {
        view.dirty = Boolean(payload.dirty);
        updateDirtyIndicators(view);
      }
    }
  });
  source.addEventListener('project_saved', (event) => {
    let payload = {};
    try { payload = JSON.parse(event.data); } catch { return; }
    const view = activeView();
    if (!view) return;
    if (payload.project_revision != null) view.revision = Number(payload.project_revision);
    view.dirty = false;
    updateDirtyIndicators(view);
  });
  source.addEventListener('session_closing', () => {
    scheduleWorkspaceReload();
  });
  source.addEventListener('workspace_changed', () => {
    scheduleWorkspaceReload();
  });
}

function scheduleActiveRefresh() {
  if (state.refreshTimer) return;
  state.refreshTimer = setTimeout(async () => {
    state.refreshTimer = null;
    const view = activeView();
    if (!view) return;
    const target = Number(state.pendingRefreshRevision) || 0;
    if (target && Number(view.revision) >= target) {
      state.pendingRefreshRevision = 0;
      return;
    }
    try {
      await refreshProject(view);
      if (Number(state.pendingRefreshRevision) <= Number(view.revision)) {
        state.pendingRefreshRevision = 0;
      } else {
        scheduleActiveRefresh();
      }
      renderRoot();
    } catch {}
  }, 180);
}
function scheduleWorkspaceReload() {
  if (state.workspaceTimer) return;
  state.workspaceTimer = setTimeout(async () => {
    state.workspaceTimer = null;
    try {
      await refreshWorkspace({ reloadActive: true });
      subscribeEvents();
    } catch {}
  }, 120);
}

function updateConnectionPill() {
  const pill = document.getElementById('conn-pill');
  if (!pill) return;
  const offline = !state.online || state.sseStatus === 'reconnecting';
  pill.classList.toggle('is-offline', offline);
  pill.classList.toggle('is-connecting', !offline && state.sseStatus !== 'live');
  const label = pill.querySelector('.label');
  if (label) {
    label.textContent = offline
      ? (state.online ? 'Reconnecting' : 'Offline')
      : (state.sseStatus === 'live' ? 'Live' : 'Connecting');
  }
  const banner = document.getElementById('offline-banner');
  if (banner) {
    const show = offline;
    banner.classList.toggle('is-shown', show);
    const text = banner.querySelector('.banner-text');
    if (text) {
      text.textContent = state.online
        ? 'Connection to the host was interrupted — reconnecting…'
        : 'Offline — the editor runs on the host. Reconnect through the VPN to continue.';
    }
  }
}
function updateDirtyIndicators(view) {
  const titleWrap = document.querySelector('.project-title-wrap');
  if (titleWrap) titleWrap.classList.toggle('is-dirty', Boolean(view.dirty));
  const stateLabel = document.querySelector('.save-state .label');
  if (stateLabel) stateLabel.textContent = view.dirty ? 'Unsaved' : 'Saved';
  const activeTab = document.querySelector('.workspace-tab.is-active');
  if (activeTab) activeTab.classList.toggle('is-dirty', Boolean(view.dirty));
  const pending = document.getElementById('assistant-playhead');
  if (pending) pending.textContent = `Playhead ${view.playhead.toFixed(2)} s`;
}

/* ── Viewer / playback ─────────────────────────────────────────────────── */

function requestFrame(view, { force = false, debounce = 50 } = {}) {
  if (!view) return;
  if (view.frameTimer) clearTimeout(view.frameTimer);
  view.frameTimer = setTimeout(() => {
    view.frameTimer = null;
    drawFrame(view, force);
  }, debounce);
}

async function drawFrame(view, force) {
  if (!view || !view.project_id) return;
  if (view.frameBusy) return;
  const fps = fpsOf(view);
  const numerator = Math.round(view.playhead * fps);
  const denominator = Math.round(fps);
  const key = `${view.revision}:${numerator}/${denominator}:${state.lowData ? 'low' : 'std'}`;
  if (!force && key === view.frameKey) return;
  view.frameKey = key;
  view.frameBusy = true;
  const maxWidth = state.lowData ? 640 : 1280;
  const idbKey = `frame:${view.project_id}:${view.revision}:${numerator}/${denominator}:${maxWidth}`;
  const showFrameUrl = (url) => {
    view.frameError = '';
    const img = document.getElementById('frame');
    if (img) {
      img.src = url;
      img.dataset.objectUrl = url;
      img.style.display = 'block';
    }
    const placeholder = document.getElementById('viewer-placeholder');
    if (placeholder) placeholder.classList.remove('is-shown');
  };
  try {
    if (!force) {
      const cached = await idbGetBlob(idbKey);
      if (cached) {
        const url = URL.createObjectURL(cached);
        view.frameUrls.set(key, url);
        while (view.frameUrls.size > 18) {
          const oldest = view.frameUrls.keys().next().value;
          if (oldest === key) break;
          try { URL.revokeObjectURL(view.frameUrls.get(oldest)); } catch {}
          view.frameUrls.delete(oldest);
        }
        showFrameUrl(url);
        return;
      }
    }
    const response = await fetch(
      `/api/preview/frame?numerator=${numerator}&denominator=${denominator}&max_width=${maxWidth}`,
      { headers: state.lowData ? { 'X-OR-Low-Data': '1' } : {} },
    );
    if (!response.ok) {
      let message = 'The host has no picture at this position.';
      try {
        const decoded = await response.json();
        if (decoded?.message) message = decoded.message;
      } catch {}
      view.frameError = message;
      renderViewerFrame(view);
      return;
    }
    const blob = await response.blob();
    if (!blob.size) return;
    const url = URL.createObjectURL(blob);
    view.frameUrls.set(key, url);
    while (view.frameUrls.size > 18) {
      const oldest = view.frameUrls.keys().next().value;
      if (oldest === key) break;
      try { URL.revokeObjectURL(view.frameUrls.get(oldest)); } catch {}
      view.frameUrls.delete(oldest);
    }
    showFrameUrl(url);
    idbPutBlob(idbKey, blob, 'frame');
  } catch {
    view.frameError = 'The host could not be reached.';
    renderViewerFrame(view);
  } finally {
    view.frameBusy = false;
  }
}

function renderViewerFrame(view) {
  const img = document.getElementById('frame');
  const placeholder = document.getElementById('viewer-placeholder');
  if (!view || !img || !placeholder) return;
  const url = view.frameUrls.get(view.frameKey);
  if (url && !view.frameError) {
    img.src = url;
    img.style.display = 'block';
    placeholder.classList.remove('is-shown');
  } else if (view.frameError) {
    placeholder.innerHTML = `<span class="hint">${esc(view.frameError)}</span>`;
    placeholder.classList.add('is-shown');
  } else {
    placeholder.innerHTML = `<div class="spinner" aria-hidden="true"></div><span class="hint">Rendering the preview frame…</span>`;
    placeholder.classList.add('is-shown');
  }
}

function seekTo(seconds, { host = true } = {}) {
  const view = activeView();
  if (!view) return;
  view.playhead = Math.min(Math.max(seconds, 0), Math.max(view.duration, 0));
  updatePlayheadDom(view);
  if (host) {
    post('/api/preview/transport', {
      action: 'seek',
      position: rationalAt(view.playhead, fpsOf(view), false),
      host_audio: false,
    }).catch(() => {});
  }
  requestFrame(view, { force: false, debounce: 40 });
}

function updatePlayheadDom(view) {
  const playhead = document.getElementById('timeline-playhead');
  if (playhead && state.timelineLayout) {
    const { headW, laneW, span } = state.timelineLayout;
    playhead.style.left = `${headW + (view.playhead / span) * laneW}px`;
  }
  const scrub = document.getElementById('scrub');
  if (scrub) scrub.value = String(view.playhead);
  const timecode = document.getElementById('timecode');
  if (timecode) timecode.textContent = formatTimecode(view.playhead, fpsOf(view));
  const head = document.getElementById('playhead-clock');
  if (head) head.textContent = `${view.playhead.toFixed(2)} s`;
}

async function startPlayback() {
  const view = activeView();
  if (!view || view.playing) return;
  if (view.playhead >= view.duration) view.playhead = 0;
  view.playing = true;
  view.playFrom = view.playhead;
  view.playStart = performance.now();
  post('/api/preview/transport', { action: 'play', host_audio: false }).catch(() => {});
  const playButton = document.getElementById('play-pause');
  if (playButton) playButton.innerHTML = icon('pause');
  startViewerAudio(view);
  let lastFrameAt = 0;
  const tick = () => {
    if (!view.playing || state.activeKey !== view.key) return;
    const position = view.playFrom + (performance.now() - view.playStart) / 1000;
    if (position >= view.duration) {
      view.playhead = view.duration;
      view.playing = false;
      updatePlayheadDom(view);
      post('/api/preview/transport', { action: 'pause', host_audio: false }).catch(() => {});
      stopViewerAudio(view);
      const button = document.getElementById('play-pause');
      if (button) button.innerHTML = icon('play');
      requestFrame(view, { force: true });
      return;
    }
    view.playhead = position;
    updatePlayheadDom(view);
    const now = performance.now();
    if (now - lastFrameAt > 140) {
      lastFrameAt = now;
      requestFrame(view, { debounce: 0 });
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  requestFrame(view);
}

function stopPlayback() {
  const view = activeView();
  if (!view || !view.playing) return;
  view.playing = false;
  post('/api/preview/transport', { action: 'pause', host_audio: false }).catch(() => {});
  stopViewerAudio(view);
  const button = document.getElementById('play-pause');
  if (button) button.innerHTML = icon('play');
  requestFrame(view, { force: false });
}

function startViewerAudio(view) {
  stopViewerAudio(view);
  if (state.lowData || !state.online) return;
  if (view.playhead >= view.duration) return;
  const remaining = view.duration - view.playhead;
  if (remaining <= 0.05) return;
  const duration = Math.min(10, Math.max(1, remaining));
  const fps = Math.round(fpsOf(view)) || 30;
  const startNum = Math.round(view.playhead * fps);
  const durNum = Math.round(duration * fps);
  const params = new URLSearchParams({
    start_numerator: String(startNum),
    start_denominator: String(fps),
    duration_numerator: String(durNum),
    duration_denominator: String(fps),
  });
  const audio = new Audio(`/api/preview/audio?${params}`);
  audio.preload = 'auto';
  audio.volume = 0.85;
  view.audio = audio;
  view.audioStart = view.playhead;
  view.audioAnchor = performance.now();
  audio.play().catch(() => {});
}
function stopViewerAudio(view) {
  if (!view.audio) return;
  try { view.audio.pause(); } catch {}
  try { view.audio.src = ''; } catch {}
  view.audio = null;
}

/* ── CSS / layout helpers ──────────────────────────────────────────────── */

function canvasOf(view) {
  const canvas = view?.settings?.sequence_canvas;
  if (!canvas) return { width: 1920, height: 1080 };
  return canvas;
}
function shutterText(view, fps) {
  const fraction = view?.settings?.shutter?.fraction_basis_points || 0;
  if (!fraction) return 'Closed';
  return `${Number(((fraction / 10000) * (1 / fps)).toFixed(4))} s`;
}
function frameRateText(view) {
  const rate = view?.settings?.sequence_frame_rate;
  const value = rate ? rationalSeconds(rate) : 30;
  return `${Number(value.toFixed(3))} fps`;
}
function trackStateOf(view, track) {
  return track.state || { locked: false, visible: true, muted: false, solo: false };
}

/* ── Rendering: root, pages, editor ────────────────────────────────────── */

let renderQueued = false;
function scheduleRender() {
  if (renderQueued) return;
  renderQueued = true;
  requestAnimationFrame(() => {
    renderQueued = false;
    renderRoot();
  });
}

function renderRoot() {
  if (!state.info && !state.session) {
    root.innerHTML = `<div class="boot-screen"><div class="boot-brand"><img src="/icons/favicon-32.png" width="40" height="40" alt="OR" /></div><div class="spinner" aria-hidden="true"></div><div class="boot-state">Connecting to OR Core…</div></div>`;
    return;
  }
  const menubar = renderMenubarHtml();
  const banner = `<div class="offline-banner" id="offline-banner" role="status">${icon('wifiOff')}<span class="banner-text"></span><button class="button small ghost" data-action="reconnect">Reconnect</button></div>`;
  const editor = state.page === 'editor' && activeView();
  if (editor) {
    root.innerHTML = `<div class="app">${menubar}${banner}${renderEditorHtml(activeView())}</div>`;
  } else {
    const titles = { files: 'Files & devices', settings: 'Settings', projects: 'Projects', home: 'Home' };
    const title = titles[state.page] || 'Home';
    let screen = '';
    if (state.page === 'files') screen = '<div id="page-host"></div>';
    else if (state.page === 'settings') screen = renderSettingsHtml();
    else if (state.page === 'projects') screen = renderProjectsHtml();
    else screen = renderHomeHtml();
    const tabStrip = (state.tabs || []).length > 1 ? renderTabStripHtml(state.tabs) : '';
    root.innerHTML = `<div class="app">${menubar}${banner}${tabStrip}${renderShellTopBarHtml(title)}<div class="workspace-body">${renderWorkspaceNavHtml()}${screen}</div>${renderCompactNavHtml()}</div>`;
  }
  updateConnectionPill();
  renderOverlay();
  if (editor) hydrateEditor(activeView());
  else if (state.page === 'files') mountFilesPage();
}

function renderShellTopBarHtml(title) {
  return `<header class="app-topbar">
    <div class="identity">
      <button class="brand-logo" type="button" data-action="open-home" title="OR home" aria-label="OR home"><img src="/icons/favicon-32.png" alt="" /></button>
      <span class="brand-name desktop-only">OR</span>
      <div class="top-divider desktop-only"></div>
      <div class="project-title-wrap"><span class="project-title">${esc(title)}</span></div>
    </div>
    <div class="top-actions">
      <button class="icon-button compact-only" type="button" data-menu="workspace" title="Workspace" aria-label="Workspace menu" aria-haspopup="true">${icon('more')}</button>
      <button class="icon-button" type="button" data-action="palette" title="Search commands (Ctrl+K)" aria-label="Search commands">${icon('search')}</button>
      <button class="icon-button desktop-only" type="button" data-action="open-files" title="Files &amp; devices" aria-label="Files and devices">${icon('device')}</button>
      <button class="icon-button desktop-only" type="button" data-action="open-settings" title="Settings" aria-label="Settings">${icon('settings')}</button>
    </div>
  </header>`;
}

function renderWorkspaceNavHtml() {
  const item = (id, label, iconName, action) =>
    `<button type="button" class="nav-item ${state.page === id ? 'is-active' : ''}" data-action="${action}" aria-current="${state.page === id ? 'page' : 'false'}">${icon(iconName)}<span>${esc(label)}</span></button>`;
  return `<nav class="workspace-nav" aria-label="Workspace">
    <div class="nav-heading">Workspace</div>
    ${item('home', 'Home', 'home', 'open-home')}
    ${item('projects', 'Projects', 'folder', 'open-projects')}
    ${item('files', 'Files & devices', 'device', 'open-files')}
    <div class="nav-heading">Application</div>
    ${item('settings', 'Settings', 'settings', 'open-settings')}
  </nav>`;
}

function renderCompactNavHtml() {
  const item = (id, label, iconName, action) =>
    `<button type="button" class="${state.page === id ? 'is-active' : ''}" data-action="${action}" aria-label="${escAttr(label)}" aria-current="${state.page === id ? 'page' : 'false'}">${icon(iconName)}<span>${esc(label)}</span></button>`;
  return `<nav class="compact-nav" aria-label="Workspace">
    ${item('home', 'Home', 'home', 'open-home')}
    ${item('projects', 'Projects', 'folder', 'open-projects')}
    ${item('files', 'Files', 'device', 'open-files')}
    ${item('settings', 'Settings', 'settings', 'open-settings')}
  </nav>`;
}

function renderMenubarHtml() {
  const items = [
    ['file', 'File'],
    ['edit', 'Edit'],
    ['view', 'View'],
    ['or', 'OR'],
  ];
  return `<header class="menubar" role="menubar">
    ${items.map(([id, label]) => `<button type="button" data-action="menu" data-menu="${id}" class="${state.openMenu === id ? 'is-open' : ''}" role="menuitem" aria-haspopup="true">${label}</button>`).join('')}
    <span class="menu-spacer"></span>
    <button class="search-command" type="button" data-action="palette" title="Search commands (Ctrl+K)" aria-label="Search commands">${icon('search')}<span>Search commands</span><kbd>Ctrl+K</kbd></button>
    <span class="conn-pill" id="conn-pill" title="Connection to the host"><span class="dot"></span><span class="label">Connecting</span></span>
    ${state.lowData ? `<span class="lowdata-pill" title="Low-data mode: smaller previews, lower-resolution thumbnails and no audio prefetch">Low data</span>` : ''}
  </header>`;
}

function renderHomeHtml() {
  const openSet = new Map((state.tabs || []).map((tab) => [tab.path, tab]));
  const recent = state.recent || [];
  const rows = recent.length
    ? recent.slice(0, 5).map((row) => {
      const openTab = openSet.get(row.path);
      return `<div class="list-row">
        <div class="row-main">
          <div class="row-title">${esc(row.name || 'Project')}</div>
          <div class="row-sub">${esc(row.path || '')}</div>
        </div>
        ${openTab ? `<span class="chip">Open</span>` : ''}
        <button class="button small" data-action="${openTab ? 'select-tab' : 'open-recent'}" ${openTab ? `data-instance="${escAttr(openTab.project_instance_id)}"` : `data-path="${escAttr(row.path)}"`}>${openTab ? 'Switch' : 'Open'}</button>
      </div>`;
    }).join('')
    : `<div class="empty-card">No recent projects yet. Create one on the host.</div>`;
  const info = state.info || {};
  return `<div class="page-screen"><div class="page-wrap">
    <h1 class="page-title">Home</h1>
    <p class="page-lede">Projects and recent work</p>
    <div class="home-actions">
      <button class="button primary" data-action="new-project">${icon('plus')} New Project</button>
      <button class="button" data-action="open-project">${icon('folder')} Open Project</button>
      <button class="button" data-action="open-files">${icon('host')} Files &amp; devices</button>
      <button class="button" data-action="open-settings">${icon('settings')} Settings</button>
    </div>
    <div class="home-grid">
      <section class="card-section">
        <div class="card-section-head"><h2>Recent Projects</h2><button class="button small ghost" data-action="open-files" data-scope="projects">View all</button></div>
        <div class="card-section-body">${rows}</div>
      </section>
      <div style="display:flex;flex-direction:column;gap:18px">
        <section class="card-section">
          <div class="card-section-head"><h2>Quick actions</h2></div>
          <div class="quick-grid">
            <button class="quick-tile" data-action="open-files"><span>Upload to host</span><span class="sub">Media or .orproj from this device</span></button>
            <button class="quick-tile" data-action="open-files" data-scope="exports"><span>Download to device</span><span class="sub">Export or host media</span></button>
            <button class="quick-tile" data-action="open-settings"><span>Low-data mode</span><span class="sub">${state.lowData ? 'On' : 'Off'} · optimise mobile VPN data</span></button>
            <button class="quick-tile" data-action="open-settings"><span>Host address</span><span class="sub">${esc(location.origin)}</span></button>
          </div>
        </section>
        <section class="card-section">
          <div class="card-section-head"><h2>Host connection</h2></div>
          <div class="card-section-body">
            <div class="kv-row"><span class="kv-key">Host</span><span class="kv-val">${esc(location.host)}</span></div>
            <div class="kv-row"><span class="kv-key">Version</span><span class="kv-val">${esc(info.version || '—')}</span></div>
            <div class="kv-row"><span class="kv-key">Core API</span><span class="kv-val">${esc(String(info.core_api_version ?? '—'))}</span></div>
            <div class="kv-row"><span class="kv-key">Licence</span><span class="kv-val">${esc(info.license || '—')}</span></div>
          </div>
        </section>
      </div>
    </div>
  </div></div>`;
}

function renderProjectsHtml() {
  const rows = (state.recent || []).map((row) => `<div class="list-row">
    <div class="row-main"><div class="row-title">${esc(row.name)}</div><div class="row-sub">${esc(row.path)}</div></div>
    <button class="button small" data-action="open-recent" data-path="${escAttr(row.path)}">Open</button>
  </div>`).join('') || '<div class="empty-card">No host projects found.</div>';
  return `<div class="page-screen"><div class="page-wrap">
    <div class="page-kicker">Host storage</div>
    <h1 class="page-title">Host projects</h1>
    <p class="page-lede">Projects stored on the machine running OR Core.</p>
    <div class="home-actions">
      <button class="button primary" data-action="new-project">+ New project</button>
      <button class="button" data-action="open-files" data-scope="projects">Browse host projects</button>
    </div>
    <section class="card-section"><div class="card-section-head"><h2>Recent host projects</h2></div><div class="card-section-body">${rows}</div></section>
  </div></div>`;
}

function renderSettingsHtml() {
  const info = state.info || {};
  return `<div class="page-screen"><div class="page-wrap">
    <div class="page-kicker">Workspace</div>
    <h1 class="page-title">Settings</h1>
    <p class="page-lede">Device-specific presentation and transport choices. Workspace data stays on the host.</p>
    <div class="settings-grid">
      <section class="card-section">
        <div class="card-section-head"><h2>Data &amp; network</h2></div>
        <div class="settings-row">
          <div><div class="label">Low-data mode</div><div class="hint">Requests smaller preview frames, lower-resolution WebP/AVIF thumbnails, stops preview-audio prefetch and keeps the page lighter over mobile VPN links.</div></div>
          <button class="switch ${state.lowData ? 'is-on' : ''}" type="button" role="switch" aria-checked="${state.lowData}" aria-label="Low-data mode" data-action="toggle-low-data"></button>
        </div>
        <div class="settings-row">
          <div><div class="label">Connection</div><div class="hint">Streaming from ${esc(location.origin)} · status ${esc(state.online ? state.sseStatus : 'offline')}</div></div>
          <button class="button" data-action="reconnect">Reconnect</button>
        </div>
        <div class="settings-row">
          <div><div class="label">Installable app</div><div class="hint">The service worker caches only the application shell and small assets; live project data always comes from the host.</div></div>
          <button class="button" data-action="install-pwa" ${state.installPrompt ? '' : 'disabled'}>Install app</button>
        </div>
        <div class="settings-row">
          <div><div class="label">Device caches</div><div class="hint">Clears local HTTP and thumbnails caches on this device. Host projects, media and exports are never touched.</div></div>
          <button class="button danger" data-action="clear-caches">Clear local caches</button>
        </div>
      </section>
      <section class="card-section">
        <div class="card-section-head"><h2>Application</h2></div>
        <div class="settings-row"><div><div class="label">Name</div><div class="hint">${esc(info.name || 'OR')}</div></div></div>
        <div class="settings-row"><div><div class="label">Version</div><div class="hint">${esc(info.version || '—')}</div></div></div>
        <div class="settings-row"><div><div class="label">Core API</div><div class="hint">${esc(String(info.core_api_version ?? '—'))}</div></div></div>
        <div class="settings-row"><div><div class="label">Licence</div><div class="hint">${esc(info.license || '—')}</div></div></div>
      </section>
      <section class="card-section">
        <div class="card-section-head"><h2>Host &amp; device files</h2></div>
        <div class="settings-row">
          <div><div class="label">Host storage</div><div class="hint">Projects, media and exports on the machine running OR Core.</div></div>
          <button class="button" data-action="open-files" data-scope="projects">Browse host files</button>
        </div>
      </section>
    </div>
  </div></div>`;
}

function renderTabStripHtml(tabs) {
  const tabHtml = tabs.map((tab) => {
    const viewForKey = getView(tab.project_instance_id);
    const active = tab.project_instance_id === state.activeKey;
    const name = viewForKey?.name || tab.name || 'Untitled';
    const dirty = Boolean(viewForKey?.dirty);
    return `<button class="workspace-tab ${active ? 'is-active' : ''} ${dirty ? 'is-dirty' : ''}" type="button" role="tab" aria-selected="${active}" data-action="select-tab" data-instance="${escAttr(tab.project_instance_id)}" title="${escAttr(viewForKey?.path || tab.path || name)}">
      <span class="tab-dirty"></span><span class="tab-name">${esc(name)}</span>
      ${tabs.length > 1 ? `<span class="tab-close" role="button" aria-label="Close ${escAttr(name)}" data-action="close-tab" data-instance="${escAttr(tab.project_instance_id)}">×</span>` : ''}
    </button>`;
  }).join('');
  return `<div class="tabstrip ${tabs.length <= 1 ? 'is-single' : ''}" role="tablist">${tabHtml}<button class="tab-add" type="button" data-action="new-project" title="New project" aria-label="New project">${icon('plus')}</button></div>`;
}

function renderToolTabsHtml() {
  return `<div class="tool-tabs" role="tablist" aria-label="Editing tools">${TOOLS.map((tool) =>
    `<button type="button" class="${state.tool === tool.id ? 'is-selected' : ''}" data-action="tool" data-tool="${tool.id}" title="${escAttr(tool.label)}" aria-label="${escAttr(tool.label)}" aria-selected="${state.tool === tool.id}">${icon(tool.icon)}<span>${esc(tool.short)}</span></button>`,
  ).join('')}</div>`;
}

function renderToolDockHtml() {
  const toolButton = (tool) => {
    const selected = state.mobileLeftOpen && state.tool === tool.id;
    return `<button type="button" class="${selected ? 'is-selected' : ''}" data-action="tool" data-tool="${tool.id}" title="${escAttr(tool.label)}" aria-label="${escAttr(tool.label)}" aria-pressed="${selected}">${icon(tool.icon)}</button>`;
  };
  const rightButton = (id, label, iconName) => {
    const selected = state.mobileRightOpen && state.rightTab === id;
    return `<button type="button" class="${selected ? 'is-selected' : ''}" data-action="right-tab" data-tab="${id}" title="${escAttr(label)}" aria-label="${escAttr(label)}" aria-pressed="${selected}">${icon(iconName)}</button>`;
  };
  return `<nav class="tool-dock" aria-label="Editing tools">
    ${toolButton(TOOLS[0])}
    ${rightButton('inspector', 'Inspector', 'panel')}
    ${rightButton('assistant', 'Assistant', 'sparkle')}
    <span class="dock-sep" aria-hidden="true"></span>
    ${TOOLS.slice(1).map(toolButton).join('')}
  </nav>`;
}

function renderEditorSheetsHtml(tabs) {
  const sheet = state.mobileLeftOpen || state.mobileRightOpen || state.mobileTabsOpen;
  if (!sheet) return '';
  const backdrop = '<div class="sheet-backdrop" data-action="close-sheets" aria-hidden="true"></div>';
  if (state.mobileTabsOpen) {
    const rows = tabs.map((tab) => {
      const viewForKey = getView(tab.project_instance_id);
      const active = tab.project_instance_id === state.activeKey;
      const dirty = Boolean(viewForKey?.dirty);
      return `<div class="list-row ${active ? 'is-active' : ''}">
        <span class="tab-dirty ${dirty ? 'is-dirty' : ''}"></span>
        <button class="row-main" type="button" data-action="select-tab" data-instance="${escAttr(tab.project_instance_id)}" style="text-align:left">
          <span class="row-title">${esc(viewForKey?.name || tab.name || 'Untitled')}</span>
          <span class="row-sub">${esc(viewForKey?.path || tab.path || '')}</span>
        </button>
        ${active ? '<span class="chip">Open</span>' : `<button class="button small" type="button" data-action="select-tab" data-instance="${escAttr(tab.project_instance_id)}">Switch</button>`}
      </div>`;
    }).join('');
    return `${backdrop}<section class="bottom-sheet tab-sheet" role="dialog" aria-label="Open projects">
      <div class="panel-mobile-bar"><span class="grow">Open projects</span><button class="icon-button" type="button" data-action="close-sheets" aria-label="Close open projects">${icon('close')}</button></div>
      <div class="tab-sheet-list">${rows || '<div class="empty-state">No open projects.</div>'}</div>
      <div class="tab-sheet-foot"><button class="button" type="button" data-action="new-project">${icon('plus')} New project</button></div>
    </section>`;
  }
  return backdrop;
}

function renderEditorHtml(view) {
  const tabs = state.tabs || [];
  const canvas = canvasOf(view);
  const fps = fpsOf(view);
  const tool = TOOLS.find((entry) => entry.id === state.tool) || TOOLS[0];
  const tabStrip = tabs.length > 1 ? renderTabStripHtml(tabs) : '';
  return `<div class="app-shell">
    ${tabStrip}
    <div class="app-topbar">
      <button class="brand-return" type="button" data-action="open-home" title="Home" aria-label="Home">${icon('back')}</button>
      <div class="identity">
        <button class="brand-logo" type="button" data-action="open-home" title="OR home" aria-label="OR home"><img src="/icons/favicon-32.png" alt="" /></button>
        <span class="brand-name desktop-only">OR</span>
        <div class="top-divider desktop-only"></div>
        <div class="project-title-wrap ${view.dirty ? 'is-dirty' : ''}">
          <span class="project-title" title="${escAttr(view.path)}">${esc(view.name || 'Project')}</span>
          <span class="save-state"><span class="dot"></span><span class="label">${view.dirty ? 'Unsaved' : 'Saved'}</span></span>
        </div>
      </div>
      <div class="top-actions">
        ${tabs.length > 1 ? `<button class="icon-button compact-only" type="button" data-action="open-tabs-sheet" title="Open projects (${tabs.length})" aria-label="Open projects, ${tabs.length} open">${icon('tab')}</button>` : ''}
        <button class="icon-button compact-only" type="button" data-menu="project" title="Project actions" aria-label="Project actions" aria-haspopup="true">${icon('more')}</button>
        <button class="icon-button compact-only" type="button" data-action="palette" title="Search commands (Ctrl+K)" aria-label="Search commands">${icon('search')}</button>
        <button class="icon-button desktop-only" type="button" data-action="import-media" title="Import Media (Ctrl+I)" aria-label="Import media">${icon('import')}</button>
        <button class="icon-button desktop-only" type="button" data-action="save" title="Save (Ctrl+S)" aria-label="Save project">${icon('save')}</button>
        <button class="icon-button desktop-only" type="button" data-action="undo" title="Undo (Ctrl+Z)" aria-label="Undo">${icon('undo')}</button>
        <button class="icon-button desktop-only" type="button" data-action="redo" title="Redo (Ctrl+Shift+Z)" aria-label="Redo">${icon('redo')}</button>
        <button class="icon-button desktop-only" type="button" data-action="close-project" title="Close Project" aria-label="Close project">${icon('close')}</button>
        <button class="button primary export-top" type="button" data-action="open-export" title="Export Video (Ctrl+E)" aria-label="Export video">${icon('export')}<span class="label">Export</span></button>
      </div>
    </div>
    <div class="editor-body">
      ${renderEditorSheetsHtml(tabs)}
      ${renderToolDockHtml()}
      <div class="editor-main">
      <div class="upper">
        <section class="left-panel ${state.mobileLeftOpen ? 'is-open' : ''}" id="left-panel" aria-label="${escAttr(tool.label)}">
          <div class="panel-mobile-bar"><span class="grow">${esc(tool.label)}</span><button class="icon-button" type="button" data-action="close-mobile-panel" data-side="left" aria-label="Close tool panel">${icon('close')}</button></div>
          ${renderToolTabsHtml()}
          <div class="panel-content ${state.tool === 'media' ? 'is-media-panel' : ''}" id="left-panel-body"></div>
        </section>
        <section class="viewer-column" aria-label="Viewer">
          <div class="viewer-head">
            <span class="label">Viewer</span>
            <span class="chip hide-phone" title="Sequence canvas">${canvas.width} × ${canvas.height}</span>
            ${state.lowData ? '<span class="chip" title="Low-data preview">Low data</span>' : ''}
            <button class="icon-button" type="button" data-action="refresh-frame" title="Refresh frame" aria-label="Refresh frame">${icon('refresh')}</button>
          </div>
          <div class="viewer-stage">
            <img class="viewer-frame" id="frame" alt="Preview frame" />
            <div class="viewer-placeholder" id="viewer-placeholder"></div>
          </div>
          <div class="transport">
            <div class="scrub-wrap">
              <input class="scrub" id="scrub" type="range" min="0" max="${Math.max(view.duration, 0.001)}" step="0.001" value="${view.playhead}" aria-label="Playhead" />
              <div class="scrub-marks" id="scrub-marks"></div>
            </div>
            <div class="transport-row">
              <span class="timecode" id="timecode">${formatTimecode(view.playhead, fps)}</span>
              <div class="transport-center">
                <button class="icon-button" type="button" data-action="step-back" title="Previous frame" aria-label="Previous frame">${icon('stepBack')}</button>
                <button class="icon-button play-button" type="button" id="play-pause" data-action="play-pause" title="Play/Pause" aria-label="Play">${icon(view.playing ? 'pause' : 'play')}</button>
                <button class="icon-button" type="button" data-action="step-forward" title="Next frame" aria-label="Next frame">${icon('stepForward')}</button>
              </div>
              <div class="right">
                <span title="Frame rate">${frameRateText(view)}</span>
                <span title="Duration">${formatClock(view.duration)}</span>
              </div>
            </div>
          </div>
        </section>
        <section class="right-panel ${state.mobileRightOpen ? 'is-open' : ''}" id="right-panel" aria-label="Inspector and Assistant">
          <div class="panel-mobile-bar"><span class="grow">${state.rightTab === 'inspector' ? 'Inspector' : 'Assistant'}</span><button class="icon-button" type="button" data-action="close-mobile-panel" data-side="right" aria-label="Close panel">${icon('close')}</button></div>
          <div class="right-tabs" role="tablist">
            <button type="button" class="${state.rightTab === 'inspector' ? 'is-selected' : ''}" data-action="right-tab" data-tab="inspector" role="tab" aria-selected="${state.rightTab === 'inspector'}">Inspector</button>
            <button type="button" class="${state.rightTab === 'assistant' ? 'is-selected' : ''}" data-action="right-tab" data-tab="assistant" role="tab" aria-selected="${state.rightTab === 'assistant'}">Assistant</button>
          </div>
          <div class="right-body" id="right-body"></div>
        </section>
      </div>
      <section class="timeline-panel" id="timeline-panel" aria-label="Timeline">
        <div class="timeline-toolbar">
          <span class="timeline-title">Timeline</span>
          <span class="tl-group">
            <button class="icon-button" type="button" data-action="split-at-playhead" title="Split at playhead (Ctrl+B)" aria-label="Split at playhead">${icon('scissors')}</button>
            <button class="icon-button" type="button" data-action="zoom-out" title="Zoom out" aria-label="Zoom out">${icon('zoomOut')}</button>
            <span class="zoom-label">${Math.round(view.zoom * 100)}%</span>
            <button class="icon-button" type="button" data-action="zoom-in" title="Zoom in" aria-label="Zoom in">${icon('zoomIn')}</button>
            <button class="tl-toggle" type="button" data-action="zoom-fit" title="Fit timeline">${icon('fit')}<span>Fit</span></button>
          </span>
          <button class="tl-toggle ${view.snap ? 'is-active' : ''}" type="button" data-action="toggle-snap" aria-pressed="${view.snap}" title="Snap to edges, markers and beats">${icon('snap')}<span>Snap</span></button>
          <div class="tl-group">
            <button class="button small ghost" type="button" data-action="add-track-menu" title="Add track" aria-label="Add track">${icon('plus')}</button>
            <button class="button small ghost" type="button" data-action="add-text" title="Add a title at the playhead">Add a title</button>
          </div>
          <button class="icon-button" type="button" data-action="delete-clip" title="Delete clip (Del)" aria-label="Delete clip">${icon('remove')}</button>
          <button class="icon-button" type="button" data-action="add-marker" title="Add marker" aria-label="Add marker">${icon('plus')}</button>
          <button class="tl-ai-chip" type="button" data-action="quick-title" title="Add a title at the playhead">${icon('sparkle')}<span>Give the video a title</span></button>
        </div>
        <div class="timeline-scroll" id="timeline-scroll">
          <div class="timeline-inner" id="timeline-inner"></div>
        </div>
      </section>
      </div>
    </div>
  </div>`;
}

function hydrateEditor(view) {
  renderLeftPanel(view);
  renderRightPanel(view);
  renderTimeline(view);
  renderViewerFrame(view);
  updatePlayheadDom(view);
  updateScrubMax(view);
  requestFrame(view, { force: false, debounce: 30 });
}

function updateScrubMax(view) {
  const scrub = document.getElementById('scrub');
  if (scrub) {
    scrub.max = String(Math.max(view.duration, 0.001));
    scrub.value = String(Math.min(view.playhead, Math.max(view.duration, 0)));
  }
  const marks = document.getElementById('scrub-marks');
  if (marks) {
    marks.innerHTML = '';
    const span = Math.max(view.duration, 1);
    const count = 8;
    for (let i = 0; i <= count; i += 1) {
      const tick = document.createElement('span');
      tick.className = 'tick';
      tick.style.left = `${(i / count) * 100}%`;
      marks.append(tick);
    }
  }
}

/* ── Left panel ────────────────────────────────────────────────────────── */

function renderLeftPanel(view) {
  const body = document.getElementById('left-panel-body');
  if (!body || !view) return;
  body.classList.toggle('is-media-panel', state.tool === 'media');
  if (state.tool === 'media') {
    body.innerHTML = mediaPanelHtml(view);
    renderMediaRows(view);
  } else if (state.tool === 'text') {
    body.innerHTML = textPanelHtml(view);
  } else if (state.tool === 'audio') {
    body.innerHTML = audioPanelHtml(view);
  } else if (state.tool === 'scopes') {
    body.innerHTML = scopesPanelHtml(view);
    drawScopes(view);
  } else if (state.tool === 'levels') {
    body.innerHTML = levelsPanelHtml(view);
  } else if (state.tool === 'scene3d') {
    mountModulePanel('scene3d', body, view);
  } else if (state.tool === 'motion') {
    mountModulePanel('motion', body, view);
  }
}

function mediaPanelHtml(view) {
  const hasSelection = Boolean(view.selectedMediaId);
  return `<div class="left-actions">
      <button class="button" type="button" data-action="import-media" title="Choose files on this device and upload them to the host">${icon('upload')} Import Media</button>
      <button class="button" type="button" data-action="import-folder" title="Import a folder already on the host">${icon('folder')} Import Folder</button>
    </div>
    <div class="host-paths">Host storage · <button class="button ghost small" type="button" data-action="open-files" data-scope="media">Browse host media</button></div>
    <div class="search-field">${icon('search')}<input id="media-search" type="search" placeholder="Search media" aria-label="Search media" value="${escAttr(view.mediaQuery)}" /></div>
    <div class="list-count" id="media-count">${view.mediaTotal} item${view.mediaTotal === 1 ? '' : 's'}</div>
    <div class="media-scroller" id="media-scroller" style="flex:1;min-height:0"><div class="media-virtual" id="media-virtual" style="height:${view.media.length * 72}px"></div></div>`;
}

function mediaThumbLabel(item) {
  if (mediaSourceKind(item) === 'scene3d') return '3D';
  if (mediaHasVideo(item)) return 'Video';
  if (mediaHasAudio(item)) return 'Audio';
  return 'File';
}
function mediaRowHtml(view, item, index) {
  const selected = view.selectedMediaId === item.id;
  const name = mediaName(item);
  const details = mediaDetails(item);
  return `<div class="media-row ${selected ? 'is-selected' : ''}" role="button" tabindex="0" data-action="media-row" data-media-id="${escAttr(item.id)}" style="top:${index * 72}px" title="${escAttr(name)}${details ? ` — ${escAttr(details)}` : ''}">
    <div class="media-thumb"><img alt="" data-thumb-img="${escAttr(item.id)}" style="display:none" /><span>${esc(mediaThumbLabel(item))}</span></div>
    <div class="media-row-info">
      <div class="media-name">${esc(name)}</div>
      <div class="media-meta">${esc(details)}</div>
    </div>
    <div class="media-row-actions">
      <button class="icon-button" type="button" data-action="media-add" data-media-id="${escAttr(item.id)}" title="Add to timeline" aria-label="Add ${escAttr(name)} to timeline">${icon('plus')}</button>
      <button class="icon-button" type="button" data-action="media-actions" data-media-id="${escAttr(item.id)}" title="Media actions" aria-label="Media actions">${icon('more')}</button>
    </div>
  </div>`;
}

function renderMediaRows(view) {
  const scroller = document.getElementById('media-scroller');
  const virtual = document.getElementById('media-virtual');
  if (!scroller || !virtual) return;
  const rowHeight = 72;
  const top = scroller.scrollTop;
  const height = scroller.clientHeight || 480;
  const start = Math.max(0, Math.floor(top / rowHeight) - 3);
  const end = Math.min(view.media.length, Math.ceil((top + height) / rowHeight) + 3);
  virtual.style.height = `${view.media.length * rowHeight}px`;
  virtual.innerHTML = view.media.slice(start, end).map((item, index) => mediaRowHtml(view, item, start + index)).join('');
  for (const row of virtual.querySelectorAll('.media-row')) {
    const item = view.mediaById.get(row.dataset.mediaId);
    const img = row.querySelector('img[data-thumb-img]');
    if (item && img && (mediaHasVideo(item) || mediaHasAudio(item))) {
      loadThumb(view, item, img);
    }
  }
  if (view.mediaNext != null && end >= view.media.length - 2 && !view.mediaLoading) {
    loadMediaPage(view, true).then(() => {
      const count = document.getElementById('media-count');
      if (count) count.textContent = `${view.mediaTotal} item${view.mediaTotal === 1 ? '' : 's'}`;
      renderMediaRows(view);
    }).catch(() => {});
  }
}

function audioMediaList(view) {
  return view.media.filter((item) => mediaHasAudio(item));
}
function audioPanelHtml(view) {
  const items = audioMediaList(view);
  const rows = items.length
    ? items.map((item) => `<div class="list-row">
        <div class="row-main"><div class="row-title">${esc(mediaName(item))}</div><div class="row-sub">${esc(mediaDetails(item))}</div></div>
        <button class="button small ghost" type="button" data-action="media-add" data-media-id="${escAttr(item.id)}" title="Add to timeline">${icon('plus')}</button>
        <button class="chip ai" type="button" data-action="detect-beats-for" data-media-id="${escAttr(item.id)}" title="Detect beats and add markers">BEATS</button>
      </div>`).join('')
    : '<div class="empty-state">No audio media in this project yet. Import music or a take from the Media tab.</div>';
  return `<div class="panel-section-title">Audio media</div>${rows}
    <div class="panel-section-title">Audio tools</div>
    <p class="panel-help">Beat analysis and audio cleanup run on the host. Select an audio clip to inspect its waveform, gain and beats.</p>
    <div class="left-actions">
      <button class="button" type="button" data-action="audio-cleanup">Clean up audio…</button>
      <button class="button" type="button" data-action="voiceover">Generate voiceover…</button>
    </div>
    <button class="button block" type="button" data-action="detect-beats-selected" title="Detect beats for the selected audio clip">${icon('sparkle')} Detect beats on selected audio</button>`;
}

function textPanelHtml(view) {
  const textClips = [...view.clips.values()].flat().filter((clip) => clip.content?.type === 'text' || clip.content?.type === 'caption');
  const rows = textClips.length
    ? textClips.map((clip) => {
      const found = findClip(view, clip.clip_id);
      return `<div class="list-row">
        <div class="row-main"><div class="row-title">${esc(clipLabel(view, clip))}</div><div class="row-sub">${esc(found ? trackLabel(view, found.trackId) : '')} · ${formatClock(rationalSeconds(clip.timeline_start))} · ${formatDuration(rationalSeconds(clip.timeline_duration))}</div></div>
        <button class="button small ghost" type="button" data-action="clip-select" data-clip-id="${escAttr(clip.clip_id)}">Select</button>
      </div>`;
    }).join('')
    : '<div class="empty-state">No titles or captions yet.</div>';
  return `<div class="left-actions">
      <button class="button primary" type="button" data-action="add-text">${icon('text')} Add text</button>
      <button class="button" type="button" data-action="import-captions">Import captions…</button>
    </div>
    <div class="host-paths">Text is rendered by the host from the project's own text clips. ITEM captions use a caption track.</div>
    <div class="panel-section-title">Titles and captions</div>${rows}`;
}

function scopesPanelHtml(view) {
  return `<div class="panel-section-title">Scopes</div>
    <p class="panel-help">Measured on the frame at the playhead. No pixels leave the host except the preview frame already on screen.</p>
    <canvas class="curve-preview" id="scopes-canvas" width="480" height="180" aria-label="RGB histogram"></canvas>
    <div class="note-box" id="scopes-summary">Waiting for a preview frame…</div>`;
}

function drawScopes(view) {
  const canvas = document.getElementById('scopes-canvas');
  const img = document.getElementById('frame');
  const summary = document.getElementById('scopes-summary');
  if (!canvas || !img || !img.naturalWidth) return;
  try {
    const context = canvas.getContext('2d');
    context.clearRect(0, 0, canvas.width, canvas.height);
    const scratch = document.createElement('canvas');
    scratch.width = 160;
    scratch.height = 90;
    const sctx = scratch.getContext('2d');
    sctx.drawImage(img, 0, 0, scratch.width, scratch.height);
    const data = sctx.getImageData(0, 0, scratch.width, scratch.height).data;
    const hist = [new Array(32).fill(0), new Array(32).fill(0), new Array(32).fill(0)];
    let sum = 0;
    let count = 0;
    for (let i = 0; i < data.length; i += 4) {
      hist[0][data[i] >> 3] += 1;
      hist[1][data[i + 1] >> 3] += 1;
      hist[2][data[i + 2] >> 3] += 1;
      sum += 0.2126 * data[i] + 0.7152 * data[i + 1] + 0.0722 * data[i + 2];
      count += 1;
    }
    const max = Math.max(1, ...hist.flat());
    const colors = ['#e66060', '#47b881', '#3fc7ff'];
    hist.forEach((bucket, channel) => {
      context.beginPath();
      context.strokeStyle = colors[channel];
      context.lineWidth = 1.5;
      bucket.forEach((value, index) => {
        const x = (index / 31) * canvas.width;
        const y = canvas.height - (value / max) * (canvas.height - 12) - 4;
        if (index === 0) context.moveTo(x, y);
        else context.lineTo(x, y);
      });
      context.stroke();
    });
    if (summary) summary.textContent = `Mean level ${(sum / Math.max(1, count)).toFixed(1)} of 255 · 160×90 sample from the host frame`;
  } catch {
    if (summary) summary.textContent = 'The preview frame could not be sampled (cross-origin or unavailable).';
  }
}

function levelsPanelHtml(view) {
  const canvas = canvasOf(view);
  const fps = fpsOf(view);
  const rate = view.settings?.sequence_frame_rate || { numerator: 30, denominator: 1 };
  return `<div class="panel-section-title">Sequence levels</div>
    <p class="panel-help">Output canvas, frame rate and shutter are the sequence's settings; the host renders preview and export with them.</p>
    <div class="field"><span>Frame rate</span><input class="small-input" id="level-fps" type="number" min="1" max="240" step="1" value="${escAttr(Number(rationalSeconds(rate).toFixed(3)))}" /></div>
    <div class="field-row">
      <div class="field"><span>Width</span><input class="small-input" id="level-width" type="number" min="16" max="16384" step="1" value="${escAttr(canvas.width)}" /></div>
      <div class="field"><span>Height</span><input class="small-input" id="level-height" type="number" min="16" max="16384" step="1" value="${escAttr(canvas.height)}" /></div>
    </div>
    <div class="field"><span>Shutter (0–10000 basis points of a frame)</span><input class="small-input" id="level-shutter" type="number" min="0" max="10000" step="1" value="${escAttr(view.settings?.shutter?.fraction_basis_points || 0)}" /></div>
    <button class="button block" type="button" data-action="apply-levels">Apply sequence settings</button>`;
}

async function mountModulePanel(kind, container, view) {
  const name = kind === 'scene3d' ? 'scene3d' : 'motion';
  try {
    if (!state.modules[name]) {
      container.innerHTML = `<div class="panel-help"><div class="spinner" aria-hidden="true"></div> Loading ${esc(name)} tools…</div>`;
      state.modules[name] = await import(`/js/${name}.js?v=${VERSION}`);
    }
    const mod = state.modules[name];
    if (mod.renderPanel) mod.renderPanel(container, ctx, view);
    else container.innerHTML = `<div class="panel-help">${esc(name)} tools are unavailable in this build.</div>`;
  } catch (error) {
    container.innerHTML = `<div class="panel-help">Could not load ${esc(name)} tools: ${esc(error?.message || error)}</div>`;
  }
}

/* ── Right panel: inspector ────────────────────────────────────────────── */

function renderRightPanel(view) {
  const body = document.getElementById('right-body');
  if (!body || !view) return;
  if (state.rightTab === 'assistant') {
    mountAssistant(body, view);
  } else {
    body.innerHTML = inspectorHtml(view);
    drawCurvePreview(view);
  }
}

function inspectorHtml(view) {
  const fps = fpsOf(view);
  const canvas = canvasOf(view);
  const clipCount = [...view.clips.values()].reduce((sum, clips) => sum + clips.length, 0);
  const selected = selectedClip(view);
  let html = `<div class="inspector-section-title">Sequence</div>
    <div class="kv-row"><span class="kv-key">Frame rate</span><span class="kv-val">${esc(frameRateText(view))}</span></div>
    <div class="kv-row"><span class="kv-key">Shutter</span><span class="kv-val">${esc(shutterText(view, fps))}</span></div>
    <div class="kv-row"><span class="kv-key">Canvas</span><span class="kv-val">${canvas.width} × ${canvas.height}</span></div>
    <div class="kv-row"><span class="kv-key">Duration</span><span class="kv-val">${esc(formatDuration(view.duration))}</span></div>
    <div class="kv-row"><span class="kv-key">Timeline</span><span class="kv-val">${view.tracks.length} track${view.tracks.length === 1 ? '' : 's'} · ${clipCount} clip${clipCount === 1 ? '' : 's'}</span></div>
    <div class="inspector-section-title">Project</div>
    <div class="kv-row"><span class="kv-key">Name</span><span class="kv-val">${esc(view.name)} <button class="button small ghost" type="button" data-action="rename-project">Rename</button></span></div>
    <div class="kv-row"><span class="kv-key">Save state</span><span class="kv-val">${view.dirty ? 'Unsaved changes' : 'Saved to disk'}</span></div>
    <div class="kv-row"><span class="kv-key">Host path</span><span class="kv-val">${esc(view.path || '—')}</span></div>
    <div class="kv-row"><span class="kv-key">Revision</span><span class="kv-val">${esc(String(view.revision))}</span></div>`;

  if (selected) {
    const { clip, trackId, track } = selected;
    const content = clip.content || {};
    const visual = clip.settings?.kind === 'visual' ? clip.settings.value : null;
    const audio = clip.settings?.kind === 'audio' ? clip.settings.value : (visual?.audio || null);
    const start = rationalSeconds(clip.timeline_start);
    const duration = rationalSeconds(clip.timeline_duration);
    const kind = track?.kind || 'video';
    html += `<div class="inspector-section-title">Clip</div>
      <div class="kv-row"><span class="kv-key">Name</span><span class="kv-val">${esc(clipLabel(view, clip))}</span></div>
      <div class="kv-row"><span class="kv-key">Track</span><span class="kv-val">${esc(trackLabel(view, trackId))} <span class="hint">${esc(kind)}</span></span></div>
      <div class="kv-row"><span class="kv-key">Start</span><span class="kv-val">${formatTimecode(start, fps)}</span></div>
      <div class="kv-row"><span class="kv-key">Duration</span><span class="kv-val">${formatDuration(duration)}</span></div>`;
    if (content.type === 'text' || content.type === 'caption') {
      html += `<div class="field"><span>Text</span><textarea id="text-content" rows="2" data-clip-text="${escAttr(clip.clip_id)}" placeholder="Caption text">${esc(content.text || '')}</textarea></div>
        <button class="button small" type="button" data-action="apply-clip-text" data-clip-id="${escAttr(clip.clip_id)}">Apply text</button>`;
    }
    if (visual) {
      html += `<div class="inspector-section-title">Transform</div>
        <div class="field-row three">
          <div class="field"><span>Opacity %</span><input class="small-input" type="number" min="0" max="100" step="1" data-clip-field="opacity" value="${Math.round((visual.opacity?.basis_points ?? 10000) / 100)}" /></div>
          <div class="field"><span>Scale X %</span><input class="small-input" type="number" min="1" max="1000" step="1" data-clip-field="scale_x" value="${Math.round((visual.transform?.scale_x_milli ?? 1000) / 10)}" /></div>
          <div class="field"><span>Scale Y %</span><input class="small-input" type="number" min="1" max="1000" step="1" data-clip-field="scale_y" value="${Math.round((visual.transform?.scale_y_milli ?? 1000) / 10)}" /></div>
        </div>
        <div class="field-row three">
          <div class="field"><span>X (‰)</span><input class="small-input" type="number" step="1" data-clip-field="x" value="${visual.transform?.x_milli_canvas ?? 0}" /></div>
          <div class="field"><span>Y (‰)</span><input class="small-input" type="number" step="1" data-clip-field="y" value="${visual.transform?.y_milli_canvas ?? 0}" /></div>
          <div class="field"><span>Rotation °</span><input class="small-input" type="number" step="0.1" data-clip-field="rotation" value="${(visual.transform?.rotation_milli_degrees ?? 0) / 1000}" /></div>
        </div>`;
      html += `<div class="inspector-section-title">Matting &amp; composite</div>
        <div class="toggle-row"><span>Background removal</span><button class="switch ${visual.background_removal ? 'is-on' : ''}" type="button" role="switch" aria-checked="${Boolean(visual.background_removal)}" aria-label="Background removal" data-action="toggle-bg-removal"></button></div>`;
      if (visual.background_removal) {
        const removal = visual.background_removal;
        html += `<div class="field-row">
          <div class="field"><span>Model</span><select class="small-input" data-clip-bg="model_id"><option value="u2netp" ${removal.model_id === 'u2netp' ? 'selected' : ''}>u2netp</option><option value="isnet-general" ${removal.model_id === 'isnet-general' ? 'selected' : ''}>isnet-general</option><option value="chroma" ${removal.model_id === 'chroma' ? 'selected' : ''}>chroma</option></select></div>
          <div class="field"><span>Feather ‰</span><input class="small-input" type="number" min="0" max="1000" step="10" data-clip-bg="feather_basis_points" value="${removal.feather_basis_points ?? 0}" /></div>
        </div>`;
      }
      if (visual.transition_in) {
        html += `<div class="kv-row"><span class="kv-key">Transition in</span><span class="kv-val">${esc(visual.transition_in.kind)} · ${formatDuration(rationalSeconds(visual.transition_in.duration))}</span></div>`;
      }
      if (visual.transition_out) {
        html += `<div class="kv-row"><span class="kv-key">Transition out</span><span class="kv-val">${esc(visual.transition_out.kind)} · ${formatDuration(rationalSeconds(visual.transition_out.duration))}</span></div>`;
      }
      if (visual.effects?.length) {
        html += `<div class="inspector-section-title">Effects</div>${visual.effects.map((effect) => `<div class="marker-row"><span class="marker-diamond"></span><span class="grow">${esc(effect.kind)}</span></div>`).join('')}`;
      }
      const animation = visual.animation || {};
      const channels = ['opacity_basis_points', 'x_milli_canvas', 'y_milli_canvas', 'scale_x_milli', 'scale_y_milli', 'rotation_milli_degrees'];
      if (state.curveChannel === 'opacity_basis_points' || !channels.includes(state.curveChannel)) state.curveChannel = 'x_milli_canvas';
      html += `<div class="inspector-section-title">Animation &amp; curves</div>
        <div class="field"><span>Channel</span><select class="small-input" id="curve-channel">${channels.map((channel) => `<option value="${channel}" ${state.curveChannel === channel ? 'selected' : ''}>${esc(channel.replace(/_/g, ' '))}</option>`).join('')}</select></div>
        <canvas class="curve-preview" id="curve-preview" width="460" height="150" aria-label="Curve preview"></canvas>
        <div class="chip-row" style="margin-top:8px">
          <button class="button small" type="button" data-action="add-keyframe" data-channel="${state.curveChannel}">Add at playhead</button>
          <button class="button small ghost" type="button" data-action="remove-keyframe" data-channel="${state.curveChannel}">Remove at playhead</button>
        </div>
        <div id="keyframe-list">${keyframeListHtml(clip, animation[state.curveChannel]?.keyframes || [], state.curveChannel, start, fps)}</div>`;
    }
    if (audio) {
      html += `<div class="inspector-section-title">Audio</div>
        <div class="field-row three">
          <div class="field"><span>Gain dB</span><input class="small-input" type="number" min="-60" max="24" step="0.5" data-clip-audio="gain_millidecibels" value="${(audio.gain_millidecibels ?? 0) / 1000}" /></div>
          <div class="field"><span>Pan</span><input class="small-input" type="number" min="-100" max="100" step="1" data-clip-audio="pan_basis_points" value="${Math.round((audio.pan_basis_points ?? 0) / 100)}" /></div>
          <div class="field"><span>Noise dB</span><input class="small-input" type="number" min="0" max="60" step="1" data-clip-audio="noise_reduction_decibels" value="${audio.noise_reduction_decibels ?? 0}" /></div>
        </div>
        <div class="chip-row">
          <button class="button small" type="button" data-action="detect-beats-selected">Detect beats</button>
          <button class="button small ghost" type="button" data-action="beat-snap-clips">Snap clips to beats</button>
        </div>`;
    }
    if (content.type === 'media' && mediaSourceKind(lookupMedia(view, content.media_id) || {}) === 'scene3d') {
      html += `<div class="inspector-section-title">3D scene</div><div class="object-card" id="inspector-scene3d"></div>`;
    }
  } else {
    html += `<p class="inspector-note">Select a clip on the timeline to edit its settings. These sequence facts stay visible until you do.</p>`;
  }
  const markers = view.markers || [];
  html += `<div class="inspector-section-title">Markers <button class="button small ghost" type="button" data-action="add-marker">+ Add</button></div>
    <div id="marker-list">${markers.length ? markers.map((marker) => `<div class="marker-row">
      <span class="marker-diamond"></span>
      <button class="button small ghost grow" type="button" style="justify-content:flex-start" data-action="seek-marker" data-time="${rationalSeconds(marker.timeline_time)}">${esc(marker.label || 'Marker')}</button>
      <span class="time">${esc(formatTimecode(rationalSeconds(marker.timeline_time), fps))}</span>
      <button class="icon-button" type="button" data-action="delete-marker" data-marker-id="${escAttr(marker.marker_id)}" title="Delete marker" aria-label="Delete marker">${icon('close')}</button>
    </div>`).join('') : '<div class="empty-state">No markers. Detected beats and downbeats land here.</div>'}</div>`;
  html += `<div class="inspector-section-title">Sequences</div>
    ${view.sequences.length ? view.sequences.map((sequence) => `<div class="marker-row"><span class="grow">${esc(sequence.name)} · ${sequence.clips} clip(s)</span></div>`).join('') : '<div class="empty-state">No nested sequences yet.</div>'}
    <button class="button small ghost" type="button" data-action="new-sequence">+ New sequence…</button>`;
  return html;
}

function keyframeListHtml(clip, keyframes, channel, start, fps) {
  if (!keyframes.length) return '<div class="empty-state">No keyframes on this channel.</div>';
  const easing = ['linear', 'ease_in', 'ease_out', 'ease_in_out', 'ease_out_back', 'ease_out_bounce', 'constant'];
  return keyframes.map((frame, index) => {
    const at = start + rationalSeconds(frame.at);
    return `<div class="marker-row" data-kf-row="${index}">
      <span class="marker-diamond"></span>
      <span class="time">${formatClock(at)}</span>
      <input class="small-input" style="width:76px" type="number" step="1" data-kf-field="value" data-kf-index="${index}" data-kf-clip="${escAttr(clip.clip_id)}" data-kf-channel="${channel}" value="${frame.value}" />
      <select class="small-input" data-kf-field="easing" data-kf-index="${index}" data-kf-clip="${escAttr(clip.clip_id)}" data-kf-channel="${channel}">
        ${easing.map((name) => `<option value="${name}" ${(frame.easing || 'linear') === name ? 'selected' : ''}>${name}</option>`).join('')}
      </select>
      <button class="icon-button" type="button" data-action="delete-keyframe" data-channel="${channel}" data-index="${index}">${icon('close')}</button>
    </div>`;
  }).join('');
}

function easingValue(kind, t) {
  switch (kind) {
    case 'ease_in': return t * t;
    case 'ease_out': return 1 - (1 - t) * (1 - t);
    case 'ease_in_out': return t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2;
    case 'ease_out_back': {
      const c1 = 1.70158;
      const c3 = c1 + 1;
      return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
    }
    case 'ease_out_bounce': {
      const n1 = 7.5625;
      const d1 = 2.75;
      if (t < 1 / d1) return n1 * t * t;
      if (t < 2 / d1) return n1 * (t -= 1.5 / d1) * t + 0.75;
      if (t < 2.5 / d1) return n1 * (t -= 2.25 / d1) * t + 0.9375;
      return n1 * (t -= 2.625 / d1) * t + 0.984375;
    }
    case 'constant': return 0;
    default: return t;
  }
}

function drawCurvePreview(view) {
  const canvas = document.getElementById('curve-preview');
  if (!canvas) return;
  const selected = selectedClip(view);
  if (!selected) return;
  const clip = selected.clip;
  const visual = clip.settings?.kind === 'visual' ? clip.settings.value : null;
  const track = visual?.animation?.[state.curveChannel]?.keyframes || [];
  const context = canvas.getContext('2d');
  context.clearRect(0, 0, canvas.width, canvas.height);
  context.strokeStyle = '#2a2a2d';
  context.lineWidth = 1;
  for (let i = 0; i <= 4; i += 1) {
    const y = (canvas.height / 4) * i;
    context.beginPath();
    context.moveTo(0, y);
    context.lineTo(canvas.width, y);
    context.stroke();
  }
  if (track.length === 0) {
    context.fillStyle = '#8a8a90';
    context.font = '12px sans-serif';
    context.fillText('Add a keyframe at the playhead to shape this channel.', 12, 24);
    return;
  }
  const duration = Math.max(0.001, rationalSeconds(clip.timeline_duration));
  const values = track.map((frame) => frame.value);
  const min = Math.min(...values);
  const max = Math.max(...values);
  const span = Math.max(1, max - min);
  const toX = (time) => (time / duration) * (canvas.width - 16) + 8;
  const toY = (value) => canvas.height - 18 - ((value - min) / span) * (canvas.height - 36);
  context.strokeStyle = '#3fc7ff';
  context.lineWidth = 2;
  context.beginPath();
  const points = track.map((frame) => ({ time: rationalSeconds(frame.at), value: frame.value, easing: frame.easing || 'linear' }));
  points.forEach((point, index) => {
    if (index === 0) context.moveTo(toX(point.time), toY(point.value));
    const next = points[index + 1];
    if (!next) return;
    for (let step = 1; step <= 12; step += 1) {
      const t = step / 12;
      const k = easingValue(point.easing, t);
      const time = point.time + (next.time - point.time) * t;
      const value = point.value + (next.value - point.value) * k;
      context.lineTo(toX(time), toY(value));
    }
  });
  context.stroke();
  context.fillStyle = '#f5f5f5';
  for (const point of points) {
    context.beginPath();
    context.arc(toX(point.time), toY(point.value), 3, 0, Math.PI * 2);
    context.fill();
  }
}

/* ── Timeline ──────────────────────────────────────────────────────────── */

function renderTimeline(view) {
  const inner = document.getElementById('timeline-inner');
  if (!inner) return;
  const labels = view.trackLabels;
  const rows = view.tracks.map((track) => {
    const stateObj = trackStateOf(view, track);
    const label = labels.get(track.track_id) || '—';
    const clips = view.clips.get(track.track_id) || [];
    const controls = [
      ['visible', 'visible', stateObj.visible === false ? 'eyeOff' : 'eye', 'Toggle visibility', !stateObj.visible],
      ['muted', 'muted', stateObj.muted ? 'mute' : 'volume', 'Toggle mute', stateObj.muted],
      ['solo', 'solo', 'solo', 'Toggle solo', stateObj.solo],
      ['locked', 'locked', stateObj.locked ? 'lock' : 'unlock', 'Toggle lock', stateObj.locked],
    ];
    return `<div class="track-row" data-track-id="${escAttr(track.track_id)}" data-kind="${escAttr(track.kind)}">
      <div class="track-head">
        <div class="track-title"><span class="track-label">${esc(label)}</span><span class="track-meta">${esc(track.kind)} · ${clips.length} clip${clips.length === 1 ? '' : 's'}</span></div>
        <div class="track-controls">
          ${controls.map(([key, , iconName, title, off]) => `<button type="button" class="${off ? 'is-off' : ''}" data-action="track-toggle" data-track-id="${escAttr(track.track_id)}" data-state-key="${key}" title="${title}" aria-label="${title} ${esc(label)}" aria-pressed="${!off}">${icon(iconName)}</button>`).join('')}
        </div>
      </div>
      <div class="track-lane" data-track-id="${escAttr(track.track_id)}"></div>
    </div>`;
  }).join('');
  const empty = `<div class="timeline-empty">This sequence has no tracks. <button class="button small" type="button" data-action="add-track" data-kind="video">Add a video track</button> <button class="button small ghost" type="button" data-action="add-track" data-kind="audio">Add an audio track</button></div>`;
  inner.innerHTML = `<div class="timeline-ruler" id="timeline-ruler"></div>${view.tracks.length ? rows : empty}<div class="playhead" id="timeline-playhead"></div>`;
  layoutTimeline(view);
}

function layoutTimeline(view) {
  const inner = document.getElementById('timeline-inner');
  const scroller = document.getElementById('timeline-scroll');
  if (!inner || !scroller) return;
  const headWidth = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--head-w')) || 168;
  const available = Math.max(300, (scroller.clientWidth || 800) - headWidth);
  const laneW = Math.max(280, Math.round(available * view.zoom));
  const span = Math.max(view.duration, 1);
  state.timelineLayout = { headW: headWidth, laneW, span };
  inner.style.width = `${headWidth + laneW}px`;
  const ruler = document.getElementById('timeline-ruler');
  if (ruler) {
    ruler.style.width = `${laneW}px`;
    const steps = Math.max(4, Math.floor(laneW / 90));
    const rawStep = span / steps;
    const candidates = [1 / 30, 1 / 15, 0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300];
    const step = candidates.find((value) => value >= rawStep) || 300;
    let ticks = '';
    if (step < 1) {
      for (let t = 0; t <= span + step * 0.5; t += step) {
        if (t > span + 0.0001) break;
        ticks += `<span class="ruler-tick" style="left:${(t / span) * laneW}px">${formatTimecode(t, fpsOf(view))}</span>`;
      }
    } else {
      for (let t = 0; t <= span + step * 0.5; t += step) {
        if (t > span + 0.0001) break;
        ticks += `<span class="ruler-tick" style="left:${(t / span) * laneW}px">${formatClock(t)}</span>`;
      }
    }
    ruler.innerHTML = ticks;
  }
  for (const lane of inner.querySelectorAll('.track-lane')) {
    lane.style.width = `${laneW}px`;
    const trackId = lane.dataset.trackId;
    const clips = view.clips.get(trackId) || [];
    const track = findTrack(view, trackId);
    const kind = track?.kind || 'video';
    lane.innerHTML = clips.map((clip) => {
      const left = (rationalSeconds(clip.timeline_start) / span) * laneW;
      const width = Math.max((rationalSeconds(clip.timeline_duration) / span) * laneW, 8);
      const selected = clip.clip_id === view.selectedClipId;
      const kindClass = kind === 'audio' ? 'kind-audio' : (kind === 'text' ? 'kind-text' : (kind === 'caption' ? 'kind-caption' : ''));
      return `<div class="tl-clip ${selected ? 'is-selected' : ''} ${kindClass}" data-action="clip-select" data-clip-id="${escAttr(clip.clip_id)}" data-track-id="${escAttr(trackId)}" style="left:${left}px;width:${width}px" title="${escAttr(clipLabel(view, clip))}">
        <span class="clip-label">${esc(clipLabel(view, clip))}</span>
        <span class="trim-handle start" data-trim="start" data-clip-id="${escAttr(clip.clip_id)}" data-track-id="${escAttr(trackId)}"></span>
        <span class="trim-handle end" data-trim="end" data-clip-id="${escAttr(clip.clip_id)}" data-track-id="${escAttr(trackId)}"></span>
      </div>`;
    }).join('');
  }
  const markers = [...(view.markers || [])].sort((a, b) => rationalSeconds(a.timeline_time) - rationalSeconds(b.timeline_time));
  let lastLabelEnd = -Infinity;
  const overlayMarkers = markers.map((marker) => {
    const time = rationalSeconds(marker.timeline_time);
    const left = headWidth + (time / span) * laneW;
    const label = marker.label || 'Marker';
    // A beat-detected project can carry hundreds of markers; drawing every
    // label paints a wall of text over the clips. Keep a label only where the
    // whole word cannot touch the previous one, measured at the 9 px ruler size.
    const labelWidth = Math.min(180, Math.max(28, label.length * 4.8));
    const labelLeft = Math.min(Math.max(left, headWidth + labelWidth / 2), headWidth + laneW - labelWidth / 2);
    const showLabel = labelLeft - labelWidth / 2 >= lastLabelEnd + 6;
    if (showLabel) lastLabelEnd = labelLeft + labelWidth / 2;
    const downbeat = /downbeat/i.test(label);
    return `${showLabel ? `<span class="tl-marker-label" style="left:${labelLeft}px">${esc(label)}</span>` : ''}<span class="tl-marker ${downbeat ? 'is-downbeat' : ''}" data-action="seek-marker" data-time="${time}" style="left:${left}px" title="${escAttr(label)}"></span>`;
  }).join('');
  document.getElementById('timeline-markers')?.remove();
  if (overlayMarkers) {
    const holder = document.createElement('div');
    holder.id = 'timeline-markers';
    holder.innerHTML = overlayMarkers;
    inner.append(holder);
  }
  const playhead = document.getElementById('timeline-playhead');
  if (playhead) playhead.style.left = `${headWidth + (view.playhead / span) * laneW}px`;
}

/* ── Overlay: menus, modal, command palette ────────────────────────────── */

function renderOverlay() {
  if (!overlayRoot._slots) {
    overlayRoot.innerHTML = '<div id="ov-menu"></div><div id="ov-palette"></div><div id="ov-modal"></div>';
    overlayRoot._slots = {
      menu: overlayRoot.querySelector('#ov-menu'),
      palette: overlayRoot.querySelector('#ov-palette'),
      modal: overlayRoot.querySelector('#ov-modal'),
    };
    overlayRoot._renderedModal = null;
    overlayRoot._paletteOpen = false;
  }
  const slots = overlayRoot._slots;
  slots.menu.innerHTML = state.openMenu ? renderMenuHtml(state.openMenu) : '';
  if (overlayRoot._renderedModal !== state.modal) {
    overlayRoot._renderedModal = state.modal;
    slots.modal.innerHTML = state.modal ? renderModalHtml(state.modal) : '';
    if (state.modal?.onMount) {
      const node = slots.modal.querySelector('.modal-card');
      if (node) state.modal.onMount(node);
    }
  }
  if (state.palette.open) {
    if (!overlayRoot._paletteOpen) {
      overlayRoot._paletteOpen = true;
      slots.palette.innerHTML = renderPaletteHtml();
      const input = slots.palette.querySelector('#palette-input');
      if (input) {
        input.focus();
        input.setSelectionRange(input.value.length, input.value.length);
      }
    } else {
      const list = slots.palette.querySelector('#palette-list');
      if (list) list.innerHTML = paletteRowsHtml(paletteFilteredItems());
    }
  } else if (overlayRoot._paletteOpen) {
    overlayRoot._paletteOpen = false;
    slots.palette.innerHTML = '';
  }
}

function renderMenuHtml(menu) {
  const items = menuItems(menu);
  const anchor = document.querySelector(`[data-menu="${menu}"]`);
  let left = 10;
  let top = 40;
  if (anchor) {
    const rect = anchor.getBoundingClientRect();
    left = rect.left;
    top = rect.bottom + 4;
  }
  return `<div class="menu-popover" role="menu" data-menu-popover="${menu}" style="left:${left}px;top:${top}px">
    ${items.map((item) => {
      if (item === '-') return '<div class="menu-sep"></div>';
      return `<button class="menu-item" type="button" role="menuitem" data-action="${escAttr(item.action)}" ${item.attrs || ''}><span class="menu-icon">${item.icon ? icon(item.icon) : ''}</span><span>${esc(item.label)}</span>${item.shortcut ? `<span class="shortcut">${esc(item.shortcut)}</span>` : ''}</button>`;
    }).join('')}
  </div>`;
}

function menuItems(menu) {
  const view = activeView();
  if (menu === 'file') {
    return [
      { label: 'New Project…', shortcut: 'Ctrl+N', action: 'new-project', icon: 'plus' },
      { label: 'Open Project…', shortcut: 'Ctrl+O', action: 'open-project', icon: 'folder' },
      '-',
      { label: 'Save', shortcut: 'Ctrl+S', action: 'save', icon: 'save' },
      { label: 'Save As…', shortcut: 'Ctrl+Shift+S', action: 'save-as' },
      '-',
      { label: 'Import Media…', shortcut: 'Ctrl+I', action: 'import-media', icon: 'upload' },
      { label: 'Import Folder…', shortcut: 'Ctrl+Shift+I', action: 'import-folder', icon: 'folder' },
      { label: 'Import Timeline from OTIO…', action: 'import-otio' },
      { label: 'Export Video…', shortcut: 'Ctrl+E', action: 'open-export', icon: 'export' },
      { label: 'Export Timeline as OTIO…', action: 'export-otio' },
      '-',
      { label: 'Browse Host & Device Files…', action: 'open-files', icon: 'host' },
      { label: 'Close Project', action: 'close-project', icon: 'close', disabled: !view },
    ];
  }
  if (menu === 'edit') {
    return [
      { label: 'Undo', shortcut: 'Ctrl+Z', action: 'undo', icon: 'undo' },
      { label: 'Redo', shortcut: 'Ctrl+Shift+Z', action: 'redo', icon: 'redo' },
      '-',
      { label: 'Split at Playhead', shortcut: 'Ctrl+B', action: 'split-at-playhead', icon: 'scissors' },
      { label: 'Delete Clip', shortcut: 'Del', action: 'delete-clip', icon: 'remove' },
      { label: 'Ripple Delete Clip', shortcut: 'Shift+Del', action: 'ripple-delete' },
      '-',
      { label: 'Add Marker', action: 'add-marker' },
      { label: 'Rename Project…', action: 'rename-project' },
      '-',
      { label: 'Select Next Clip', action: 'select-next-clip' },
      { label: 'Select Previous Clip', action: 'select-prev-clip' },
    ];
  }
  if (menu === 'view') {
    return [
      ...TOOLS.map((tool) => ({ label: tool.label, icon: tool.icon, action: 'tool', attrs: `data-tool="${tool.id}"` })),
      '-',
      { label: 'Inspector', action: 'right-tab', attrs: 'data-tab="inspector"' },
      { label: 'Assistant', action: 'right-tab', attrs: 'data-tab="assistant"' },
      '-',
      { label: state.lowData ? 'Turn Low-data Mode Off' : 'Turn Low-data Mode On', action: 'toggle-low-data' },
      { label: 'Home', action: 'open-home', icon: 'home' },
      { label: 'Files & Devices…', action: 'open-files', icon: 'device' },
      { label: 'Settings…', action: 'open-settings', icon: 'settings' },
    ];
  }
  if (menu === 'workspace') {
    return [
      { label: 'Home', action: 'open-home', icon: 'home' },
      { label: 'Projects', action: 'open-projects', icon: 'folder' },
      { label: 'Files & devices…', action: 'open-files', icon: 'device' },
      '-',
      { label: 'Settings…', action: 'open-settings', icon: 'settings' },
      '-',
      { label: 'New project…', action: 'new-project', icon: 'plus' },
      { label: 'Open project…', action: 'open-project', icon: 'folder' },
    ];
  }
  if (menu === 'project') {
    return [
      { label: 'Rename project…', action: 'rename-project', icon: 'text' },
      { label: 'Save now', shortcut: 'Ctrl+S', action: 'save', icon: 'save' },
      { label: 'Save as…', shortcut: 'Ctrl+Shift+S', action: 'save-as' },
      '-',
      { label: 'Undo', shortcut: 'Ctrl+Z', action: 'undo', icon: 'undo' },
      { label: 'Redo', shortcut: 'Ctrl+Shift+Z', action: 'redo', icon: 'redo' },
      '-',
      { label: 'New project…', shortcut: 'Ctrl+N', action: 'new-project', icon: 'plus' },
      { label: 'Open project…', shortcut: 'Ctrl+O', action: 'open-project', icon: 'folder' },
      '-',
      { label: 'Close project', action: 'close-project', icon: 'close' },
      '-',
      { label: 'Home', action: 'open-home', icon: 'home' },
      { label: 'Files & devices…', action: 'open-files', icon: 'device' },
      { label: 'Settings…', action: 'open-settings', icon: 'settings' },
      { label: 'About OR', action: 'about' },
    ];
  }
  return [
    { label: 'About OR', action: 'about' },
    { label: 'Home', action: 'open-home', icon: 'home' },
    { label: 'Host Storage & Files…', action: 'open-files', icon: 'host' },
    { label: 'Settings…', action: 'open-settings', icon: 'settings' },
    '-',
    { label: 'Reload workspace', action: 'reconnect', icon: 'refresh' },
  ];
}

function renderModalHtml(modal) {
  return `<div class="modal-backdrop" data-action="modal-backdrop">
    <div class="modal-card ${modal.size || ''}" role="dialog" aria-modal="true" aria-label="${escAttr(modal.title)}">
      <div class="modal-head"><h2>${esc(modal.title)}</h2><button class="icon-button" type="button" data-action="close-modal" aria-label="Close">${icon('close')}</button></div>
      <div class="modal-body">${modal.html || ''}</div>
      ${modal.foot ? `<div class="modal-foot">${modal.foot}</div>` : ''}
    </div>
  </div>`;
}

function showModal(modal) {
  state.modal = modal;
  renderOverlay();
}
function closeModal() {
  state.modal = null;
  renderOverlay();
}
function showConfirm({ title, body, confirmLabel = 'Confirm', cancelLabel = 'Cancel', danger = false, onConfirm }) {
  showModal({
    title,
    html: body,
    foot: `<button class="button ghost" type="button" data-action="confirm-cancel">${esc(cancelLabel)}</button><button class="button ${danger ? 'danger' : 'primary'}" type="button" data-action="confirm-ok">${esc(confirmLabel)}</button>`,
    onAction: (action) => {
      if (action === 'confirm-ok') {
        closeModal();
        onConfirm?.();
      } else if (action === 'confirm-cancel') {
        closeModal();
      }
    },
  });
}

function paletteFilteredItems() {
  if (!state.palette.query) return paletteItems();
  const q = state.palette.query.toLowerCase();
  return paletteItems().filter((item) => item.label.toLowerCase().includes(q) || item.sub?.toLowerCase().includes(q));
}
function paletteRowsHtml(items) {
  const clamped = items.length ? Math.min(Math.max(0, state.palette.index), items.length - 1) : 0;
  state.palette.index = clamped;
  return items.length
    ? items.map((item, index) => `<button class="command-row ${index === clamped ? 'is-active' : ''}" type="button" data-action="palette-run" data-index="${index}">
        <span class="menu-icon">${item.icon ? icon(item.icon) : ''}</span>
        <span><span>${esc(item.label)}</span>${item.sub ? `<span class="sub">${esc(item.sub)}</span>` : ''}</span>
        ${item.shortcut ? `<span class="shortcut">${esc(item.shortcut)}</span>` : ''}
      </button>`).join('')
    : '<div class="empty-state">No matching command.</div>';
}
function renderPaletteHtml() {
  const items = paletteFilteredItems();
  return `<div class="modal-backdrop" data-action="palette-backdrop">
    <div class="command-card" role="dialog" aria-modal="true" aria-label="Command palette">
      <div class="command-input-wrap"><input id="palette-input" type="search" autocomplete="off" placeholder="Search commands…" value="${escAttr(state.palette.query)}" aria-label="Search commands" /></div>
      <div class="command-list" id="palette-list">${paletteRowsHtml(items)}</div>
    </div>
  </div>`;
}

function paletteItems() {
  const view = activeView();
  const list = [
    { label: 'New Project…', sub: 'Create a project in host storage', icon: 'plus', run: () => openNewProjectDialog() },
    { label: 'Open Project…', sub: 'Open a host .orproj file', icon: 'folder', run: () => openOpenProjectDialog() },
    { label: 'Browse Host & Device Files…', sub: 'Upload to host, download to this device', icon: 'host', run: () => goFiles('projects') },
    { label: 'Open Settings', icon: 'settings', run: () => goPage('settings') },
    { label: 'Save Project', shortcut: 'Ctrl+S', icon: 'save', run: () => saveActive() },
    { label: 'Undo', shortcut: 'Ctrl+Z', icon: 'undo', run: () => runEdit('history.undo') },
    { label: 'Redo', shortcut: 'Ctrl+Shift+Z', icon: 'redo', run: () => runEdit('history.redo') },
  ];
  if (view) {
    list.push(
      { label: 'Split at playhead', shortcut: 'Ctrl+B', icon: 'scissors', run: () => splitAtPlayhead() },
      { label: 'Delete selected clip', shortcut: 'Del', icon: 'remove', run: () => deleteSelectedClip() },
      { label: 'Ripple delete selected clip', icon: 'remove', run: () => rippleDeleteSelected() },
      { label: 'Add marker at playhead', icon: 'plus', run: () => addMarkerAtPlayhead() },
      { label: 'Select Next Clip', icon: 'chevron', run: () => selectAdjacentClip(1) },
      { label: 'Select Previous Clip', icon: 'back', run: () => selectAdjacentClip(-1) },
      { label: 'Add video track', icon: 'media', run: () => addTrack('video') },
      { label: 'Add audio track', icon: 'audio', run: () => addTrack('audio') },
      { label: 'Add text track', icon: 'text', run: () => addTrack('text') },
      { label: 'Add a title at playhead', icon: 'text', run: () => addTextAtPlayhead('Title', 3) },
      { label: 'Detect beats on selected audio', icon: 'sparkle', run: () => detectBeatsSelected() },
      { label: 'Export Video…', shortcut: 'Ctrl+E', icon: 'export', run: () => openExportDialog() },
      { label: 'Save As…', icon: 'save', run: () => openSaveAsDialog() },
      { label: 'Close Project', icon: 'close', run: () => closeProject(view) },
    );
    for (const tool of TOOLS) {
      list.push({ label: `Open ${tool.label}`, icon: tool.icon, run: () => { state.tool = tool.id; state.mobileLeftOpen = true; renderRoot(); } });
    }
    list.push({
      label: state.lowData ? 'Turn Low-data Mode Off' : 'Turn Low-data Mode On',
      icon: 'wifiOff',
      run: () => toggleLowData(),
    });
  }
  return list;
}

/* ── Dialogs ───────────────────────────────────────────────────────────── */

function openNewProjectDialog() {
  showModal({
    title: 'New Project',
    html: `<div class="modal-kicker">Host storage</div>
      <p>The project file is created on the machine running OR Core.</p>
      <div class="field"><span>Name</span><input id="dialog-project-name" type="text" placeholder="Untitled project" autocomplete="off" /></div>
      <div class="field"><span>Host path</span><input id="dialog-project-path" type="text" placeholder="Suggested automatically" autocomplete="off" /></div>
      <div class="note-box">Projects live in host storage. Use Files &amp; Devices to upload a .orproj from this device instead.</div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button" type="button" data-action="new-project-suggest">Suggest path</button><button class="button primary" type="button" data-action="new-project-create">Create</button>`,
    onMount: (node) => {
      const name = node.querySelector('#dialog-project-name');
      if (name) name.focus();
    },
    onAction: async (action, el, node) => {
      if (action === 'new-project-suggest') {
        const name = node.querySelector('#dialog-project-name')?.value.trim() || 'Project';
        try {
          const answer = await get(`/api/projects/suggested-path?name=${encodeURIComponent(name)}`);
          const pathInput = node.querySelector('#dialog-project-path');
          if (pathInput) pathInput.value = answer.path || '';
        } catch (error) {
          await reportError(error);
        }
      } else if (action === 'new-project-create') {
        const name = node.querySelector('#dialog-project-name')?.value.trim() || 'Project';
        let path = node.querySelector('#dialog-project-path')?.value.trim() || '';
        if (!path) {
          try {
            const answer = await get(`/api/projects/suggested-path?name=${encodeURIComponent(name)}`);
            path = answer.path || '';
          } catch (error) {
            await reportError(error);
            return;
          }
        }
        closeModal();
        await createProject(name, path);
      }
    },
  });
}

function openOpenProjectDialog() {
  const recent = state.recent || [];
  showModal({
    title: 'Open Project',
    size: 'wide',
    html: `<div class="modal-kicker">Host storage</div>
      <p>Select a project file on the host, or choose a recent project.</p>
      <div class="field"><span>Host path</span><input id="dialog-open-path" type="text" placeholder="/path/to/project.orproj" autocomplete="off" /></div>
      <button class="button small" type="button" data-action="browse-host-projects">Browse host projects…</button>
      <div class="modal-kicker">Recent projects</div>
      <div class="option-list">${recent.slice(0, 12).map((row) => `<button class="option-row" type="button" data-action="open-recent-dialog" data-path="${escAttr(row.path)}"><span class="option-radio"></span><span><span class="option-title">${esc(row.name)}</span><span class="option-detail">${esc(row.path)}</span></span></button>`).join('') || '<div class="empty-card">No recent projects.</div>'}</div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button primary" type="button" data-action="open-path-confirm">Open</button>`,
    onAction: async (action, el, node) => {
      if (action === 'open-path-confirm') {
        const path = node.querySelector('#dialog-open-path')?.value.trim();
        if (!path) return;
        closeModal();
        await openProject(path);
      } else if (action === 'open-recent-dialog') {
        const path = el.dataset.path;
        closeModal();
        await openProject(path);
      } else if (action === 'browse-host-projects') {
        closeModal();
        goFiles('projects');
      }
    },
  });
}

function openSaveAsDialog() {
  const view = activeView();
  if (!view) return;
  const suggested = view.path || '';
  showModal({
    title: 'Save a Copy',
    html: `<p>Copies this project to another path on the host and opens the copy. The original stays untouched.</p>
      <div class="field"><span>Host path</span><input id="dialog-saveas-path" type="text" value="${escAttr(suggested)}" autocomplete="off" /></div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button primary" type="button" data-action="save-as-confirm">Save copy</button>`,
    onMount: (node) => node.querySelector('#dialog-saveas-path')?.focus(),
    onAction: async (action, el, node) => {
      if (action !== 'save-as-confirm') return;
      const path = node.querySelector('#dialog-saveas-path')?.value.trim();
      if (!path) return;
      try {
        await post('/api/projects/save-as', { path });
        closeModal();
        await refreshWorkspace({ reloadActive: true });
        toast('Saved a copy on the host.', 'success');
      } catch (error) {
        await reportError(error);
      }
    },
  });
}

function openRenameDialog() {
  const view = activeView();
  if (!view) return;
  showModal({
    title: 'Rename Project',
    html: `<div class="field"><span>Project name</span><input id="dialog-rename" type="text" value="${escAttr(view.name)}" autocomplete="off" /></div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button primary" type="button" data-action="rename-confirm">Rename</button>`,
    onMount: (node) => node.querySelector('#dialog-rename')?.focus(),
    onAction: async (action, el, node) => {
      if (action !== 'rename-confirm') return;
      const name = node.querySelector('#dialog-rename')?.value.trim();
      if (!name) return;
      closeModal();
      try {
        const result = await command('project.rename', { name });
        view.name = name;
        if (result?.changed) view.dirty = true;
        renderRoot();
      } catch (error) {
        await reportError(error);
      }
    },
  });
}

function openAddTrackDialog() {
  showModal({
    title: 'Add Track',
    html: `<div class="option-list">
      ${['video', 'audio', 'text', 'caption'].map((kind) => `<button class="option-row" type="button" data-action="add-track-pick" data-kind="${kind}"><span class="option-radio"></span><span><span class="option-title">${kind === 'video' ? 'Video track' : kind === 'audio' ? 'Audio track' : kind === 'text' ? 'Text track' : 'Caption track'}</span><span class="option-detail">Added at the end of the timeline</span></span></button>`).join('')}
    </div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button>`,
    onAction: async (action, el) => {
      if (action === 'add-track-pick') {
        closeModal();
        await addTrack(el.dataset.kind);
      }
    },
  });
}

function openNewSequenceDialog() {
  showModal({
    title: 'New sequence',
    html: `<p>A nested sequence becomes a compound clip you can place on the root timeline.</p>
      <div class="field"><span>Name</span><input id="dialog-sequence-name" type="text" value="Sequence" autocomplete="off" /></div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button primary" type="button" data-action="new-sequence-confirm">Create</button>`,
    onAction: async (action, el, node) => {
      if (action !== 'new-sequence-confirm') return;
      const name = node.querySelector('#dialog-sequence-name')?.value.trim() || 'Sequence';
      const view = activeView();
      closeModal();
      if (!view) return;
      try {
        await command('timeline.sequences.create', {
          sequence_id: freshId(),
          name,
          frame_rate: view.settings?.sequence_frame_rate || { numerator: 30, denominator: 1 },
          canvas: canvasOf(view),
        });
        await refreshProject(view);
        renderRoot();
      } catch (error) {
        await reportError(error);
      }
    },
  });
}

function openImportOtiDialog() {
  showModal({
    title: 'Import Timeline from OTIO',
    html: `<p>Imports tracks and clips from an OTIO file stored on the host.</p>
      <div class="field"><span>Host path</span><input id="dialog-otio-path" type="text" placeholder="/path/to/timeline.otio" autocomplete="off" /></div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button primary" type="button" data-action="otio-import-confirm">Import</button>`,
    onAction: async (action, el, node) => {
      if (action !== 'otio-import-confirm') return;
      const path = node.querySelector('#dialog-otio-path')?.value.trim();
      if (!path) return;
      closeModal();
      try {
        const answer = await post('/api/otio/import', { path });
        const view = activeView();
        if (view) await refreshProject(view);
        renderRoot();
        toast(answer?.message || 'Timeline imported.', answer?.succeeded === false ? 'error' : 'success');
      } catch (error) {
        await reportError(error);
      }
    },
  });
}

function openExportOtiDialog() {
  showModal({
    title: 'Export Timeline as OTIO',
    html: `<p>The cut is converted on the host and downloaded to this device as OTIO JSON.</p>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button primary" type="button" data-action="otio-export-confirm">Export</button>`,
    onAction: async (action) => {
      if (action !== 'otio-export-confirm') return;
      closeModal();
      try {
        const answer = await post('/api/otio/export', {});
        if (answer?.download_url) downloadToDevice(answer.download_url, answer.name || 'timeline.otio');
        else if (answer?.otio) {
          const blob = new Blob([typeof answer.otio === 'string' ? answer.otio : JSON.stringify(answer.otio)], { type: 'application/json' });
          triggerBlobDownload(blob, answer.name || 'timeline.otio');
        } else if (answer?.json) {
          triggerBlobDownload(new Blob([answer.json], { type: 'application/json' }), 'timeline.otio');
        } else {
          toast(answer?.message || 'The host returned no OTIO download.', 'warn');
        }
      } catch (error) {
        await reportError(error);
      }
    },
  });
}

function openImportCaptionsDialog() {
  let previewCues = null;
  showModal({
    title: 'Import captions',
    html: `<p>Choose an .srt or .vtt file stored on the host. The cues are previewed before they are added as a caption track.</p>
      <div class="field"><span>Host path</span><input id="dialog-captions-path" type="text" placeholder="/path/to/captions.srt" autocomplete="off" /></div>
      <div id="captions-preview"></div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button" type="button" data-action="captions-preview">Preview</button><button class="button primary" type="button" data-action="captions-import">Import</button>`,
    onAction: async (action, el, node) => {
      const path = node.querySelector('#dialog-captions-path')?.value.trim();
      if (!path) {
        toast('Name a host caption file.', 'warn');
        return;
      }
      const runPreview = async () => {
        const answer = await post('/api/captions/preview', { path });
        previewCues = answer?.cues || [];
        const preview = node.querySelector('#captions-preview');
        if (preview) {
          preview.innerHTML = `<div class="note-box"><div class="kv-row"><span class="kv-key">Format</span><span class="kv-val">${esc(answer?.format_name || 'captions')}</span></div><div class="kv-row"><span class="kv-key">Cues</span><span class="kv-val">${esc(String(previewCues.length))}</span></div>${previewCues.slice(0, 8).map((cue) => `<div class="host-paths">${esc(formatClock((cue.start_ms || 0) / 1000))} – ${esc(formatClock((cue.end_ms || 0) / 1000))} · ${esc(cue.text || '')}</div>`).join('')}${previewCues.length > 8 ? `<div class="hint">… and ${previewCues.length - 8} more cue(s)</div>` : ''}</div>`;
        }
        return previewCues;
      };
      if (action === 'captions-preview') {
        try {
          await runPreview();
        } catch (error) {
          await reportError(error);
        }
        return;
      }
      if (action === 'captions-import') {
        try {
          const cues = previewCues || (await runPreview());
          const usable = cues.filter((cue) => String(cue.text || '').trim() && Number(cue.end_ms) > Number(cue.start_ms));
          if (!usable.length) {
            toast('No caption cue with text was found in that file.', 'warn');
            return;
          }
          const clips = usable.map((cue) => {
            const start = Number(cue.start_ms || 0) / 1000;
            const duration = Math.max(0.001, (Number(cue.end_ms || 0) - Number(cue.start_ms || 0)) / 1000);
            return {
              clip_id: freshId(),
              timeline_start: rationalAt(start, 1000, false),
              timeline_duration: rationalAt(duration, 1000, false),
              content: { type: 'caption', text: String(cue.text || '').trim(), formatting: defaultCaptionFormatting() },
              settings: { kind: 'visual', value: defaultVisualSettings() },
            };
          });
          const view = activeView();
          if (!view) return;
          await command('timeline.captions.import', { track_id: freshId(), clips });
          await refreshProject(view);
          closeModal();
          renderRoot();
          toast(`Imported ${clips.length} caption cue(s) on the host.`, 'success');
        } catch (error) {
          await reportError(error);
        }
      }
    },
  });
}

function openImportFolderDialog() {
  showModal({
    title: 'Import Folder',
    size: 'wide',
    html: `<div class="modal-kicker">Host storage</div>
      <p>Choose a folder that already exists on the host. The host lists its files and imports them through its normal media importer.</p>
      <div class="field"><span>Host folder path</span><input id="dialog-folder-path" type="text" placeholder="/home/you/Videos" autocomplete="off" /></div>
      <button class="button small" type="button" data-action="folder-list">List files</button>
      <div id="folder-list-result"></div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button primary" type="button" data-action="folder-import">Import listed files</button>`,
    onAction: async (action, el, node) => {
      const path = node.querySelector('#dialog-folder-path')?.value.trim();
      if (!path) return;
      if (action === 'folder-list') {
        try {
          const answer = await post('/api/media/folder', { path });
          const paths = answer?.paths || [];
          moduleState('folderDialog', { paths });
          const target = node.querySelector('#folder-list-result');
          if (target) target.innerHTML = `<div class="note-box">${paths.length ? paths.slice(0, 40).map((file) => `<div class="host-paths">${esc(file)}</div>`).join('') + (paths.length > 40 ? `<div>… ${paths.length - 40} more</div>` : '') : 'No files found in that folder.'}</div>`;
        } catch (error) {
          await reportError(error);
        }
        return;
      }
      if (action === 'folder-import') {
        try {
          const answer = await post('/api/media/folder', { path });
          const paths = answer?.paths || [];
          if (!paths.length) {
            toast('No files found in that folder.', 'warn');
            return;
          }
          closeModal();
          toast(`Importing ${paths.length} file(s) from the host…`, '');
          let succeeded = 0;
          for (const file of paths.slice(0, 400)) {
            try {
              const outcome = await post('/api/media/import', { path: file });
              if (outcome?.succeeded) succeeded += 1;
            } catch {}
          }
          const view = activeView();
          if (view) {
            view.mediaDirty = true;
            await refreshMediaOnly(view);
          }
          toast(`Imported ${succeeded} of ${paths.length} file(s).`, succeeded ? 'success' : 'warn');
        } catch (error) {
          await reportError(error);
        }
      }
    },
  });
}

function openVoiceoverDialog() {
  showModal({
    title: 'Generate voiceover',
    size: 'wide',
    html: `<div class="modal-kicker">Host speech</div>
      <p>The host synthesizes one WAV per line and imports them through the normal media path. Voices come from the host's installed speech engines.</p>
      <div class="field"><span>Voice</span><select id="dialog-voice"><option value="en-us">en-us</option></select></div>
      <div class="field-row three">
        <div class="field"><span>Rate (wpm)</span><input id="dialog-voice-rate" class="small-input" type="number" min="90" max="400" value="180" /></div>
        <div class="field"><span>Gap (ms)</span><input id="dialog-voice-gap" class="small-input" type="number" min="0" max="5000" value="250" /></div>
      </div>
      <div class="field"><span>Script (one line per clip)</span><textarea id="dialog-voice-lines" rows="5" placeholder="First narration line&#10;Second narration line"></textarea></div>
      <div id="voice-result"></div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button primary" type="button" data-action="voice-generate">Generate and import</button>`,
    onMount: async (node) => {
      try {
        const voices = await get('/api/tts/voices');
        const select = node.querySelector('#dialog-voice');
        if (select && voices?.voices?.length) {
          select.innerHTML = voices.voices.map((voice) => `<option value="${escAttr(voice.name)}">${esc(voice.name)}</option>`).join('');
        }
      } catch {}
    },
    onAction: async (action, el, node) => {
      if (action !== 'voice-generate') return;
      const lines = (node.querySelector('#dialog-voice-lines')?.value || '').split('\n').map((line) => line.trim()).filter(Boolean);
      if (!lines.length) {
        toast('Enter at least one narration line.', 'warn');
        return;
      }
      const voice = node.querySelector('#dialog-voice')?.value || 'en-us';
      const rate = Number(node.querySelector('#dialog-voice-rate')?.value || 180);
      const gap = Number(node.querySelector('#dialog-voice-gap')?.value || 250);
      const target = node.querySelector('#voice-result');
      if (target) target.innerHTML = `<div class="note-box">Synthesizing ${lines.length} line(s) on the host…</div>`;
      try {
        const answer = await post('/api/tts/synthesize', { lines, voice, rate, gap_ms: gap });
        const clips = answer?.clips?.length ?? answer?.imported?.length ?? 0;
        if (target) target.innerHTML = `<div class="note-box">${esc(answer?.message || `Synthesized ${clips} line(s).`)}</div>`;
        const view = activeView();
        if (view) {
          view.mediaDirty = true;
          await refreshProject(view);
          renderRoot();
        }
        closeModal();
        toast('Voiceover generated on the host.', 'success');
      } catch (error) {
        if (target) target.innerHTML = `<div class="note-box danger">${esc(error.message)}</div>`;
      }
    },
  });
}

function openAudioCleanupDialog() {
  const view = activeView();
  const selected = selectedClip(view);
  const item = selected?.clip?.content?.type === 'media' ? lookupMedia(view, selected.clip.content.media_id) : null;
  showModal({
    title: 'Clean up audio',
    html: `<p>Denoise an audio source on the host and import the cleaned WAV through the normal media path.</p>
      <div class="field"><span>Source audio path on host</span><input id="dialog-clean-source" type="text" value="${escAttr(item ? mediaRawPath(item).replace(/^file:\/\//, '') : '')}" placeholder="/path/to/recording.wav" autocomplete="off" /></div>
      <div class="field"><span>Noise floor dB (optional)</span><input id="dialog-clean-floor" class="small-input" type="number" min="-80" max="0" step="1" placeholder="auto" /></div>`,
    foot: `<button class="button ghost" type="button" data-action="close-modal">Cancel</button><button class="button primary" type="button" data-action="clean-run">Clean up</button>`,
    onAction: async (action, el, node) => {
      if (action !== 'clean-run') return;
      const source = node.querySelector('#dialog-clean-source')?.value.trim();
      if (!source) return;
      const floor = node.querySelector('#dialog-clean-floor')?.value;
      try {
        const body = { source_path: source };
        if (floor !== '') body.noise_floor_db = Number(floor);
        const answer = await post('/api/media/cleanup', body);
        const v = activeView();
        if (v) {
          v.mediaDirty = true;
          await refreshProject(v);
          renderRoot();
        }
        closeModal();
        toast(answer?.message || 'Audio cleaned and imported.', answer?.succeeded === false ? 'error' : 'success');
      } catch (error) {
        await reportError(error);
      }
    },
  });
}

function openAboutDialog() {
  const info = state.info || {};
  showModal({
    title: 'OR',
    html: `<div class="note-box">
      <div class="kv-row"><span class="kv-key">Version</span><span class="kv-val">${esc(info.version || '—')}</span></div>
      <div class="kv-row"><span class="kv-key">Core API</span><span class="kv-val">${esc(String(info.core_api_version ?? '—'))}</span></div>
      <div class="kv-row"><span class="kv-key">Licence</span><span class="kv-val">${esc(info.license || '—')}</span></div>
      <div class="kv-row"><span class="kv-key">Source</span><span class="kv-val">github.com/huou07/Opencut-Reinforced</span></div>
    </div>
    <p class="inspector-note">Local-first video editor. The desktop window and this browser share one OR Core workspace.</p>`,
    foot: `<button class="button primary" type="button" data-action="close-modal">Close</button>`,
  });
}

/* ── Commands / editing ────────────────────────────────────────────────── */

function runEdit(id, args = {}, schemaVersion = 1) {
  if (state.suppressClickUntil > Date.now()) return;
  return edit(id, args, schemaVersion);
}

async function splitAtPlayhead() {
  const view = activeView();
  if (!view) return;
  const target = selectedClip(view) || clipAtPlayhead(view);
  if (!target) {
    toast('Nothing under the playhead to split.', 'warn');
    return;
  }
  const found = target.clip ? target : { clip: target.clip, trackId: target.trackId };
  const start = rationalSeconds(found.clip.timeline_start);
  const end = start + rationalSeconds(found.clip.timeline_duration);
  const at = view.playhead > start && view.playhead < end ? view.playhead : (start + end) / 2;
  await runEdit('timeline.clip.split', {
    clip_id: found.clip.clip_id,
    new_clip_id: freshId(),
    timeline_time: rationalAt(at, fpsOf(view)),
  });
}

async function deleteSelectedClip() {
  const view = activeView();
  if (!view) return;
  if (!view.selectedClipId) {
    toast('Select a clip first.', 'warn');
    return;
  }
  const clipId = view.selectedClipId;
  const result = await runEdit('timeline.clip.delete', { clip_id: clipId });
  if (result) {
    view.selectedClipId = null;
    view.selectedTrackId = null;
  }
}

async function rippleDeleteSelected() {
  const view = activeView();
  if (!view) return;
  if (!view.selectedClipId) {
    toast('Select a clip first.', 'warn');
    return;
  }
  const clipId = view.selectedClipId;
  const result = await runEdit('timeline.clip.ripple_delete', { clip_id: clipId });
  if (result) {
    view.selectedClipId = null;
    view.selectedTrackId = null;
  }
}

async function addTrack(kind) {
  await runEdit('timeline.track.add', { track_id: freshId(), kind }, 2);
}

async function toggleTrackState(trackId, key) {
  const view = activeView();
  const track = findTrack(view, trackId);
  if (!track) return;
  const next = { ...trackStateOf(view, track) };
  next[key] = !next[key];
  await runEdit('timeline.track.set_state', { track_id: trackId, state: next });
}

async function addMarkerAtPlayhead(label = 'Marker') {
  const view = activeView();
  if (!view) return;
  const text = String(label ?? '').trim() || 'Marker';
  await runEdit('timeline.marker.add', {
    marker_id: freshId(),
    timeline_time: rationalAt(view.playhead, fpsOf(view)),
    label: text,
  });
}

async function deleteMarker(markerId) {
  await runEdit('timeline.marker.delete', { marker_id: markerId });
}

async function addTextAtPlayhead(textValue = 'Text', duration = 3) {
  const view = activeView();
  if (!view) return;
  let track = view.tracks.find((candidate) => candidate.kind === 'text');
  try {
    if (!track) {
      const trackId = freshId();
      await command('timeline.track.add', { track_id: trackId, kind: 'text' }, 2);
      await refreshProject(view);
      track = findTrack(view, trackId);
    }
    if (!track) return;
    const clipId = freshId();
    await command('timeline.clip.insert_content', {
      clip_id: clipId,
      track_id: track.track_id,
      timeline_start: rationalAt(view.playhead, fpsOf(view)),
      timeline_duration: rationalAt(duration, fpsOf(view)),
      content: { type: 'text', text: textValue, formatting: defaultTextFormatting() },
      settings: { kind: 'visual', value: defaultVisualSettings() },
    });
    view.selectedClipId = clipId;
    view.selectedTrackId = track.track_id;
    await refreshProject(view);
    renderRoot();
  } catch (error) {
    await reportError(error);
  }
}

function defaultTextFormatting() {
  return {
    font: 'bundled_inter',
    size_milli_points: 48000,
    weight: 'regular',
    alignment: 'center',
    color: { red: 245, green: 245, blue: 245, alpha: 255 },
    anchor: 'center',
  };
}
function defaultCaptionFormatting() {
  return {
    font: 'bundled_inter',
    size_milli_points: 26000,
    weight: 'medium',
    alignment: 'center',
    color: { red: 255, green: 255, blue: 255, alpha: 255 },
    anchor: 'bottom',
    offset_y_basis_points: -420,
  };
}
function defaultVisualSettings() {
  return {
    transform: {
      x_milli_canvas: 0,
      y_milli_canvas: 0,
      scale_x_milli: 1000,
      scale_y_milli: 1000,
      rotation_milli_degrees: 0,
      anchor_x_basis_points: 5000,
      anchor_y_basis_points: 5000,
    },
    crop: { left_basis_points: 0, top_basis_points: 0, right_basis_points: 0, bottom_basis_points: 0 },
    opacity: { basis_points: 10000 },
    effects: [],
    transition_in: null,
    transition_out: null,
    audio: {
      gain_millidecibels: 0,
      pan_basis_points: 0,
      fade_in: { numerator: 0, denominator: 1 },
      fade_out: { numerator: 0, denominator: 1 },
      noise_reduction_decibels: 0,
    },
  };
}

async function addMediaToTimeline(mediaId, { at = null, trackId = null } = {}) {
  const view = activeView();
  if (!view) return;
  const item = lookupMedia(view, mediaId);
  if (!item) return;
  const kind = mediaHasAudio(item) && !mediaHasVideo(item) ? 'audio' : 'video';
  let track = trackId ? findTrack(view, trackId) : view.tracks.find((candidate) => candidate.kind === kind && !trackStateOf(view, candidate).locked);
  try {
    if (!track) {
      const newId = freshId();
      await command('timeline.track.add', { track_id: newId, kind }, 2);
      await refreshProject(view);
      track = findTrack(view, newId);
    }
    if (!track) return;
    const clipId = freshId();
    const metadataDuration = item?.metadata?.duration;
    const sourceDuration = metadataDuration?.denominator && Number.isFinite(Number(metadataDuration.numerator))
      ? { numerator: Number(metadataDuration.numerator), denominator: Number(metadataDuration.denominator) }
      : rationalAt(Math.max(mediaDuration(item), 0.1), fpsOf(view));
    const duration = Math.max(rationalSeconds(sourceDuration), 0.01);
    let start = at == null ? view.playhead : at;
    const existing = view.clips.get(track.track_id) || [];
    const occupies = (candidate, length) => existing.some((clip) => {
      const clipStart = rationalSeconds(clip.timeline_start);
      const clipEnd = clipStart + rationalSeconds(clip.timeline_duration);
      return candidate < clipEnd - 1e-6 && candidate + length > clipStart + 1e-6;
    });
    let startRational = rationalAt(start, fpsOf(view));
    if (occupies(start, duration)) {
      // Insert mode refuses an occupied span; place the new clip after the last
      // clip on the track rather than overwriting existing work. The exact
      // rational sum avoids a frame-rounded start landing inside the old clip.
      let endRational = null;
      for (const clip of existing) {
        const candidate = rationalAdd(clip.timeline_start, clip.timeline_duration);
        if (!endRational || rationalSeconds(candidate) > rationalSeconds(endRational)) endRational = candidate;
      }
      if (endRational) {
        startRational = endRational;
        start = rationalSeconds(endRational);
      }
    }
    await command('timeline.clip.insert', {
      clip_id: clipId,
      track_id: track.track_id,
      media_id: mediaId,
      timeline_start: startRational,
      source_range: {
        start: { numerator: 0, denominator: 1 },
        duration: sourceDuration,
      },
      mode: 'insert',
    });
    view.selectedClipId = clipId;
    view.selectedTrackId = track.track_id;
    await refreshProject(view);
    renderRoot();
    toast(`Added ${mediaName(item)} at ${formatClock(start)}.`, 'success', 2200);
  } catch (error) {
    await reportError(error);
  }
}

async function updateSelectedClip(mutator) {
  const view = activeView();
  const selected = selectedClip(view);
  if (!selected || !view) return;
  const clip = JSON.parse(JSON.stringify(selected.clip));
  mutator(clip);
  try {
    await command('timeline.clip.update', {
      clip_id: clip.clip_id,
      timeline_duration: clip.timeline_duration,
      content: clip.content,
      settings: clip.settings,
    });
    await refreshProject(view);
    renderRoot();
  } catch (error) {
    await reportError(error);
  }
}

async function detectBeatsForMedia(mediaId) {
  const view = activeView();
  if (!view) return;
  try {
    toast('Detecting beats on the host…', '');
    const answer = await post('/api/beats/detect', {
      project_id: view.project_id,
      project_instance_id: view.project_instance_id,
      expected_revision: view.revision,
      media_id: mediaId,
      detector: 'beat-this',
      sensitivity: 50,
      min_confidence: 0.5,
      add_markers: true,
      offset_numerator: 0,
      offset_denominator: 1,
    });
    if (answer?.succeeded === false) {
      toast(answer.error_code ? `${answer.error_code}: ${answer.message || ''}` : (answer.message || 'Beat detection was refused.'), 'error');
      return;
    }
    const markersAdded = Number(answer?.markers_added ?? answer?.markers?.length ?? answer?.beat_count ?? 0);
    const beatCount = Number(answer?.beat_count ?? markersAdded);
    const downbeats = Number(answer?.downbeat_count ?? 0);
    if (answer?.markers?.length) {
      view.labelCache.set(`beats-${mediaId}`, String(answer.markers.length));
    }
    if (markersAdded > 0 || answer?.markers?.length) {
      toast(`Detected ${beatCount} beat(s), ${downbeats} downbeat(s) — ${markersAdded} marker(s) added.`, 'success');
    } else {
      toast(answer?.message || 'Beat detection finished.', 'success');
    }
    await refreshProject(view);
    renderRoot();
  } catch (error) {
    await reportError(error);
  }
}

async function detectBeatsSelected() {
  const view = activeView();
  const selected = selectedClip(view);
  if (!view || !selected) {
    toast('Select an audio clip first.', 'warn');
    return;
  }
  const item = selected.clip.content?.type === 'media' ? lookupMedia(view, selected.clip.content.media_id) : null;
  if (!item) {
    toast('Select a clip backed by audio media.', 'warn');
    return;
  }
  await detectBeatsForMedia(item.id);
}

async function snapClipsToBeats() {
  const view = activeView();
  if (!view || !view.markers.length) {
    toast('No beat markers exist yet. Run Detect beats first.', 'warn');
    return;
  }
  const selected = selectedClip(view);
  if (!selected) {
    toast('Select a clip to snap to the nearest beat.', 'warn');
    return;
  }
  const start = rationalSeconds(selected.clip.timeline_start);
  const duration = rationalSeconds(selected.clip.timeline_duration);
  const beatTimes = view.markers
    .map((marker) => rationalSeconds(marker.timeline_time))
    .sort((a, b) => Math.abs(a - start) - Math.abs(b - start));
  const siblings = (view.clips.get(selected.trackId) || []).filter((clip) => clip.clip_id !== selected.clip.clip_id);
  const freeBeat = beatTimes.find((beat) => {
    if (beat < 0) return false;
    const end = beat + duration;
    return !siblings.some((clip) => {
      const clipStart = rationalSeconds(clip.timeline_start);
      const clipEnd = clipStart + rationalSeconds(clip.timeline_duration);
      return beat < clipEnd - 1e-4 && end > clipStart + 1e-4;
    });
  });
  if (freeBeat === undefined) {
    toast('Every beat on this track is occupied by another clip.', 'warn');
    return;
  }
  const result = await runEdit('timeline.clip.move', {
    clip_id: selected.clip.clip_id,
    track_id: selected.trackId,
    timeline_start: rationalAt(freeBeat, fpsOf(view)),
  });
  if (result) toast(`Snapped clip to beat at ${formatClock(freeBeat)}.`, 'success', 2200);
}

function selectAdjacentClip(direction) {
  const view = activeView();
  if (!view) return;
  const all = [...view.clips.entries()].flatMap(([trackId, clips]) => clips.map((clip) => ({ clip, trackId, start: rationalSeconds(clip.timeline_start) })));
  if (!all.length) return;
  all.sort((a, b) => a.start - b.start || a.clip.clip_id.localeCompare(b.clip.clip_id));
  const index = all.findIndex((entry) => entry.clip.clip_id === view.selectedClipId);
  const nextIndex = index < 0 ? 0 : Math.min(all.length - 1, Math.max(0, index + direction));
  const next = all[nextIndex];
  view.selectedClipId = next.clip.clip_id;
  view.selectedTrackId = next.trackId;
  renderRoot();
}

function selectClip(view, clipId, trackId) {
  view.selectedClipId = clipId;
  view.selectedTrackId = trackId;
  renderRoot();
  requestFrame(view);
}

function findClipAtPointer(view, event) {
  const element = document.elementFromPoint(event.clientX, event.clientY);
  return element?.closest('.tl-clip') || null;
}

/* ── Export ────────────────────────────────────────────────────────────── */

let exportModulePromise = null;
async function loadModule(name) {
  if (!state.modules[name]) {
    state.modules[name] = await import(`/js/${name}.js?v=${VERSION}`);
  }
  return state.modules[name];
}

async function openExportDialog() {
  try {
    const mod = await loadModule('export');
    mod.openExportDialog(ctx);
  } catch (error) {
    toast(`Export panel failed to load: ${error.message}`, 'error');
  }
}

async function openImportMediaDialog() {
  try {
    const mod = await loadModule('files');
    mod.openUploadDialog(ctx, { kind: 'media', title: 'Upload to host', onDone: async () => {
      const view = activeView();
      if (view) {
        view.mediaDirty = true;
        await refreshMediaOnly(view);
      }
    } });
  } catch (error) {
    toast(`File tools failed to load: ${error.message}`, 'error');
  }
}

/* ── PWA ───────────────────────────────────────────────────────────────── */

function registerServiceWorker() {
  if (!('serviceWorker' in navigator)) return;
  const register = () => navigator.serviceWorker.register('/sw.js').catch(() => {});
  if (document.readyState === 'complete') register();
  else window.addEventListener('load', register);
}
window.addEventListener('beforeinstallprompt', (event) => {
  event.preventDefault();
  state.installPrompt = event;
  if (state.page === 'settings') renderRoot();
});
window.addEventListener('appinstalled', () => {
  state.installPrompt = null;
  toast('OR installed on this device.', 'success');
});

async function toggleLowData() {
  state.lowData = !state.lowData;
  localStorage.setItem('or.lowData', state.lowData ? '1' : '0');
  const view = activeView();
  if (view) {
    view.frameKey = null;
    requestFrame(view, { force: true });
  }
  renderRoot();
  toast(state.lowData ? 'Low-data mode on: smaller previews, lighter thumbnails.' : 'Low-data mode off.', '', 2600);
}

async function clearLocalCaches() {
  try {
    try { assetCache.db?.close(); } catch {}
    assetCache.db = null;
    assetCache.opening = null;
    if ('caches' in window) {
      const keys = await caches.keys();
      await Promise.all(keys.map((key) => caches.delete(key)));
    }
    if (indexedDB?.databases) {
      const databases = await indexedDB.databases();
      await Promise.all(databases.map((db) => db.name ? new Promise((resolve) => {
        const request = indexedDB.deleteDatabase(db.name);
        request.onsuccess = request.onerror = request.onblocked = () => resolve();
      }) : null));
    }
    for (const view of state.views.values()) {
      disposeView(view);
      view.frameKey = null;
      view.mediaDirty = true;
    }
    toast('Local device caches cleared. Host data is untouched.', 'success');
    const view = activeView();
    if (view) requestFrame(view, { force: true });
  } catch (error) {
    toast(`Could not clear local caches: ${error.message}`, 'error');
  }
}

/* ── Files page & downloads ────────────────────────────────────────────── */

async function mountFilesPage() {
  const container = document.getElementById('page-host');
  if (!container) return;
  try {
    const mod = await loadModule('files');
    mod.renderFilesPage(container, ctx);
  } catch (error) {
    container.innerHTML = `<div class="page-screen"><div class="page-wrap"><div class="empty-card">Could not load file tools: ${esc(error.message)}</div></div></div>`;
  }
}

function triggerBlobDownload(blob, name) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = name || 'download';
  link.rel = 'noopener';
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}

function downloadToDevice(url, name) {
  const link = document.createElement('a');
  link.href = url;
  if (name) link.download = name;
  link.rel = 'noopener';
  document.body.appendChild(link);
  link.click();
  link.remove();
}

/* ── Assistant ─────────────────────────────────────────────────────────── */

let assistantModulePromise = null;
async function mountAssistant(container, view) {
  try {
    if (!state.modules.assistant) {
      container.innerHTML = `<div class="assistant-intro"><strong>Assistant</strong><p>Loading the host Assistant tools…</p></div>`;
      state.modules.assistant = await import(`/js/assistant.js?v=${VERSION}`);
    }
    state.modules.assistant.renderPanel(container, ctx, view);
  } catch (error) {
    container.innerHTML = `<div class="note-box danger">Assistant panel failed to load: ${esc(error.message)}</div>`;
  }
}

/* ── Navigation / actions ──────────────────────────────────────────────── */

function goPage(page) {
  state.page = page;
  state.openMenu = null;
  if (page === 'files' && activeView()) {
    // keep active project available above the files page when it exists
  }
  renderRoot();
}
function goFiles(scope) {
  state.page = 'files';
  state.openMenu = null;
  state.panels.filesScope = scope || 'projects';
  renderRoot();
}

function openTextPromptForTitle() {
  const answer = window.prompt('Title text', 'Give the video a title');
  if (answer !== null && answer.trim()) addTextAtPlayhead(answer.trim(), 3);
}

async function applyLevelsFromPanel() {
  const view = activeView();
  if (!view) return;
  const fpsValue = Number(document.getElementById('level-fps')?.value || 30);
  const width = Math.round(Number(document.getElementById('level-width')?.value || 1920));
  const height = Math.round(Number(document.getElementById('level-height')?.value || 1080));
  const shutter = Math.round(Number(document.getElementById('level-shutter')?.value || 0));
  try {
    if (fpsValue > 0) {
      await command('timeline.sequence.set_frame_rate', {
        sequence_frame_rate: { numerator: Math.round(fpsValue), denominator: 1 },
      });
    }
    await command('timeline.sequence.set_canvas', { sequence_canvas: { width, height } });
    await command('timeline.sequence.set_shutter', { fraction_basis_points: shutter });
    await refreshProject(view);
    renderRoot();
    requestFrame(view, { force: true });
  } catch (error) {
    await reportError(error);
  }
}

async function applyClipChanges(view, clipId, mutate) {
  const found = findClip(view, clipId);
  if (!found) return;
  const clip = JSON.parse(JSON.stringify(found.clip));
  mutate(clip);
  try {
    await command('timeline.clip.update', {
      clip_id: clip.clip_id,
      timeline_duration: clip.timeline_duration,
      content: clip.content,
      settings: clip.settings,
    });
    await refreshProject(view);
    renderRoot();
  } catch (error) {
    await reportError(error);
  }
}

function updateKeyframe(view, clipId, channel, index, field, value) {
  return applyClipChanges(view, clipId, (clip) => {
    const visual = clip.settings.value;
    visual.animation = visual.animation || {};
    visual.animation[channel] = visual.animation[channel] || { keyframes: [] };
    const frame = visual.animation[channel].keyframes[index];
    if (!frame) return;
    if (field === 'value') frame.value = Math.round(Number(value) || 0);
    if (field === 'easing') frame.easing = value;
  });
}

function addKeyframeAtPlayhead(view, clipId, channel) {
  return applyClipChanges(view, clipId, (clip) => {
    const visual = clip.settings.value;
    visual.animation = visual.animation || {};
    visual.animation[channel] = visual.animation[channel] || { keyframes: [] };
    const track = visual.animation[channel].keyframes;
    const local = Math.min(
      rationalSeconds(clip.timeline_duration),
      Math.max(0, view.playhead - rationalSeconds(clip.timeline_start)),
    );
    const current = evaluateChannel(track, local, channel, visual);
    const at = rationalAt(local, fpsOf(view));
    const existing = track.findIndex((frame) => Math.abs(rationalSeconds(frame.at) - rationalSeconds(at)) < 1e-4);
    if (existing >= 0) track[existing].value = current;
    else track.push({ at, value: current, easing: 'linear' });
    track.sort((a, b) => rationalSeconds(a.at) - rationalSeconds(b.at));
  });
}

function evaluateChannel(track, local, channel, visual) {
  if (!track || !track.length) {
    const defaults = {
      opacity_basis_points: visual?.opacity?.basis_points ?? 10000,
      x_milli_canvas: visual?.transform?.x_milli_canvas ?? 0,
      y_milli_canvas: visual?.transform?.y_milli_canvas ?? 0,
      scale_x_milli: visual?.transform?.scale_x_milli ?? 1000,
      scale_y_milli: visual?.transform?.scale_y_milli ?? 1000,
      rotation_milli_degrees: visual?.transform?.rotation_milli_degrees ?? 0,
    };
    return defaults[channel] ?? 0;
  }
  if (local <= rationalSeconds(track[0].at)) return track[0].value;
  const last = track[track.length - 1];
  if (local >= rationalSeconds(last.at)) return last.value;
  for (let i = 0; i < track.length - 1; i += 1) {
    const a = track[i];
    const b = track[i + 1];
    const ta = rationalSeconds(a.at);
    const tb = rationalSeconds(b.at);
    if (local >= ta && local <= tb) {
      const span = Math.max(1e-6, tb - ta);
      const t = (local - ta) / span;
      const k = easingValue(a.easing || 'linear', t);
      return Math.round(a.value + (b.value - a.value) * k);
    }
  }
  return last.value;
}

function removeKeyframeAtPlayhead(view, clipId, channel) {
  return applyClipChanges(view, clipId, (clip) => {
    const visual = clip.settings.value;
    const track = visual.animation?.[channel]?.keyframes;
    if (!track) return;
    const local = Math.min(
      rationalSeconds(clip.timeline_duration),
      Math.max(0, view.playhead - rationalSeconds(clip.timeline_start)),
    );
    const index = track.findIndex((frame) => Math.abs(rationalSeconds(frame.at) - local) < 1 / Math.max(1, fpsOf(view)) / 2);
    if (index >= 0) track.splice(index, 1);
  });
}

function deleteKeyframeByIndex(view, clipId, channel, index) {
  return applyClipChanges(view, clipId, (clip) => {
    const track = clip.settings.value?.animation?.[channel]?.keyframes;
    if (track && index >= 0 && index < track.length) track.splice(index, 1);
  });
}

/* ── Event wiring ──────────────────────────────────────────────────────── */

const ctx = {
  state,
  get activeView() { return activeView(); },
  get api() { return { get, post, query, command, edit }; },
  get, post, queryFor, commandFor, query, command, edit, runEdit,
  toast, reportError, showModal, closeModal, showConfirm, renderRoot, scheduleRender,
  refreshWorkspace, refreshProject, refreshMediaOnly, refreshActive: async () => {
    const view = activeView();
    if (view) await refreshProject(view);
    renderRoot();
  },
  loadModule, moduleState, ensureView, getView, activeView,
  getMedia: (view, id) => lookupMedia(view, id),
  addMediaToTimeline,
  mediaName, mediaHasVideo, mediaHasAudio, mediaRawPath, mediaDetails, mediaDuration,
  fpsOf, formatTimecode, formatClock, rationalAt, rationalAdd, rationalSeconds, canvasOf,
  clipLabel, findClip, selectedClip, updateSelectedClip, applyClipChanges,
  triggerBlobDownload, downloadToDevice, openExportDialog, openImportMediaDialog,
  goPage, goFiles, requestFrame, drawFrame, toggleLowData, clearLocalCaches,
  freshId, icon, esc, defaultVisualSettings,
};

function handleDocumentClick(event) {
  const target = event.target;
  if (!(target instanceof Element)) return;

  const backdrop = target.closest('.modal-backdrop');
  if (backdrop && target === backdrop) {
    if (state.palette.open) {
      state.palette.open = false;
      renderOverlay();
      return;
    }
    if (state.modal) {
      closeModal();
      return;
    }
  }
  if (state.openMenu) {
    const insideMenu = target.closest('.menu-popover') || target.closest('[data-menu]');
    if (!insideMenu) {
      state.openMenu = null;
      renderOverlay();
    }
  }

  const menuButton = target.closest('[data-menu]');
  if (menuButton) {
    const menu = menuButton.dataset.menu;
    state.openMenu = state.openMenu === menu ? null : menu;
    renderOverlay();
    return;
  }

  const actionEl = target.closest('[data-action]');
  if (!actionEl) {
    const view = activeView();
    if (view && state.page === 'editor' && event.button === 0) {
      const ruler = target.closest('#timeline-ruler');
      if (ruler) {
        const rect = ruler.getBoundingClientRect();
        if (rect.width > 0) {
          const fraction = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
          stopPlayback();
          seekTo(fraction * Math.max(view.duration, 1));
        }
        return;
      }
      const lane = target.closest('.track-lane');
      if (lane) {
        const rect = lane.getBoundingClientRect();
        if (rect.width > 0) {
          const fraction = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
          stopPlayback();
          seekTo(fraction * Math.max(view.duration, 1));
        }
      }
    }
    return;
  }
  const action = actionEl.dataset.action;

  if (state.modal?.onAction && actionEl.closest('.modal-card')) {
    if (action === 'close-modal') {
      closeModal();
      return;
    }
    state.modal.onAction(action, actionEl, overlayRoot.querySelector('.modal-card'), event);
    return;
  }

  if (action === 'close-modal') {
    closeModal();
    return;
  }
  if (action === 'confirm-cancel' || action === 'confirm-ok') {
    const modal = state.modal;
    if (modal?.onAction) modal.onAction(action, actionEl, overlayRoot.querySelector('.modal-card'), event);
    return;
  }
  if (action === 'palette-run') {
    const items = paletteItems().filter((item) => {
      if (!state.palette.query) return true;
      const q = state.palette.query.toLowerCase();
      return item.label.toLowerCase().includes(q) || item.sub?.toLowerCase().includes(q);
    });
    const item = items[Number(actionEl.dataset.index)];
    state.palette.open = false;
    renderOverlay();
    item?.run?.();
    return;
  }
  if (action === 'modal-backdrop' || action === 'palette-backdrop') return;

  dispatchAction(action, actionEl, event).catch((error) => reportError(error));
}

async function dispatchAction(action, el, event) {
  const view = activeView();
  if (state.openMenu) {
    state.openMenu = null;
    renderOverlay();
  }
  switch (action) {
    case 'select-tab': {
      event?.stopPropagation();
      await activateTab(el.dataset.instance);
      return;
    }
    case 'close-tab': {
      event?.stopPropagation();
      const targetView = getView(el.dataset.instance);
      if (targetView) {
        if (activeView()?.key !== targetView.key) {
          await post('/api/projects/activate', { project_instance_id: targetView.project_instance_id }).catch(() => {});
        }
        await closeProject(targetView);
      }
      return;
    }
    case 'open-recent': {
      await openProject(el.dataset.path);
      return;
    }
    case 'new-project': state.openMenu = null; renderOverlay(); openNewProjectDialog(); return;
    case 'open-project': state.openMenu = null; renderOverlay(); openOpenProjectDialog(); return;
    case 'save-as': state.openMenu = null; renderOverlay(); openSaveAsDialog(); return;
    case 'rename-project': state.openMenu = null; renderOverlay(); openRenameDialog(); return;
    case 'open-export': state.openMenu = null; renderOverlay(); await openExportDialog(); return;
    case 'import-otio': state.openMenu = null; renderOverlay(); openImportOtiDialog(); return;
    case 'export-otio': state.openMenu = null; renderOverlay(); openExportOtiDialog(); return;
    case 'import-captions': openImportCaptionsDialog(); return;
    case 'open-files': state.openMenu = null; renderOverlay(); goFiles(el.dataset.scope || state.panels.filesScope || 'projects'); return;
    case 'open-settings': state.openMenu = null; renderOverlay(); goPage('settings'); return;
    case 'open-projects': state.openMenu = null; renderOverlay(); goPage('projects'); return;
    case 'open-home': state.openMenu = null; renderOverlay(); goPage('home'); return;
    case 'about': state.openMenu = null; renderOverlay(); openAboutDialog(); return;
    case 'toggle-low-data': state.openMenu = null; renderOverlay(); await toggleLowData(); return;
    case 'clear-caches': await clearLocalCaches(); return;
    case 'install-pwa':
      if (state.installPrompt) {
        state.installPrompt.prompt();
        await state.installPrompt.userChoice.catch(() => {});
        state.installPrompt = null;
        renderRoot();
      }
      return;
    case 'reconnect': {
      state.openMenu = null;
      renderOverlay();
      subscribeEvents();
      await refreshWorkspace({ reloadActive: true });
      toast('Reconnected to the host.', 'success', 2000);
      return;
    }
    case 'menu': return;
    case 'palette': {
      state.palette.open = true;
      state.palette.query = '';
      state.palette.index = 0;
      renderOverlay();
      return;
    }
    case 'tool': {
      state.tool = el.dataset.tool;
      state.mobileLeftOpen = isCompactEditor();
      state.mobileRightOpen = false;
      state.mobileTabsOpen = false;
      state.openMenu = null;
      renderRoot();
      return;
    }
    case 'right-tab': {
      state.rightTab = el.dataset.tab;
      state.mobileRightOpen = isCompactEditor();
      state.mobileLeftOpen = false;
      state.mobileTabsOpen = false;
      state.openMenu = null;
      renderRoot();
      return;
    }
    case 'open-tabs-sheet': {
      state.mobileTabsOpen = true;
      state.mobileLeftOpen = false;
      state.mobileRightOpen = false;
      state.openMenu = null;
      renderRoot();
      return;
    }
    case 'toggle-right-panel': {
      if (state.mobileRightOpen) {
        state.mobileRightOpen = false;
        state.mobileLeftOpen = false;
        renderRoot();
      } else {
        state.rightTab = state.rightTab || 'inspector';
        state.mobileRightOpen = isCompactEditor();
        state.mobileLeftOpen = false;
        renderRoot();
      }
      return;
    }
    case 'close-sheets': {
      state.mobileLeftOpen = false;
      state.mobileRightOpen = false;
      state.mobileTabsOpen = false;
      renderRoot();
      return;
    }
    case 'close-mobile-panel': {
      if (el.dataset.side === 'left') state.mobileLeftOpen = false;
      else state.mobileRightOpen = false;
      renderRoot();
      return;
    }
    case 'save': await saveActive(); return;
    case 'undo': await runEdit('history.undo'); return;
    case 'redo': await runEdit('history.redo'); return;
    case 'close-project': if (view) await closeProject(view); return;
    case 'split-at-playhead': await splitAtPlayhead(); return;
    case 'delete-clip': await deleteSelectedClip(); return;
    case 'ripple-delete': await rippleDeleteSelected(); return;
    case 'add-marker': await addMarkerAtPlayhead(); return;
    case 'delete-marker': await deleteMarker(el.dataset.markerId); return;
    case 'seek-marker': seekTo(Number(el.dataset.time)); return;
    case 'add-track-menu': openAddTrackDialog(); return;
    case 'add-track': await addTrack(el.dataset.kind || 'video'); return;
    case 'add-text': await addTextAtPlayhead('Text', 3); return;
    case 'quick-title': openTextPromptForTitle(); return;
    case 'toggle-snap': if (view) { view.snap = !view.snap; renderRoot(); } return;
    case 'zoom-in': if (view) { view.zoom = Math.min(8, view.zoom * 1.5); renderRoot(); } return;
    case 'zoom-out': if (view) { view.zoom = Math.max(0.25, view.zoom / 1.5); renderRoot(); } return;
    case 'zoom-fit': if (view) { view.zoom = 1; renderRoot(); } return;
    case 'play-pause': {
      const v = activeView();
      if (v?.playing) stopPlayback();
      else startPlayback();
      return;
    }
    case 'step-back':
    case 'step-forward': {
      const v = activeView();
      if (!v) return;
      stopPlayback();
      const fps = fpsOf(v);
      seekTo(v.playhead + (action === 'step-forward' ? 1 : -1) / fps);
      return;
    }
    case 'refresh-frame': if (view) { view.frameKey = null; requestFrame(view, { force: true, debounce: 0 }); } return;
    case 'media-row': {
      const v = activeView();
      if (!v) return;
      v.selectedMediaId = el.dataset.mediaId;
      renderRoot();
      return;
    }
    case 'clip-select': {
      event?.stopPropagation();
      if (state.suppressClickUntil > Date.now()) return;
      const v = activeView();
      if (!v) return;
      const clipId = el.dataset.clipId;
      const trackId = el.dataset.trackId || findClip(v, clipId)?.trackId;
      if (clipId) selectClip(v, clipId, trackId);
      return;
    }
    case 'media-add': {
      event?.stopPropagation();
      const mediaId = el.dataset.mediaId;
      await addMediaToTimeline(mediaId);
      return;
    }
    case 'media-actions': {
      event?.stopPropagation();
      const v = activeView();
      const item = lookupMedia(v, el.dataset.mediaId);
      if (!item) return;
      showModal({
        title: mediaName(item),
        html: `<div class="modal-kicker">${esc(mediaDetails(item) || 'Media')}</div>
          <div class="host-paths">${esc(mediaRawPath(item) || '3D scene stored in the project')}</div>
          <div class="option-list">
            <button class="option-row" type="button" data-action="media-modal-add" data-media-id="${escAttr(item.id)}"><span class="option-title">Add to timeline at playhead</span></button>
            ${mediaHasAudio(item) ? `<button class="option-row" type="button" data-action="media-modal-beats" data-media-id="${escAttr(item.id)}"><span class="option-title">Detect beats (BEATS)</span></button>` : ''}
            <button class="option-row" type="button" data-action="close-modal"><span class="option-title">Cancel</span></button>
          </div>`,
        onAction: async (act, button) => {
          if (act === 'media-modal-add') {
            closeModal();
            await addMediaToTimeline(button.dataset.mediaId);
          } else if (act === 'media-modal-beats') {
            closeModal();
            await detectBeatsForMedia(button.dataset.mediaId);
          } else if (act === 'close-modal') closeModal();
        },
      });
      return;
    }
    case 'detect-beats-for': await detectBeatsForMedia(el.dataset.mediaId); return;
    case 'detect-beats-selected': await detectBeatsSelected(); return;
    case 'beat-snap-clips': await snapClipsToBeats(); return;
    case 'track-toggle': await toggleTrackState(el.dataset.trackId, el.dataset.stateKey); return;
    case 'import-media': state.openMenu = null; renderOverlay(); await openImportMediaDialog(); return;
    case 'import-folder': state.openMenu = null; renderOverlay(); openImportFolderDialog(); return;
    case 'audio-cleanup': openAudioCleanupDialog(); return;
    case 'voiceover': openVoiceoverDialog(); return;
    case 'new-sequence': openNewSequenceDialog(); return;
    case 'select-next-clip': selectAdjacentClip(1); return;
    case 'select-prev-clip': selectAdjacentClip(-1); return;
    case 'apply-levels': await applyLevelsFromPanel(); return;
    case 'apply-clip-text': {
      const v = activeView();
      const clipId = el.dataset.clipId;
      const textValue = document.getElementById('text-content')?.value ?? '';
      await applyClipChanges(v, clipId, (clip) => {
        if (clip.content.type === 'text' || clip.content.type === 'caption') clip.content.text = textValue;
      });
      return;
    }
    case 'toggle-bg-removal': {
      const v = activeView();
      const selected = selectedClip(v);
      if (!v || !selected) return;
      await applyClipChanges(v, selected.clip.clip_id, (clip) => {
        const visual = clip.settings.value;
        visual.background_removal = visual.background_removal
          ? null
          : { model_id: 'u2netp', edge_shift_basis_points: 0, feather_basis_points: 300 };
      });
      return;
    }
    case 'add-keyframe': {
      const v = activeView();
      const selected = selectedClip(v);
      if (!v || !selected) return;
      await addKeyframeAtPlayhead(v, selected.clip.clip_id, el.dataset.channel);
      return;
    }
    case 'remove-keyframe': {
      const v = activeView();
      const selected = selectedClip(v);
      if (!v || !selected) return;
      await removeKeyframeAtPlayhead(v, selected.clip.clip_id, el.dataset.channel);
      return;
    }
    case 'delete-keyframe': {
      const v = activeView();
      const selected = selectedClip(v);
      if (!v || !selected) return;
      await deleteKeyframeByIndex(v, selected.clip.clip_id, el.dataset.channel, Number(el.dataset.index));
      return;
    }
    default:
      return;
  }
}

function handleDocumentInput(event) {
  const target = event.target;
  if (!(target instanceof HTMLElement)) return;
  if (target.id === 'media-search') {
    const view = activeView();
    if (!view) return;
    view.mediaQuery = target.value.trim();
    clearTimeout(handleDocumentInput._searchTimer);
    handleDocumentInput._searchTimer = setTimeout(async () => {
      try {
        await loadMediaPage(view, false);
        const count = document.getElementById('media-count');
        if (count) count.textContent = `${view.mediaTotal} item${view.mediaTotal === 1 ? '' : 's'}`;
        const scroller = document.getElementById('media-scroller');
        if (scroller) scroller.scrollTop = 0;
        renderMediaRows(view);
      } catch (error) {
        reportError(error);
      }
    }, 220);
    return;
  }
  if (target.id === 'scrub') {
    const view = activeView();
    if (!view) return;
    if (view.playing) stopPlayback();
    seekTo(Number(target.value));
    return;
  }
  if (target.id === 'palette-input') {
    state.palette.query = target.value;
    state.palette.index = 0;
    renderOverlay();
    return;
  }
  if (target.id === 'curve-channel') {
    state.curveChannel = target.value;
    const view = activeView();
    if (view) renderRightPanel(view);
    return;
  }
}

function renderPaletteListOnly(items) {
  const clamped = items.length ? Math.min(Math.max(0, state.palette.index), items.length - 1) : 0;
  return `<div class="command-list" id="palette-list">${items.length ? items.map((item, index) => `<button class="command-row ${index === clamped ? 'is-active' : ''}" type="button" data-action="palette-run" data-index="${index}"><span class="menu-icon">${item.icon ? icon(item.icon) : ''}</span><span><span>${esc(item.label)}</span>${item.sub ? `<span class="sub">${esc(item.sub)}</span>` : ''}</span>${item.shortcut ? `<span class="shortcut">${esc(item.shortcut)}</span>` : ''}</button>`).join('') : '<div class="empty-state">No matching command.</div>'}</div>`;
}

function handleDocumentChange(event) {
  const target = event.target;
  if (!(target instanceof HTMLElement)) return;
  if (target.id === 'curve-channel') {
    state.curveChannel = target.value;
    const view = activeView();
    if (view) renderRightPanel(view);
    return;
  }
  if (target.dataset.clipField) {
    const view = activeView();
    const selected = selectedClip(view);
    if (!view || !selected) return;
    const field = target.dataset.clipField;
    const value = Number(target.value);
    if (!Number.isFinite(value)) return;
    applyClipChanges(view, selected.clip.clip_id, (clip) => {
      const visual = clip.settings.value;
      if (field === 'opacity') visual.opacity = { basis_points: Math.round(Math.min(100, Math.max(0, value)) * 100) };
      if (field === 'scale_x') visual.transform.scale_x_milli = Math.round(Math.min(1000, Math.max(1, value)) * 10);
      if (field === 'scale_y') visual.transform.scale_y_milli = Math.round(Math.min(1000, Math.max(1, value)) * 10);
      if (field === 'x') visual.transform.x_milli_canvas = Math.round(value);
      if (field === 'y') visual.transform.y_milli_canvas = Math.round(value);
      if (field === 'rotation') visual.transform.rotation_milli_degrees = Math.round(value * 1000);
    });
    return;
  }
  if (target.dataset.clipBg) {
    const view = activeView();
    const selected = selectedClip(view);
    if (!view || !selected) return;
    const field = target.dataset.clipBg;
    const value = field === 'model_id' ? target.value : Number(target.value);
    applyClipChanges(view, selected.clip.clip_id, (clip) => {
      const visual = clip.settings.value;
      if (!visual.background_removal) visual.background_removal = { model_id: 'u2netp', edge_shift_basis_points: 0, feather_basis_points: 300 };
      visual.background_removal[field] = value;
    });
    return;
  }
  if (target.dataset.clipAudio) {
    const view = activeView();
    const selected = selectedClip(view);
    if (!view || !selected) return;
    const field = target.dataset.clipAudio;
    const value = Number(target.value);
    if (!Number.isFinite(value)) return;
    applyClipChanges(view, selected.clip.clip_id, (clip) => {
      const value0 = clip.settings.value;
      const audio = value0.audio || (clip.settings.kind === 'audio' ? value0 : null);
      const targetAudio = clip.settings.kind === 'audio' ? value0 : (value0.audio || (value0.audio = {
        gain_millidecibels: 0,
        pan_basis_points: 0,
        fade_in: { numerator: 0, denominator: 1 },
        fade_out: { numerator: 0, denominator: 1 },
        noise_reduction_decibels: 0,
      }));
      if (field === 'gain_millidecibels') targetAudio.gain_millidecibels = Math.round(value * 1000);
      if (field === 'pan_basis_points') targetAudio.pan_basis_points = Math.round(Math.max(-100, Math.min(100, value)) * 100);
      if (field === 'noise_reduction_decibels') targetAudio.noise_reduction_decibels = Math.max(0, Math.round(value));
    });
    return;
  }
  if (target.dataset.kfField) {
    const view = activeView();
    if (!view) return;
    const index = Number(target.dataset.kfIndex);
    const field = target.dataset.kfField;
    const channel = target.dataset.kfChannel;
    const clipId = target.dataset.kfClip;
    updateKeyframe(view, clipId, channel, index, field, target.value);
    return;
  }
}

function handlePointerDown(event) {
  const target = event.target;
  if (!(target instanceof Element)) return;
  const handle = target.closest('.trim-handle');
  if (handle) {
    const view = activeView();
    if (!view) return;
    const found = findClip(view, handle.dataset.clipId);
    if (!found) return;
    event.preventDefault();
    state.drag = {
      kind: handle.dataset.trim === 'start' ? 'trim-start' : 'trim-end',
      clip: found.clip,
      trackId: found.trackId,
      startX: event.clientX,
      origStart: rationalSeconds(found.clip.timeline_start),
      origDuration: rationalSeconds(found.clip.timeline_duration),
      moved: false,
    };
    return;
  }
  const clipEl = target.closest('.tl-clip');
  if (clipEl) {
    const view = activeView();
    if (!view) return;
    const found = findClip(view, clipEl.dataset.clipId);
    if (!found) return;
    state.drag = {
      kind: 'move',
      clip: found.clip,
      trackId: found.trackId,
      el: clipEl,
      startX: event.clientX,
      origLeft: parseFloat(clipEl.style.left) || 0,
      origWidth: parseFloat(clipEl.style.width) || 10,
      origStart: rationalSeconds(found.clip.timeline_start),
      origDuration: rationalSeconds(found.clip.timeline_duration),
      moved: false,
    };
  }
}

function handlePointerMove(event) {
  const drag = state.drag;
  if (!drag) return;
  const dx = event.clientX - drag.startX;
  if (Math.abs(dx) > 2) drag.moved = true;
  if (!drag.moved) return;
  if (drag.kind === 'move' && drag.el) {
    drag.el.style.left = `${Math.max(0, drag.origLeft + dx)}px`;
  } else if (drag.kind === 'trim-end' && drag.el) {
    drag.el.style.width = `${Math.max(6, drag.origWidth + dx)}px`;
  } else if (drag.kind === 'trim-start') {
    const clipEl = document.querySelector(`.tl-clip[data-clip-id="${CSS.escape(drag.clip.clip_id)}"]`);
    if (clipEl) {
      clipEl.style.left = `${Math.max(0, drag.origLeft + dx)}px`;
      clipEl.style.width = `${Math.max(6, drag.origWidth - dx)}px`;
    }
  }
}

async function handlePointerUp(event) {
  const drag = state.drag;
  if (!drag) return;
  state.drag = null;
  if (!drag.moved) return;
  state.suppressClickUntil = Date.now() + 250;
  const view = activeView();
  if (!view || !state.timelineLayout) return;
  const { laneW, span } = state.timelineLayout;
  const dx = event.clientX - drag.startX;
  const deltaSeconds = (dx / laneW) * span;
  const fps = fpsOf(view);
  if (drag.kind === 'move') {
    let newStart = Math.max(0, drag.origStart + deltaSeconds);
    newStart = snapTime(view, newStart, [drag.origStart + drag.origDuration]);
    await runEdit('timeline.clip.move', {
      clip_id: drag.clip.clip_id,
      track_id: drag.trackId,
      timeline_start: rationalAt(newStart, fps),
    });
  } else if (drag.kind === 'trim-end') {
    let newEnd = Math.max(drag.origStart + 1 / fps, drag.origStart + drag.origDuration + deltaSeconds);
    newEnd = snapTime(view, newEnd, [drag.origStart]);
    await runEdit('timeline.clip.trim', {
      clip_id: drag.clip.clip_id,
      edge: 'end',
      timeline_time: rationalAt(newEnd, fps),
      ripple: false,
    });
  } else if (drag.kind === 'trim-start') {
    let newStart = Math.min(drag.origStart + drag.origDuration - 1 / fps, Math.max(0, drag.origStart + deltaSeconds));
    newStart = snapTime(view, newStart, [drag.origStart + drag.origDuration]);
    await runEdit('timeline.clip.trim', {
      clip_id: drag.clip.clip_id,
      edge: 'start',
      timeline_time: rationalAt(newStart, fps),
      ripple: false,
    });
  }
}

function snapTime(view, seconds, edges = []) {
  if (!view.snap) return seconds;
  const fps = fpsOf(view);
  const frame = 1 / Math.max(1, fps);
  let best = Math.round(seconds / frame) * frame;
  const candidates = [0, ...view.markers.map((m) => rationalSeconds(m.timeline_time)), ...edges];
  for (const clips of view.clips.values()) {
    for (const clip of clips) {
      candidates.push(rationalSeconds(clip.timeline_start));
      candidates.push(rationalSeconds(clip.timeline_start) + rationalSeconds(clip.timeline_duration));
    }
  }
  const threshold = Math.min(0.12, 4 * frame);
  for (const candidate of candidates) {
    if (Math.abs(candidate - seconds) < threshold && Math.abs(candidate - seconds) < Math.abs(best - seconds)) {
      best = candidate;
    }
  }
  return Math.max(0, best);
}

function handleDocumentKeydown(event) {
  const target = event.target;
  const typing = target instanceof HTMLElement && (['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName) || target.isContentEditable);
  const modify = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (key === 'escape') {
    if (state.palette.open) {
      state.palette.open = false;
      renderOverlay();
      return;
    }
    if (state.modal) {
      closeModal();
      return;
    }
    if (state.openMenu) {
      state.openMenu = null;
      renderOverlay();
      return;
    }
    if (state.mobileLeftOpen || state.mobileRightOpen || state.mobileTabsOpen) {
      state.mobileLeftOpen = false;
      state.mobileRightOpen = false;
      state.mobileTabsOpen = false;
      renderRoot();
      return;
    }
    if (state.drag) {
      state.drag = null;
      renderRoot();
      return;
    }
  }
  if (modify && key === 'k') {
    event.preventDefault();
    state.palette.open = !state.palette.open;
    state.palette.query = '';
    state.palette.index = 0;
    renderOverlay();
    return;
  }
  if (state.palette.open) {
    if (key === 'arrowdown' || key === 'arrowup') {
      event.preventDefault();
      const items = paletteItems().filter((item) => {
        if (!state.palette.query) return true;
        const q = state.palette.query.toLowerCase();
        return item.label.toLowerCase().includes(q) || item.sub?.toLowerCase().includes(q);
      });
      if (items.length) {
        state.palette.index = (state.palette.index + (key === 'arrowdown' ? 1 : -1) + items.length) % items.length;
        const list = document.getElementById('palette-list');
        if (list) list.innerHTML = paletteRowsHtml(items);
      }
      return;
    }
    if (key === 'enter') {
      event.preventDefault();
      const items = paletteItems().filter((item) => {
        if (!state.palette.query) return true;
        const q = state.palette.query.toLowerCase();
        return item.label.toLowerCase().includes(q) || item.sub?.toLowerCase().includes(q);
      });
      const item = items[Math.min(state.palette.index, items.length - 1)];
      state.palette.open = false;
      renderOverlay();
      item?.run?.();
      return;
    }
    return;
  }
  if (typing) return;
  if (modify && key === 's') {
    event.preventDefault();
    if (event.shiftKey) openSaveAsDialog();
    else saveActive();
    return;
  }
  if (modify && key === 'z') {
    event.preventDefault();
    if (event.shiftKey) runEdit('history.redo');
    else runEdit('history.undo');
    return;
  }
  if (modify && key === 'b') {
    event.preventDefault();
    splitAtPlayhead();
    return;
  }
  if (modify && key === 'i') {
    event.preventDefault();
    if (event.shiftKey) openImportFolderDialog();
    else openImportMediaDialog();
    return;
  }
  if (modify && key === 'e') {
    event.preventDefault();
    openExportDialog();
    return;
  }
  if (modify && key === 'o') {
    event.preventDefault();
    openOpenProjectDialog();
    return;
  }
  if (modify && key === 'n') {
    event.preventDefault();
    openNewProjectDialog();
    return;
  }
  if (key === ' ' && activeView() && state.page === 'editor') {
    event.preventDefault();
    const view = activeView();
    if (view.playing) stopPlayback();
    else startPlayback();
    return;
  }
  if (!modify && key === 's' && state.page === 'editor') {
    event.preventDefault();
    splitAtPlayhead();
    return;
  }
  if (!modify && key === 'c' && state.page === 'editor') {
    // blade tool: split the clip clicked next; the inspector selection still works
    return;
  }
  if (!modify && (key === 'delete' || key === 'backspace') && state.page === 'editor') {
    event.preventDefault();
    if (event.shiftKey) rippleDeleteSelected();
    else deleteSelectedClip();
    return;
  }
  if (!modify && key === 'enter' && state.page === 'editor') {
    const view = activeView();
    if (view) togglePlayback(view);
  }
}

function togglePlayback(view) {
  if (view.playing) stopPlayback();
  else startPlayback();
}

/* ── Boot ──────────────────────────────────────────────────────────────── */

document.addEventListener('click', handleDocumentClick);
document.addEventListener('input', handleDocumentInput);
document.addEventListener('change', handleDocumentChange);
document.addEventListener('pointerdown', handlePointerDown);
document.addEventListener('pointermove', handlePointerMove);
document.addEventListener('pointerup', handlePointerUp);
document.addEventListener('pointercancel', () => { state.drag = null; });
document.addEventListener('keydown', handleDocumentKeydown);
window.addEventListener('resize', () => {
  const view = activeView();
  if (view && state.page === 'editor') layoutTimeline(view);
  if (state.openMenu) renderOverlay();
});
window.addEventListener('online', () => {
  state.online = true;
  updateConnectionPill();
  subscribeEvents();
  refreshWorkspace({ reloadActive: true }).catch(() => {});
});
window.addEventListener('offline', () => {
  state.online = false;
  updateConnectionPill();
});
document.addEventListener('scroll', (event) => {
  const target = event.target;
  if (target instanceof HTMLElement && target.id === 'media-scroller') {
    const view = activeView();
    if (view) renderMediaRows(view);
  }
}, true);

async function boot() {
  registerServiceWorker();
  try {
    state.info = await get('/api/app-info');
  } catch {}
  try {
    await refreshWorkspace({ reloadActive: true });
    if (state.activeKey) state.page = 'editor';
    else state.page = 'home';
    renderRoot();
    subscribeEvents();
  } catch (error) {
    if (!state.info) {
      root.innerHTML = `<div class="offline-card" role="alert"><img src="/icons/icon-192.png" width="72" height="72" alt="OR" /><h1>You're offline</h1><p>${esc(error.message || 'The OR Core host is not answering. Reconnect to the VPN, or open this page on the machine running OR.')} The cached application shell is shown, but editing, preview and exports need the host.</p><button class="button" type="button" onclick="location.reload()">Reconnect</button></div>`;
    } else {
      toast(error.message || 'Workspace unavailable', 'error');
      renderRoot();
    }
  }
}

window.orRemote = {
  state,
  query,
  command,
  edit,
  seekTo: (seconds) => seekTo(seconds),
  activeView,
  loadWorkspace: refreshWorkspace,
  refreshProject,
  toggleLowData,
  openExportDialog,
  openImportMediaDialog,
  version: VERSION,
};

boot();
