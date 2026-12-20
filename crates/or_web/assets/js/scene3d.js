/* Native 3D scene panel. A scene is an `or.scene3d/1` document stored with its
 * media; previews are rendered by the host's wgpu scene renderer, and adds and
 * updates travel through the canonical revision-checked host actions. */
'use strict';

const TEMPLATES = {
  box: () => ({
    format: 'or.scene3d/1', name: 'Box scene', width: 1920, height: 1080, fps: 30, duration_ms: 5000,
    environment: {
      sky_top: [0.03, 0.04, 0.12], sky_horizon: [0.28, 0.35, 0.55], ground_color: [0.06, 0.06, 0.07],
      sun_direction: [-0.3, 0.5, -0.8], sun_color: [1.0, 0.92, 0.78], sun_intensity: 3.0,
      ambient_intensity: 0.35, fog_color: [0.2, 0.24, 0.34], fog_density: 0.001, exposure: 1.0,
    },
    camera: {
      fov_degrees: 38, near: 0.1, far: 500,
      keyframes: [
        { at_ms: 0, position: [-4, 2.4, 5], target: [0, 0.8, 0], fov_degrees: 38, easing: 'ease_in_out' },
        { at_ms: 5000, position: [4, 2.4, 5], target: [0, 0.8, 0], fov_degrees: 38, easing: 'linear' },
      ],
    },
    objects: [{ id: 'box', kind: 'box', transform: { position: [0, 1, 0], rotation: [0, 0, 0], scale: [1.4, 1.4, 1.4] }, color: [0.78, 0.16, 0.14], metallic: 0.15, roughness: 0.45 }],
  }),
  sphere: () => {
    const scene = TEMPLATES.box();
    scene.name = 'Sphere scene';
    scene.objects = [{ id: 'sphere', kind: 'sphere', transform: { position: [0, 1.2, 0], rotation: [0, 0, 0], scale: [1.2, 1.2, 1.2] }, color: [0.12, 0.55, 0.78], metallic: 0.55, roughness: 0.2 }];
    return scene;
  },
  car: () => ({
    format: 'or.scene3d/1', name: 'Red sports car', width: 1920, height: 1080, fps: 30, duration_ms: 8000,
    environment: {
      sky_top: [0.03, 0.025, 0.12], sky_horizon: [1.05, 0.3, 0.08], ground_color: [0.06, 0.04, 0.05],
      sun_direction: [-0.24, 0.155, -1.0], sun_color: [1.0, 0.52, 0.2], sun_intensity: 5.2,
      ambient_intensity: 0.36, fog_color: [0.56, 0.2, 0.16], fog_density: 0.0015, exposure: 1.08,
    },
    camera: {
      fov_degrees: 38, near: 0.1, far: 2000,
      keyframes: [
        { at_ms: 0, position: [-6.4, 1.5, 1.4], target: [1.6, 0.8, 0.0], fov_degrees: 32, easing: 'ease_in_out' },
        { at_ms: 8000, position: [-4.5, 1.6, -6.2], target: [1.6, 0.8, -0.2], fov_degrees: 38, easing: 'linear' },
      ],
    },
    objects: [
      { id: 'road', kind: 'road', transform: { position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1] }, color: [0.085, 0.085, 0.1], metallic: 0, roughness: 0.86, params: { lanes: 2, length: 360, width: 15 } },
      { id: 'car', kind: 'model', model: 'sports-car-cc0.glb', transform: { position: [1.6, 0.78, 0], rotation: [0, 180, 0], scale: [1.85, 1.85, 1.85] }, color: [0.78, 0.03, 0.035], metallic: 0.7, roughness: 0.28, motion: { kind: 'drive', speed: 0, distance: 0, axis: [0, 0, -1], loop_motion: false } },
      { id: 'scenery', kind: 'scenery', transform: { position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1] }, color: [0.16, 0.1, 0.12], metallic: 0, roughness: 0.9, params: { buildings: 14, seed: 11, trees: 44 } },
    ],
  }),
};

