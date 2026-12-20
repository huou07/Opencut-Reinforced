/* MotionScene & illustration panel: reads the host motion library, previews an
 * asset through the host renderer, materialises a clip into the project folder
 * and imports it through the normal media path. */
'use strict';

function escapeText(value) {
  return String(value ?? '').replace(/[&<>"']/g, (ch) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[ch]);
}
function escapeAttr(value) { return escapeText(value).replace(/\n/g, '&#10;'); }

function viewState(ctx, view) {
  const rootState = ctx.moduleState('motionPanel', { views: new Map() });
  let ms = rootState.views.get(view.key);
  if (!ms) {
    ms = { root: '', entries: [], loaded: false, loading: false, selectedId: '', preview: '', status: '', busy: false, materializeStatus: {} };
    rootState.views.set(view.key, ms);
  }
  return ms;
}

async function callMotion(ctx, operation, request = {}) {
  return ctx.post('/api/motion/call', { operation, request });
}

function baseExportDir(view) {
  const path = view.path || '';
  const parent = path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '.';
  return parent || '.';
}

function motionClipPath(view, name, id) {
  const safe = (name || id || 'motion').replace(/[\\/:*?"<>|]/g, '_');
  return `${baseExportDir(view)}/motion-${safe}-${String(id || 'clip').slice(0, 8)}.mp4`;
}

function panelHtml(ctx, view, ms) {
  const entries = ms.entries.map((entry) => `<div class="object-card" data-motion-asset="${escapeAttr(entry.asset_id)}">
      <div class="object-head"><span class="grow">${escapeText(entry.name || entry.asset_id)}</span><span class="hint">${escapeText(entry.kind || entry.category || '')}</span></div>
      <div class="media-meta">${entry.canvas_width || 0}×${entry.canvas_height || 0} · ${Math.round((entry.duration_milliseconds || 0) / 100) / 10} s${entry.tags?.length ? ` · ${entry.tags.map(escapeText).join(', ')}` : ''}</div>
      <div class="upload-actions">
        <button class="button small" type="button" data-motion-action="preview" data-asset-id="${escapeAttr(entry.asset_id)}">Preview</button>
        <button class="button small primary" type="button" data-motion-action="materialize" data-asset-id="${escapeAttr(entry.asset_id)}">Render to host project</button>
      </div>
      <div class="hint" data-motion-status="${escapeAttr(entry.asset_id)}">${escapeText(ms.materializeStatus[entry.asset_id] || '')}</div>
    </div>`).join('');
  return `<div class="panel-section-title">MotionScene library</div>
    <div class="chip-row" style="margin-bottom:6px">
      <button class="button small" type="button" data-motion-action="refresh">${ctx.icon('refresh')} Refresh library</button>
      <span class="hint" title="Host library root">${escapeText(ms.root || 'Host motion library')}</span>
    </div>
    ${ms.preview ? `<img class="scene-preview" alt="Motion preview" src="${ms.preview}" />` : ''}
    ${ms.loading ? '<div class="empty-state"><span class="spinner"></span> Reading the host motion library…</div>' : ''}
    ${entries || (ms.loaded ? '<div class="empty-state">The host motion library has no assets yet. Use the illustration form below to build a video from a code file.</div>' : '')}
    <div class="panel-section-title">Illustration video from code</div>
    <div class="field"><span>Host source file</span><input id="motion-source" class="small-input" type="text" placeholder="/path/to/main.rs" /></div>
    <div class="field"><span>Host output path</span><input id="motion-output" class="small-input" type="text" placeholder="${escapeAttr(baseExportDir(view))}/illustration.mp4" /></div>
    <div class="field"><span>Title</span><input id="motion-title" class="small-input" type="text" value="Illustration" /></div>
    <div class="field-row three">
      <div class="field"><span>Width</span><input id="motion-width" class="small-input" type="number" min="16" step="2" value="1920" /></div>
      <div class="field"><span>Height</span><input id="motion-height" class="small-input" type="number" min="16" step="2" value="1080" /></div>
      <div class="field"><span>FPS</span><input id="motion-fps" class="small-input" type="number" min="1" max="120" value="30" /></div>
    </div>
    <button class="button primary block" type="button" data-motion-action="illustration">${iconSafe(ctx, 'motion')} Create illustration video</button>
    <div class="note-box" id="motion-status" style="margin-top:10px">${escapeText(ms.status || 'Rendering runs on the host and imports through the normal media path.')}</div>`;
}

function iconSafe(ctx, name) {
  return typeof ctx.icon === 'function' ? ctx.icon(name) : '';
}

async function loadLibrary(container, ctx, view, ms, { repaint = true } = {}) {
  if (ms.loading) return;
  ms.loading = true;
  if (repaint && container) paint(container, ctx, view, ms);
  try {
    if (!ms.root) {
      const rootAnswer = await callMotion(ctx, 'root', {});
      ms.root = rootAnswer.root || '';
    }
    if (ms.root) {
      const answer = await callMotion(ctx, 'library', { root: ms.root });
      ms.entries = answer.entries || [];
      if (answer.ok === false) ms.status = `${answer.code || 'MOTION_LIBRARY'}: ${answer.message || ''}`;
    }
  } catch (error) {
    ms.status = error.code ? `${error.code}: ${error.message}` : (error.message || 'The library could not be read.');
  } finally {
    ms.loading = false;
    ms.loaded = true;
    if (container) paint(container, ctx, view, ms);
  }
}

async function previewAsset(container, ctx, view, ms, assetId) {
  try {
    const entry = ms.entries.find((item) => item.asset_id === assetId) || {};
    const answer = await callMotion(ctx, 'asset_scene', {
      root: ms.root,
      asset_id: assetId,
      values_json: '{}',
    });
    if (answer?.preview_png) {
      ms.preview = `data:image/png;base64,${answer.preview_png}`;
      ms.status = `Preview for ${answer.name || entry.name || assetId} rendered on the host.`;
    } else if (answer?.png) {
      ms.preview = `data:image/png;base64,${answer.png}`;
      ms.status = `Preview rendered on the host.`;
    } else {
      ms.status = answer?.message || 'The host returned no preview.';
    }
  } catch (error) {
    ms.status = error.code ? `${error.code}: ${error.message}` : (error.message || 'Preview failed.');
  }
  paint(container, ctx, view, ms);
}

async function materializeAsset(container, ctx, view, ms, assetId) {
  const entry = ms.entries.find((item) => item.asset_id === assetId) || {};
  const output = motionClipPath(view, entry.name, assetId);
  ms.materializeStatus[assetId] = 'Rendering on the host…';
  paint(container, ctx, view, ms);
  try {
    const answer = await callMotion(ctx, 'materialize_asset', {
      root: ms.root,
      asset_id: assetId,
      values_json: '{}',
      output_path: output,
      frame_rate_numerator: Math.round(ctx.fpsOf(view)) || 30,
      frame_rate_denominator: 1,
      width: entry.canvas_width || 1920,
      height: entry.canvas_height || 1080,
    });
    if (answer?.succeeded === false) {
      throw Object.assign(new Error(answer.message || 'Materialization failed.'), { code: answer.code });
    }
    const outputPath = answer.output_path || output;
    const imported = await ctx.post('/api/media/import', { path: outputPath });
    if (imported?.succeeded === false) {
      throw Object.assign(new Error(imported.message || 'The rendered clip could not be imported.'), { code: imported.error_code });
    }
    ms.materializeStatus[assetId] = `Rendered ${answer.frame_count || ''} frames and imported to host media.`;
    view.mediaDirty = true;
    await (ctx.refreshMediaOnly || ctx.refreshProject)(view);
    ctx.toast('Motion clip rendered and imported.', 'success');
  } catch (error) {
    ms.materializeStatus[assetId] = error.code ? `${error.code}: ${error.message}` : (error.message || 'Render failed.');
    ctx.toast(error.message || 'Motion render failed.', 'error');
  }
  paint(container, ctx, view, ms);
}

async function materializeIllustration(container, ctx, view, ms) {
  if (ms.busy) return;
  const source = container.querySelector('#motion-source')?.value.trim();
  const rawOutput = container.querySelector('#motion-output')?.value.trim();
  const title = container.querySelector('#motion-title')?.value.trim() || 'Illustration';
  const width = Math.max(16, Math.round(Number(container.querySelector('#motion-width')?.value || 1920)));
  const height = Math.max(16, Math.round(Number(container.querySelector('#motion-height')?.value || 1080)));
  const fps = Math.max(1, Math.round(Number(container.querySelector('#motion-fps')?.value || 30)));
  if (!source) {
    ctx.toast('Name a host source file (for example /path/to/main.rs).', 'warn');
    return;
  }
  const output = rawOutput || `${baseExportDir(view)}/illustration.mp4`;
  ms.busy = true;
  ms.status = 'Building the illustration video on the host…';
  paint(container, ctx, view, ms);
  const status = container.querySelector('#motion-status');
  if (status) status.textContent = ms.status;
  try {
    const answer = await ctx.post('/api/motion/illustration', {
      source_path: source,
      destination_path: output,
      frame_rate_numerator: fps,
      frame_rate_denominator: 1,
      width,
      height,
      title,
    });
    if (answer?.succeeded === false) {
      throw Object.assign(new Error(answer.message || 'The host refused the illustration.'), { code: answer.error_code });
    }
    const outputPath = answer.destination_path || output;
    const imported = await ctx.post('/api/media/import', { path: outputPath });
    if (imported?.succeeded === false) {
      throw Object.assign(new Error(imported.message || 'The illustration could not be imported.'), { code: imported.error_code });
    }
    ms.status = `Illustration rendered (${answer.frame_count || 0} frames) and imported to host media.`;
    view.mediaDirty = true;
    await (ctx.refreshMediaOnly || ctx.refreshProject)(view);
    ctx.toast('Illustration video created and imported.', 'success');
  } catch (error) {
    ms.status = error.code ? `${error.code}: ${error.message}` : (error.message || 'Illustration failed.');
    ctx.toast(error.message || 'Illustration failed.', 'error');
  } finally {
    ms.busy = false;
    paint(container, ctx, view, ms);
  }
}

function paint(container, ctx, view, ms) {
  container.innerHTML = `<div class="panel-content" style="padding:0 4px">${panelHtml(ctx, view, ms)}</div>`;
}

function bind(container, ctx, view, ms) {
  if (container.dataset.motionBound === '1') return;
  container.dataset.motionBound = '1';
  container.addEventListener('click', async (event) => {
    const target = event.target.closest('[data-motion-action]');
    if (!target) return;
    const action = target.dataset.motionAction;
    if (action === 'refresh') await loadLibrary(container, ctx, view, ms);
    if (action === 'preview') await previewAsset(container, ctx, view, ms, target.dataset.assetId);
    if (action === 'materialize') await materializeAsset(container, ctx, view, ms, target.dataset.assetId);
    if (action === 'illustration') await materializeIllustration(container, ctx, view, ms);
    if (action === 'close-panel') {
      ctx.state.mobileLeftOpen = false;
      ctx.renderRoot();
    }
  });
}

function renderPanel(container, ctx, view) {
  const ms = viewState(ctx, view);
  paint(container, ctx, view, ms);
  bind(container, ctx, view, ms);
  if (!ms.loaded && !ms.loading) loadLibrary(container, ctx, view, ms, { repaint: false }).then(() => {
    if (container.isConnected) paint(container, ctx, view, ms);
  });
}

export { renderPanel };
