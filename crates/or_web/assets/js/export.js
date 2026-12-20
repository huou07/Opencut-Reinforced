/* Host export dialog: starts an export on OR Core, polls the host job, shows
 * bounded frame progress, cancels between frames and hands the finished host
 * file to the streaming device download. */
'use strict';

const PROFILES = [
  { id: 'mp4_h264_aac', label: 'MP4 · H.264 + AAC', detail: 'Broad delivery format (video + AAC 48 kHz stereo)', ext: '.mp4', quality: true },
  { id: 'matroska_ffv1_pcm_s16le', label: 'Matroska · FFV1 + PCM', detail: 'Lossless editable archive', ext: '.mkv', quality: false },
  { id: 'webm_vp9_opus', label: 'WebM · VP9 + Opus', detail: 'Smaller web delivery', ext: '.webm', quality: true },
  { id: 'prores_mov_pcm_s16le', label: 'QuickTime · ProRes + PCM', detail: 'Editing-house handoff', ext: '.mov', quality: false },
  { id: 'wav_pcm_s16le', label: 'WAV · PCM audio only', detail: '48 kHz stereo 16-bit stem', ext: '.wav', quality: false },
  { id: 'png_sequence', label: 'PNG sequence (folder)', detail: 'Lossless RGBA frames in a host folder; downloads as one ZIP', ext: '-frames', quality: false },
];