function viewState(ctx, view) {
  const rootState = ctx.moduleState('scene3dPanel', { views: new Map() });
  let ms = rootState.views.get(view.key);
  if (!ms) {
    ms = { editMediaId: null, draft: null, previewUrl: '', status: '', busy: false, previewTimer: null, timeMs: 0, draftSourceId: null };
    rootState.views.set(view.key, ms);
  }
  return ms;
}

function clone(value) { return JSON.parse(JSON.stringify(value)); }
function scene3dItems(view) { return view.media.filter((item) => item.source?.kind === 'scene3d'); }
function parseScene(item) {
  if (!item?.source?.scene) return null;
  try { return JSON.parse(item.source.scene); } catch { return null; }
}
function escapeText(value) {
  return String(value ?? '').replace(/[&<>"']/g, (ch) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[ch]);
}
function escapeAttr(value) { return escapeText(value).replace(/\n/g, '&#10;'); }

function numberInput(ctx, label, value, attrs, step = '0.1') {
  return `<div class="field"><span>${label}</span><input class="small-input" type="number" step="${step}" ${attrs} value="${Number(value ?? 0)}" /></div>`;
}
function vec3Inputs(label, values, kind, index) {
  const v = Array.isArray(values) ? values : [0, 0, 0];
  return `<div class="field"><span>${label}</span><div class="field-row three">
    ${[0, 1, 2].map((axis) => `<input class="small-input" type="number" step="0.1" data-s3d-obj="${index}" data-s3d-field="${kind}" data-s3d-axis="${axis}" value="${Number(v[axis] ?? 0)}" aria-label="${label} ${'XYZ'[axis]}" />`).join('')}
  </div></div>`;
}

function editorHtml(ctx, view, ms) {
  const scene = ms.draft;
  const editing = Boolean(ms.editMediaId);
  const env = scene.environment || {};
  const camera = scene.camera || {};
  const keyframes = camera.keyframes || [];
  const objects = scene.objects || [];
  const previewSrc = ms.previewUrl || '';
  return `<div class="panel-section-title">${editing ? 'Edit 3D scene' : 'New 3D scene'}</div>
    <div class="field"><span>Scene name</span><input class="small-input" type="text" data-s3d-scene="name" value="${escapeAttr(scene.name || '')}" /></div>
    <div class="field-row">
      <div class="field"><span>Duration (ms)</span><input class="small-input" type="number" min="100" step="100" data-s3d-scene="duration_ms" value="${Number(scene.duration_ms || 5000)}" /></div>
      <div class="field"><span>Frame rate</span><input class="small-input" type="number" min="1" max="120" step="1" data-s3d-scene="fps" value="${Number(scene.fps || 30)}" /></div>
    </div>
    ${previewSrc ? `<img class="scene-preview" id="s3d-preview" alt="3D scene preview" src="${previewSrc}" />` : `<div class="scene-preview" id="s3d-preview" style="display:grid;place-items:center;color:var(--text-muted);font-size:11px">No preview yet</div>`}
    <div class="chip-row" style="margin-bottom:10px">
      <button class="button small" type="button" data-s3d-action="preview">${ctx.icon('refresh')} Render preview</button>
      <button class="button small primary" type="button" data-s3d-action="save">${editing ? 'Update scene' : 'Add to project'}</button>
      <button class="button small ghost" type="button" data-s3d-action="reset">${editing ? 'Reload from file' : 'Start over'}</button>
    </div>
    <div class="note-box" id="s3d-status">${escapeText(ms.status || (editing ? 'Editing a scene stored with this project. Update creates an undoable project revision.' : 'Preview and save run on the host. Model paths are relative to the project folder.'))}</div>
    <div class="panel-section-title">Environment &amp; lighting</div>
    <div class="field-row">
      ${numberInput(ctx, 'Sun intensity', env.sun_intensity, 'data-s3d-env="sun_intensity"')}
      ${numberInput(ctx, 'Ambient', env.ambient_intensity, 'data-s3d-env="ambient_intensity"')}
    </div>
    <div class="field-row">
      ${numberInput(ctx, 'Fog density', env.fog_density, 'data-s3d-env="fog_density"', '0.0001')}
      ${numberInput(ctx, 'Exposure', env.exposure, 'data-s3d-env="exposure"', '0.05')}
    </div>
    <div class="panel-section-title">Camera</div>
    <div class="field-row">
      ${numberInput(ctx, 'FOV °', camera.fov_degrees, 'data-s3d-camera="fov_degrees"', '0.5')}
      ${numberInput(ctx, 'Time (ms)', ms.timeMs, 'data-s3d-time="1"', '100')}
    </div>
    <div id="s3d-keyframes">
      ${keyframes.map((key, index) => `<div class="object-card" data-s3d-kf="${index}">
        <div class="object-head"><span class="grow">Keyframe ${index + 1} · ${Number(key.at_ms || 0)} ms</span><button class="icon-button" type="button" data-s3d-action="remove-keyframe" data-index="${index}" title="Remove keyframe" aria-label="Remove keyframe">${ctx.icon('close')}</button></div>
        <div class="field-row">
          <div class="field"><span>At (ms)</span><input class="small-input" type="number" min="0" step="100" data-s3d-kf-field="at_ms" data-index="${index}" value="${Number(key.at_ms || 0)}" /></div>
          <div class="field"><span>FOV °</span><input class="small-input" type="number" step="0.5" data-s3d-kf-field="fov_degrees" data-index="${index}" value="${Number(key.fov_degrees ?? camera.fov_degrees ?? 38)}" /></div>
        </div>
        <div class="field"><span>Position</span><div class="field-row three">
          ${[0, 1, 2].map((axis) => `<input class="small-input" type="number" step="0.1" data-s3d-kf-field="position" data-index="${index}" data-axis="${axis}" value="${Number(key.position?.[axis] ?? 0)}" aria-label="Position ${'XYZ'[axis]}" />`).join('')}
        </div></div>
        <div class="field"><span>Target</span><div class="field-row three">
          ${[0, 1, 2].map((axis) => `<input class="small-input" type="number" step="0.1" data-s3d-kf-field="target" data-index="${index}" data-axis="${axis}" value="${Number(key.target?.[axis] ?? 0)}" aria-label="Target ${'XYZ'[axis]}" />`).join('')}
        </div></div>
        <div class="field"><span>Easing</span><select class="small-input" data-s3d-kf-field="easing" data-index="${index}">
          ${['linear', 'ease_in', 'ease_out', 'ease_in_out'].map((name) => `<option value="${name}" ${(key.easing || 'linear') === name ? 'selected' : ''}>${name}</option>`).join('')}
        </select></div>
      </div>`).join('') || '<div class="empty-state">No camera keyframes.</div>'}
      <button class="button small block" type="button" data-s3d-action="add-keyframe">+ Add camera keyframe</button>
    </div>
    <div class="panel-section-title">Objects</div>
    ${objects.map((object, index) => `<div class="object-card">
      <div class="object-head"><span class="grow">${escapeText(object.id || 'object')} · ${escapeText(object.kind || 'box')}${object.model ? ` · ${escapeText(object.model)}` : ''}</span><button class="icon-button" type="button" data-s3d-action="remove-object" data-index="${index}" title="Remove object" aria-label="Remove object">${ctx.icon('close')}</button></div>
      <div class="field"><span>ID</span><input class="small-input" type="text" data-s3d-obj="${index}" data-s3d-field="id" value="${escapeAttr(object.id || '')}" /></div>
      <div class="field"><span>Kind</span><select class="small-input" data-s3d-obj="${index}" data-s3d-field="kind">
        ${['box', 'sphere', 'cylinder', 'cone', 'car', 'road', 'scenery', 'tree', 'mountain', 'building', 'model'].map((kind) => `<option value="${kind}" ${object.kind === kind ? 'selected' : ''}>${kind}</option>`).join('')}
      </select></div>
      ${object.kind === 'model' ? `<div class="field"><span>Model (.glb/.gltf relative)</span><input class="small-input" type="text" data-s3d-obj="${index}" data-s3d-field="model" value="${escapeAttr(object.model || '')}" /></div>` : ''}
      ${vec3Inputs('Position', object.transform?.position, 'position', index)}
      ${vec3Inputs('Rotation', object.transform?.rotation, 'rotation', index)}
      ${vec3Inputs('Scale', object.transform?.scale, 'scale', index)}
      <div class="field"><span>Colour</span><div class="field-row three">
        ${[0, 1, 2].map((axis) => `<input class="small-input" type="number" min="0" max="1" step="0.02" data-s3d-obj="${index}" data-s3d-field="color" data-s3d-axis="${axis}" value="${Number(object.color?.[axis] ?? 0.8)}" aria-label="Colour ${'RGB'[axis]}" />`).join('')}
      </div></div>
      <div class="field-row">
        ${numberInput(ctx, 'Metallic', object.metallic ?? 0, `data-s3d-obj="${index}" data-s3d-field="metallic"`, '0.05')}
        ${numberInput(ctx, 'Roughness', object.roughness ?? 0.5, `data-s3d-obj="${index}" data-s3d-field="roughness"`, '0.05')}
      </div>
      ${object.motion ? `<div class="field-row">
        <div class="field"><span>Motion</span><select class="small-input" data-s3d-obj="${index}" data-s3d-field="motion_kind">${['drive', 'spin', 'pulse', 'wave', 'static'].map((name) => `<option value="${name}" ${object.motion.kind === name ? 'selected' : ''}>${name}</option>`).join('')}</select></div>
        ${numberInput(ctx, 'Speed', object.motion.speed ?? 0, `data-s3d-obj="${index}" data-s3d-field="motion_speed"`, '0.1')}
      </div>` : ''}
    </div>`).join('') || '<div class="empty-state">Add an object to the scene.</div>'}
    <div class="left-actions">
      <button class="button small" type="button" data-s3d-action="add-object" data-kind="box">+ Box</button>
      <button class="button small" type="button" data-s3d-action="add-object" data-kind="sphere">+ Sphere</button>
      <button class="button small" type="button" data-s3d-action="add-object" data-kind="model">+ Model</button>
      <button class="button small" type="button" data-s3d-action="add-object" data-kind="car">+ Car</button>
    </div>`;
}

function listHtml(ctx, view, ms) {
  const items = scene3dItems(view);
  const rows = items.length
    ? items.map((item) => `<div class="list-row">
        <div class="row-main"><div class="row-title">${ctx.esc(ctx.mediaName(item))}</div><div class="row-sub">${ctx.esc(ctx.mediaDetails(item))}</div></div>
        <button class="button small ${ms.editMediaId === item.id ? 'primary' : ''}" type="button" data-s3d-action="edit-media" data-media-id="${escapeAttr(item.id)}">${ms.editMediaId === item.id ? 'Editing' : 'Edit'}</button>
        <button class="button small ghost" type="button" data-s3d-action="add-to-timeline" data-media-id="${escapeAttr(item.id)}" title="Add to timeline">${ctx.icon('plus')}</button>
      </div>`).join('')
    : '<div class="empty-state">No 3D scene media in this project yet.</div>';
  return `<div class="panel-section-title">3D scene media</div>${rows}
    <div class="panel-section-title">Create a new scene</div>
    <div class="quick-grid" style="padding:0">
      <button class="quick-tile" type="button" data-s3d-action="template" data-template="car"><span>Red sports car</span><span class="sub">Road, car model and sunset</span></button>
      <button class="quick-tile" type="button" data-s3d-action="template" data-template="box"><span>Box scene</span><span class="sub">Lit cube and camera move</span></button>
      <button class="quick-tile" type="button" data-s3d-action="template" data-template="sphere"><span>Sphere scene</span><span class="sub">Metallic sphere on a move</span></button>
      <button class="quick-tile" type="button" data-s3d-action="template" data-template="box"><span>Blank scene</span><span class="sub">Empty ground and lighting</span></button>
    </div>
    <p class="panel-help">Templates are real editable <code>or.scene3d/1</code> documents. Preview uses the host's native renderer; export and preview read the same scene file.</p>`;
}

function paint(container, ctx, view, ms, intro = '') {
  container.innerHTML = `<div class="panel-content" style="padding:0 4px">${intro}${ms.draft ? editorHtml(ctx, view, ms) : listHtml(ctx, view, ms)}</div>`;
}

async function renderPreview(container, ctx, view, ms) {
  if (!ms.draft) return;
  ms.status = 'Rendering preview on the host…';
  const status = container.querySelector('#s3d-status');
  if (status) status.textContent = ms.status;
  try {
    const sceneJson = JSON.stringify(ms.draft);
    const duration = Number(ms.draft.duration_ms || 5000);
    const time = Math.min(Math.max(0, Number(ms.timeMs) || Math.round(view.playhead * 1000)), Math.max(0, duration - 1));
    const answer = await ctx.post('/api/3d/scene/preview', {
      scene: sceneJson,
      time_ms: time,
      width: 480,
      height: 270,
    });
    if (answer?.png_base64) {
      ms.previewUrl = `data:image/png;base64,${answer.png_base64}`;
      let img = container.querySelector('#s3d-preview');
      if (img && img.tagName !== 'IMG') {
        const replacement = document.createElement('img');
        replacement.className = 'scene-preview';
        replacement.id = 's3d-preview';
        replacement.alt = '3D scene preview';
        img.replaceWith(replacement);
        img = replacement;
      }
      if (img) img.src = ms.previewUrl;
      ms.status = `Preview rendered at ${time} ms by the host.`;
    } else {
      ms.status = answer?.message || 'The host returned no preview image.';
    }
  } catch (error) {
    ms.status = error.code ? `${error.code}: ${error.message}` : (error.message || 'Preview failed.');
  }
  const status2 = container.querySelector('#s3d-status');
  if (status2) status2.textContent = ms.status;
}

function schedulePreview(container, ctx, view, ms) {
  if (ms.previewTimer) clearTimeout(ms.previewTimer);
  ms.previewTimer = setTimeout(() => {
    ms.previewTimer = null;
    renderPreview(container, ctx, view, ms);
  }, 500);
}

async function saveScene(container, ctx, view, ms) {
  if (!ms.draft || ms.busy) return;
  ms.busy = true;
  ms.status = 'Sending the scene to the host…';
  const status = container.querySelector('#s3d-status');
  if (status) status.textContent = ms.status;
  try {
    const sceneJson = JSON.stringify(ms.draft);
    let answer;
    if (ms.editMediaId) {
      answer = await ctx.post('/api/3d/scene/update', {
        project_id: view.project_id,
        project_instance_id: view.project_instance_id,
        expected_revision: view.revision,
        media_id: ms.editMediaId,
        scene: sceneJson,
      });
    } else {
      answer = await ctx.post('/api/3d/scene/add', {
        project_id: view.project_id,
        project_instance_id: view.project_instance_id,
        expected_revision: view.revision,
        scene: sceneJson,
      });
    }
    if (answer?.succeeded === false || answer?.error_code) {
      throw Object.assign(new Error(answer.message || 'The host refused the scene.'), { code: answer.error_code });
    }
    if (!ms.editMediaId && answer?.media_id) ms.editMediaId = answer.media_id;
    ms.status = ms.editMediaId ? 'Scene saved through the host project revision.' : 'Scene added to the project.';
    if (ms.editMediaId) view.selectedMediaId = ms.editMediaId;
    view.mediaDirty = true;
    await (ctx.refreshMediaOnly || ctx.refreshProject)(view);
    ctx.toast(ms.status, 'success', 2600);
  } catch (error) {
    ms.status = error.code ? `${error.code}: ${error.message}` : (error.message || 'Scene save failed.');
    const status2 = container.querySelector('#s3d-status');
    if (status2) status2.textContent = ms.status;
    ctx.toast(error.message || 'Scene save failed.', 'error');
  } finally {
    ms.busy = false;
  }
}

function bind(container, ctx, view, ms) {
  if (container.dataset.s3dBound === '1') return;
  container.dataset.s3dBound = '1';
  container.addEventListener('click', async (event) => {
    const target = event.target.closest('[data-s3d-action]');
    if (!target) return;
    const action = target.dataset.s3dAction;
    if (action === 'template') {
      const template = TEMPLATES[target.dataset.template] || TEMPLATES.box;
      ms.draft = template();
      ms.editMediaId = null;
      ms.previewUrl = '';
      ms.draftSourceId = null;
      ms.status = '';
      paint(container, ctx, view, ms);
      renderPreview(container, ctx, view, ms);
      return;
    }
    if (action === 'edit-media') {
      const item = ctx.getMedia(view, target.dataset.mediaId);
      const scene = parseScene(item);
      if (!scene) {
        ctx.toast('That scene media has no readable scene document.', 'error');
        return;
      }
      ms.draft = clone(scene);
      ms.editMediaId = item.id;
      ms.draftSourceId = item.id;
      ms.previewUrl = '';
      ms.status = '';
      paint(container, ctx, view, ms);
      renderPreview(container, ctx, view, ms);
      return;
    }
    if (action === 'add-to-timeline' && ctx.addMediaToTimeline) {
      await ctx.addMediaToTimeline(target.dataset.mediaId);
      return;
    }
    if (action === 'preview') {
      await renderPreview(container, ctx, view, ms);
      return;
    }
    if (action === 'save') {
      await saveScene(container, ctx, view, ms);
      return;
    }
    if (action === 'reset') {
      if (ms.editMediaId) {
        const item = ctx.getMedia(view, ms.editMediaId);
        const scene = parseScene(item);
        if (scene) {
          ms.draft = clone(scene);
          ms.previewUrl = '';
          ms.status = 'Reloaded the stored scene.';
          paint(container, ctx, view, ms);
        }
      } else {
        ms.draft = null;
        ms.previewUrl = '';
        ms.status = '';
        paint(container, ctx, view, ms);
      }
      return;
    }
    if (action === 'add-keyframe' && ms.draft) {
      ms.draft.camera = ms.draft.camera || { fov_degrees: 38, near: 0.1, far: 2000, keyframes: [] };
      ms.draft.camera.keyframes = ms.draft.camera.keyframes || [];
      const last = ms.draft.camera.keyframes[ms.draft.camera.keyframes.length - 1];
      const at = Math.min(Number(ms.draft.duration_ms || 5000), Number(last?.at_ms || 0) + 1000);
      ms.draft.camera.keyframes.push({
        at_ms: at,
        position: last ? [...last.position] : [-4, 2, 5],
        target: last ? [...last.target] : [0, 1, 0],
        fov_degrees: last?.fov_degrees ?? ms.draft.camera.fov_degrees ?? 38,
        easing: 'ease_in_out',
      });
      paint(container, ctx, view, ms);
      schedulePreview(container, ctx, view, ms);
      return;
    }
    if (action === 'remove-keyframe' && ms.draft) {
      ms.draft.camera?.keyframes?.splice(Number(target.dataset.index), 1);
      paint(container, ctx, view, ms);
      schedulePreview(container, ctx, view, ms);
      return;
    }
    if (action === 'add-object' && ms.draft) {
      ms.draft.objects = ms.draft.objects || [];
      const kind = target.dataset.kind || 'box';
      const index = ms.draft.objects.length + 1;
      ms.draft.objects.push({
        id: `${kind}-${index}`,
        kind,
        ...(kind === 'model' ? { model: 'sports-car-cc0.glb' } : {}),
        transform: { position: [index, 1, 0], rotation: [0, 0, 0], scale: [1, 1, 1] },
        color: [0.65, 0.3, 0.2],
        metallic: 0.2,
        roughness: 0.5,
      });
      paint(container, ctx, view, ms);
      schedulePreview(container, ctx, view, ms);
      return;
    }
    if (action === 'remove-object' && ms.draft) {
      ms.draft.objects?.splice(Number(target.dataset.index), 1);
      paint(container, ctx, view, ms);
      schedulePreview(container, ctx, view, ms);
      return;
    }
    if (action === 'close-panel') {
      ctx.state.mobileLeftOpen = false;
      ctx.renderRoot();
    }
  });

  const handleEdit = (event) => {
    const target = event.target;
    if (!target || !ms.draft || !(target instanceof HTMLElement)) return;
    if (target.dataset.s3dScene) {
      const field = target.dataset.s3dScene;
      const value = field === 'name' ? target.value : Number(target.value);
      if (field === 'name' || Number.isFinite(value)) ms.draft[field] = value;
      schedulePreview(container, ctx, view, ms);
      return;
    }
    if (target.dataset.s3dEnv) {
      const value = Number(target.value);
      if (!Number.isFinite(value)) return;
      ms.draft.environment = ms.draft.environment || {};
      ms.draft.environment[target.dataset.s3dEnv] = value;
      schedulePreview(container, ctx, view, ms);
      return;
    }
    if (target.dataset.s3dCamera) {
      const value = Number(target.value);
      if (!Number.isFinite(value)) return;
      ms.draft.camera = ms.draft.camera || { near: 0.1, far: 2000, keyframes: [] };
      ms.draft.camera[target.dataset.s3dCamera] = value;
      schedulePreview(container, ctx, view, ms);
      return;
    }
    if (target.dataset.s3dTime) {
      ms.timeMs = Math.max(0, Number(target.value) || 0);
      schedulePreview(container, ctx, view, ms);
      return;
    }
    if (target.dataset.s3dKfField) {
      const index = Number(target.dataset.index);
      const key = ms.draft.camera?.keyframes?.[index];
      if (!key) return;
      const field = target.dataset.s3dKfField;
      if (field === 'at_ms' || field === 'fov_degrees') {
        const value = Number(target.value);
        if (Number.isFinite(value)) key[field] = value;
      } else if (field === 'easing') {
        key.easing = target.value;
      } else if (field === 'position' || field === 'target') {
        const axis = Number(target.dataset.axis);
        const value = Number(target.value);
        if (!Number.isFinite(value)) return;
        key[field] = Array.isArray(key[field]) ? key[field] : [0, 0, 0];
        key[field][axis] = value;
      }
      schedulePreview(container, ctx, view, ms);
      return;
    }
    if (target.dataset.s3dObj) {
      const index = Number(target.dataset.s3dObj);
      const object = ms.draft.objects?.[index];
      if (!object) return;
      const field = target.dataset.s3dField;
      if (field === 'id') object.id = target.value;
      else if (field === 'kind') { object.kind = target.value; paint(container, ctx, view, ms); }
      else if (field === 'model') object.model = target.value;
      else if (field === 'position' || field === 'rotation' || field === 'scale') {
        const axis = Number(target.dataset.s3dAxis);
        const value = Number(target.value);
        if (!Number.isFinite(value)) return;
        object.transform = object.transform || { position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1] };
        object.transform[field] = Array.isArray(object.transform[field]) ? object.transform[field] : (field === 'scale' ? [1, 1, 1] : [0, 0, 0]);
        object.transform[field][axis] = value;
      } else if (field === 'color') {
        const axis = Number(target.dataset.s3dAxis);
        const value = Number(target.value);
        if (!Number.isFinite(value)) return;
        object.color = Array.isArray(object.color) ? object.color : [0.8, 0.8, 0.8];
        object.color[axis] = Math.max(0, Math.min(1, value));
      } else if (field === 'metallic' || field === 'roughness') {
        const value = Number(target.value);
        if (Number.isFinite(value)) object[field] = Math.max(0, Math.min(1, value));
      } else if (field === 'motion_kind') {
        object.motion = object.motion || { kind: 'drive', speed: 0, distance: 0, axis: [0, 0, -1], loop_motion: false };
        object.motion.kind = target.value;
      } else if (field === 'motion_speed') {
        object.motion = object.motion || { kind: 'drive', speed: 0, distance: 0, axis: [0, 0, -1], loop_motion: false };
        object.motion.speed = Number(target.value) || 0;
      }
      schedulePreview(container, ctx, view, ms);
    }
  };
  container.addEventListener('input', handleEdit);
  container.addEventListener('change', handleEdit);
}

function renderPanel(container, ctx, view) {
  const ms = viewState(ctx, view);
  const selected = ctx.selectedClip(view);
  const selectedItem = selected ? ctx.getMedia(view, selected.clip.content?.media_id) : null;
  if (!ms.draft && selectedItem?.source?.kind === 'scene3d') {
    ms.draft = clone(parseScene(selectedItem));
    ms.editMediaId = selectedItem.id;
    ms.draftSourceId = selectedItem.id;
  }
  paint(container, ctx, view, ms);
  bind(container, ctx, view, ms);
}

export { renderPanel, TEMPLATES };