function defaultDestination(view, profileId) {
  const profile = PROFILES.find((entry) => entry.id === profileId) || PROFILES[0];
  const base = (view.path || '').replace(/\.orproj$/i, '');
  const name = (view.name || 'Export').replace(/[\\/:*?"<>|]/g, '_');
  if (base) return profile.id === 'png_sequence' ? `${base} ${name}${profile.ext}` : `${base}${profile.ext}`;
  return `/home/${name}${profile.ext}`;
}

function jobLabel(result) {
  if (!result) return '';
  if (!result.succeeded && !result.job) return result.message || result.error_code || 'Export could not start';
  const job = result.job;
  if (!job) return result.message || '';
  const state = String(job.state || '');
  if (state === 'succeeded') return 'Export finished on host';
  if (state === 'failed') return `Export failed: ${job.failure_message || result.message || job.failure_code || 'unknown error'}`;
  if (state === 'cancelled') return 'Export cancelled';
  if (state === 'queued') return 'Export queued on host';
  if (job.progress && job.progress.total) {
    const percent = Math.round((job.progress.completed / job.progress.total) * 100);
    return `Exporting ${percent}% (${job.progress.completed} / ${job.progress.total} frames)`;
  }
  return 'Export running on host…';
}

function openExportDialog(ctx) {
  const view = ctx.activeView();
  if (!view) {
    ctx.toast('Open a project before exporting.', 'warn');
    return;
  }
  const fps = ctx.fpsOf(view);
  const canvas = ctx.canvasOf(view);
  let profileId = 'mp4_h264_aac';
  let nodeRef = null;
  let polling = null;
  let currentJob = null;
  let destinationPath = defaultDestination(view, profileId);
  let busy = false;
  let finished = false;

  function footHtml() {
    return `<button class="button ghost" type="button" data-action="close-modal">Close</button>
      <button class="button" type="button" data-export-cancel ${currentJob ? '' : 'disabled'}>Cancel export</button>
      <button class="button primary" type="button" data-export-start>Start export</button>`;
  }

  function bodyHtml() {
    return `<div class="modal-kicker">Host rendering</div>
      <p><strong>${ctx.esc(view.name)}</strong> · ${canvas.width} × ${canvas.height} · ${Number(fps.toFixed(3))} fps · ${ctx.formatClock(view.duration)}</p>
      <div class="field"><span>Profile</span><select id="export-profile">${PROFILES.map((profile) => `<option value="${profile.id}" ${profile.id === profileId ? 'selected' : ''}>${ctx.esc(profile.label)}</option>`).join('')}</select></div>
      <div class="field-row">
        <div class="field"><span>Quality (lossy profiles)</span><select id="export-quality"><option value="quality">Quality</option><option value="speed">Speed</option></select></div>
        <div class="field"><span>Short side (0 = canvas)</span><input id="export-short-side" class="small-input" type="number" min="0" max="4320" step="2" value="0" /></div>
      </div>
      <div class="field"><span>Destination on host</span><input id="export-destination" type="text" value="${ctx.esc(destinationPath)}" autocomplete="off" /></div>
      <div class="note-box">The export writes on the host machine, not on this device. When it finishes, <strong>Download to this device</strong> streams it here.</div>
      <div class="progress-track" style="margin-top:12px"><div class="progress-bar" id="export-bar" style="width:0%"></div></div>
      <div class="progress-row"><span id="export-status">Ready</span><span id="export-detail"></span></div>
      <div id="export-download-row"></div>`;
  }

  function update() {
    if (!nodeRef) return;
    const status = nodeRef.querySelector('#export-status');
    const detail = nodeRef.querySelector('#export-detail');
    const bar = nodeRef.querySelector('#export-bar');
    const download = nodeRef.querySelector('#export-download-row');
    const startButton = nodeRef.querySelector('[data-export-start]');
    const cancelButton = nodeRef.querySelector('[data-export-cancel]');
    if (startButton) startButton.disabled = busy;
    if (cancelButton) cancelButton.disabled = !currentJob || ['succeeded', 'failed', 'cancelled'].includes(String(currentJob.state || ''));
    if (status) status.textContent = busy ? 'Starting export on host…' : (currentJob ? jobLabel({ succeeded: true, job: currentJob }) : 'Ready');
    if (detail) {
      if (currentJob?.detail) detail.textContent = currentJob.detail;
      else if (currentJob?.progress?.total) detail.textContent = `${currentJob.progress.completed} / ${currentJob.progress.total}`;
      else detail.textContent = '';
    }
    if (bar) {
      const percent = currentJob?.progress?.total
        ? Math.min(100, Math.round((currentJob.progress.completed / currentJob.progress.total) * 100))
        : (currentJob?.state === 'succeeded' ? 100 : 0);
      bar.style.width = `${percent}%`;
    }
    if (download) {
      if (finished && currentJob?.state === 'succeeded') {
        download.innerHTML = `<div class="note-box" style="margin-top:10px">Finished on host: <span class="host-paths" style="display:inline">${ctx.esc(destinationPath)}</span>
          <div style="margin-top:8px"><button class="button primary" type="button" data-export-download>${ctx.icon('download')} Download to this device</button></div></div>`;
      } else if (currentJob?.state === 'failed') {
        download.innerHTML = `<div class="note-box danger" style="margin-top:10px">${ctx.esc(currentJob.failure_message || currentJob.failure_code || 'The host refused the export.')}</div>`;
      } else {
        download.innerHTML = '';
      }
    }
  }

  async function pollOnce() {
    if (!currentJob) return;
    try {
      const reply = await ctx.post('/api/export/status', {
        kind: 'export',
        request: {
          operation: 'status',
          request: {
            project_id: view.project_id,
            project_instance_id: view.project_instance_id,
            job_id: currentJob.id,
          },
        },
      });
      const result = reply?.result ?? reply;
      if (result?.job) currentJob = result.job;
      if (result?.succeeded === false && result.error_code && result.error_code !== '') {
        currentJob = { ...currentJob, state: 'failed', failure_code: result.error_code, failure_message: result.message };
      }
      if (['succeeded', 'failed', 'cancelled'].includes(String(currentJob.state || ''))) {
        stopPolling();
        finished = String(currentJob.state) === 'succeeded';
        if (finished) {
          ctx.toast('Export finished on the host. Download it to this device when ready.', 'success', 5000);
        } else if (String(currentJob.state) === 'failed') {
          ctx.toast(jobLabel({ succeeded: true, job: currentJob }), 'error', 6000);
        }
      }
    } catch (error) {
      if (error?.code === 'WEB_SESSION_CLOSING' || error?.code === 'WEB_NO_PROJECT') {
        stopPolling();
        if (nodeRef?.querySelector('#export-status')) nodeRef.querySelector('#export-status').textContent = error.message;
      }
    }
    update();
  }
  function startPolling() {
    stopPolling();
    polling = setInterval(() => { pollOnce(); }, 600);
  }
  function stopPolling() {
    if (polling) clearInterval(polling);
    polling = null;
  }

  async function ensureProjectTiming() {
    let changed = false;
    if (!view.settings?.sequence_frame_rate) {
      await ctx.command('timeline.sequence.set_frame_rate', {
        sequence_frame_rate: { numerator: 30, denominator: 1 },
      });
      changed = true;
    }
    if (!view.settings?.sequence_canvas) {
      await ctx.command('timeline.sequence.set_canvas', {
        sequence_canvas: { width: 1920, height: 1080 },
      });
      changed = true;
    }
    if (changed) {
      await ctx.refreshProject(view);
      if (nodeRef?.querySelector('#export-status')) nodeRef.querySelector('#export-status').textContent = 'Set 1920×1080 30 fps sequence timing.';
    }
  }

  async function startExport() {
    if (busy) return;
    const destination = nodeRef?.querySelector('#export-destination')?.value.trim();
    if (!destination) {
      ctx.toast('Name a destination path on the host.', 'warn');
      return;
    }
    destinationPath = destination;
    profileId = nodeRef?.querySelector('#export-profile')?.value || profileId;
    const quality = nodeRef?.querySelector('#export-quality')?.value || 'quality';
    const shortSide = Number(nodeRef?.querySelector('#export-short-side')?.value || 0);
    busy = true;
    finished = false;
    currentJob = null;
    update();
    try {
      await ensureProjectTiming();
    } catch (error) {
      busy = false;
      update();
      ctx.toast(error.message || 'Sequence timing could not be set.', 'error');
      return;
    }
    const request = {
      project_id: view.project_id,
      project_instance_id: view.project_instance_id,
      expected_project_revision: view.revision,
      destination,
      profile: profileId,
      performance: { profile: 'automatic' },
    };
    if (PROFILES.find((profile) => profile.id === profileId)?.quality) request.quality = quality;
    if (shortSide > 0) request.short_side = Math.round(shortSide);
    try {
      const reply = await ctx.post('/api/export/start', {
        kind: 'export',
        request: { operation: 'start', request },
      });
      const result = reply?.result ?? reply;
      busy = false;
      if (!result?.succeeded) {
        if (nodeRef?.querySelector('#export-status')) nodeRef.querySelector('#export-status').textContent = `${result?.error_code || 'EXPORT_REFUSED'}: ${result?.message || ''}`;
        update();
        ctx.toast(result?.message || 'The host refused the export.', 'error');
        return;
      }
      currentJob = result.job;
      if (currentJob && !['succeeded', 'failed', 'cancelled'].includes(String(currentJob.state || ''))) {
        startPolling();
      } else if (String(currentJob?.state) === 'succeeded') {
        finished = true;
      }
      update();
    } catch (error) {
      busy = false;
      update();
      ctx.toast(error.message || 'Export could not start.', 'error');
    }
  }

  async function cancelExport() {
    if (!currentJob) return;
    try {
      const reply = await ctx.post('/api/export/cancel', {
        kind: 'export',
        request: {
          operation: 'cancel',
          request: {
            project_id: view.project_id,
            project_instance_id: view.project_instance_id,
            job_id: currentJob.id,
          },
        },
      });
      const result = reply?.result ?? reply;
      if (result?.job) currentJob = result.job;
      stopPolling();
      update();
      ctx.toast('Export cancelled on the host.', '', 2600);
    } catch (error) {
      ctx.toast(error.message || 'Cancel failed.', 'error');
    }
  }

  async function downloadResult() {
    let name = destinationPath.split('/').pop() || 'export';
    if (profileId === 'png_sequence') name = `${view.name || 'export'}-frames`;
    try {
      const files = await import('/js/files.js');
      files.openDownloadDialog(ctx, {
        url: `/api/export/download?path=${encodeURIComponent(destinationPath)}`,
        name,
        size: 0,
      });
    } catch {
      ctx.downloadToDevice(`/api/export/download?path=${encodeURIComponent(destinationPath)}`, name);
    }
  }

  ctx.showModal({
    title: 'Export Video',
    size: 'wide',
    html: bodyHtml(),
    foot: footHtml(),
    onMount: (node) => {
      nodeRef = node;
      node.querySelector('#export-profile')?.addEventListener('change', (event) => {
        profileId = event.target.value;
        const next = defaultDestination(view, profileId);
        const dest = node.querySelector('#export-destination');
        if (dest) dest.value = next;
        destinationPath = next;
      });
      node.querySelector('[data-export-start]')?.addEventListener('click', () => startExport());
      node.querySelector('[data-export-cancel]')?.addEventListener('click', () => cancelExport());
      node.querySelector('#export-download-row')?.addEventListener('click', (event) => {
        if (event.target.closest('[data-export-download]')) downloadResult();
      });
    },
    onAction: (action) => {
      if (action === 'close-modal') {
        stopPolling();
        ctx.closeModal();
      }
    },
  });
}

export { openExportDialog, PROFILES, defaultDestination, jobLabel };
