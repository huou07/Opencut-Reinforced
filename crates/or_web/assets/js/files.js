/* Host storage vs this device: browsing the permitted host roots, uploading
 * device files through chunked resumable sessions with SHA-256 verification,
 * and streaming host exports back to this device with progress and resume. */
'use strict';

class Sha256 {
  constructor() {
    this.h = new Uint32Array([
      0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
      0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ]);
    this.k = new Uint32Array([
      0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
      0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
      0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
      0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
      0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
      0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
      0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
      0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ]);
    this.w = new Uint32Array(64);
    this.buf = new Uint8Array(64);
    this.bufLen = 0;
    this.bytes = 0;
  }
  _compress(data, offset) {
    const w = this.w;
    for (let i = 0; i < 16; i += 1) {
      const j = offset + i * 4;
      w[i] = ((data[j] << 24) | (data[j + 1] << 16) | (data[j + 2] << 8) | data[j + 3]) >>> 0;
    }
    for (let i = 16; i < 64; i += 1) {
      const s0 = ((w[i - 15] >>> 7) | (w[i - 15] << 25)) ^ ((w[i - 15] >>> 18) | (w[i - 15] << 14)) ^ (w[i - 15] >>> 3);
      const s1 = ((w[i - 2] >>> 17) | (w[i - 2] << 15)) ^ ((w[i - 2] >>> 19) | (w[i - 2] << 13)) ^ (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
    }
    let a = this.h[0], b = this.h[1], c = this.h[2], d = this.h[3];
    let e = this.h[4], f = this.h[5], g = this.h[6], h = this.h[7];
    for (let i = 0; i < 64; i += 1) {
      const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
      const ch = (e & f) ^ (~e & g);
      const t1 = (h + S1 + ch + this.k[i] + w[i]) >>> 0;
      const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const t2 = (S0 + maj) >>> 0;
      h = g; g = f; f = e; e = (d + t1) >>> 0;
      d = c; c = b; b = a; a = (t1 + t2) >>> 0;
    }
    this.h[0] = (this.h[0] + a) >>> 0; this.h[1] = (this.h[1] + b) >>> 0;
    this.h[2] = (this.h[2] + c) >>> 0; this.h[3] = (this.h[3] + d) >>> 0;
    this.h[4] = (this.h[4] + e) >>> 0; this.h[5] = (this.h[5] + f) >>> 0;
    this.h[6] = (this.h[6] + g) >>> 0; this.h[7] = (this.h[7] + h) >>> 0;
  }
  update(input) {
    const data = input instanceof Uint8Array ? input : new Uint8Array(input);
    this.bytes += data.length;
    let offset = 0;
    if (this.bufLen > 0) {
      const need = Math.min(64 - this.bufLen, data.length);
      this.buf.set(data.subarray(0, need), this.bufLen);
      this.bufLen += need;
      offset = need;
      if (this.bufLen === 64) {
        this._compress(this.buf, 0);
        this.bufLen = 0;
      }
    }
    while (offset + 64 <= data.length) {
      this._compress(data, offset);
      offset += 64;
    }
    if (offset < data.length) {
      this.buf.set(data.subarray(offset), 0);
      this.bufLen = data.length - offset;
    }
  }
  hex() {
    const totalBits = this.bytes * 8;
    const padLen = this.bufLen < 56 ? 56 - this.bufLen : 120 - this.bufLen;
    const tail = new Uint8Array(padLen + 8);
    tail[0] = 0x80;
    const view = new DataView(tail.buffer);
    view.setUint32(padLen, Math.floor(totalBits / 0x100000000));
    view.setUint32(padLen + 4, totalBits >>> 0);
    const savedBytes = this.bytes;
    this.hexTail = tail;
    const savedBuf = this.buf.slice();
    const savedBufLen = this.bufLen;
    this.update(tail);
    this.bytes = savedBytes;
    const out = [...this.h].map((word) => word.toString(16).padStart(8, '0')).join('');
    this.buf = savedBuf;
    this.bufLen = savedBufLen;
    return out;
  }
}

function formatBytes(value) {
  const bytes = Number(value) || 0;
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}
function formatDate(ms) {
  if (!ms) return '—';
  try { return new Date(ms).toLocaleString(); } catch { return '—'; }
}

function uploadKindForName(name) {
  return name.toLowerCase().endsWith('.orproj') ? 'project' : 'media';
}

function createUploadQueue(ctx, listEl, { onJobDone } = {}) {
  const jobs = [];
  let activeCount = 0;
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

  // The Files page is re-rendered by workspace events, so the element captured
  // when the queue was made can be detached while a file chooser is open. Draw
  // into the current queue element instead of the one that has gone away.
  function liveList() {
    return document.getElementById('upload-queue') || listEl;
  }

  function render() {
    listEl = liveList();
    if (!listEl) return;
    if (!jobs.length) {
      listEl.innerHTML = '<div class="empty-state">No uploads yet. Choose files on this device to upload them to host storage.</div>';
      return;
    }
    listEl.innerHTML = jobs.map((job) => {
      const percent = job.size ? Math.min(100, Math.round((job.received / job.size) * 100)) : 0;
      const kindLabel = job.kind === 'project' ? 'Project (.orproj) → Host projects' : 'Media → Host project';
      let stateText = '';
      if (job.status === 'queued') stateText = 'Waiting';
      if (job.status === 'starting') stateText = 'Starting upload session…';
      if (job.status === 'uploading') stateText = `Uploading ${percent}% · ${formatBytes(job.received)} of ${formatBytes(job.size)}`;
      if (job.status === 'finishing') stateText = 'Verifying size and SHA-256 on the host…';
      if (job.status === 'done') stateText = job.result?.kind === 'project'
        ? `Uploaded and opened on host: ${job.result.path}`
        : `Uploaded and imported on host${job.result?.path ? `: ${job.result.path}` : ''}`;
      if (job.status === 'cancelled') stateText = 'Cancelled';
      if (job.status === 'error') stateText = job.error || 'Upload failed';
      return `<div class="upload-row" data-job-id="${ctx.esc(job.id)}">
        <div class="upload-name"><span>${ctx.esc(job.name)}</span><span class="hint">${ctx.esc(kindLabel)}</span></div>
        <div class="progress-track"><div class="progress-bar" style="width:${job.status === 'done' ? 100 : percent}%"></div></div>
        <div class="progress-row"><span class="${job.status === 'error' ? 'error' : ''}">${ctx.esc(stateText)}</span><span>${formatBytes(job.received)} / ${formatBytes(job.size)}</span></div>
        <div class="upload-actions">
          ${['uploading', 'starting', 'finishing'].includes(job.status)
            ? `<button class="button small" type="button" data-upload-action="cancel" data-job="${ctx.esc(job.id)}">Cancel</button>`
            : ''}
          ${['error', 'cancelled'].includes(job.status)
            ? `<button class="button small" type="button" data-upload-action="retry" data-job="${ctx.esc(job.id)}">Retry</button>
               <button class="button small ghost" type="button" data-upload-action="dismiss" data-job="${ctx.esc(job.id)}">Dismiss</button>`
            : ''}
          ${job.status === 'done' ? `<button class="button small ghost" type="button" data-upload-action="dismiss" data-job="${ctx.esc(job.id)}">Dismiss</button>` : ''}
        </div>
      </div>`;
    }).join('');
  }

  async function runJob(job) {
    if (job.cancelled) return;
    job.status = 'starting';
    job.error = '';
    job.abort = new AbortController();
    render();
    try {
      if (job.uploadId && job.retryExisting) {
        job.retryExisting = false;
        try {
          await ctx.post(`/api/uploads/${job.uploadId}/retry`, {});
          job.received = 0;
        } catch {
          job.uploadId = null;
        }
      }
      if (job.uploadId && !job.retryExisting) {
        try {
          const status = await ctx.get(`/api/uploads/${job.uploadId}`);
          job.received = Number(status.received) || 0;
          job.chunkSize = Number(status.chunk_size) || job.chunkSize || 1024 * 1024;
        } catch {
          job.uploadId = null;
        }
      }
      if (!job.uploadId) {
        const session = await ctx.post('/api/uploads/start', {
          name: job.name,
          size: job.size,
          kind: job.kind,
        });
        job.uploadId = session.upload_id;
        job.chunkSize = session.chunk_size || 1024 * 1024;
        job.received = session.received || 0;
      }
      job.status = 'uploading';
      render();
      const hasher = new Sha256();
      if (job.received > 0) {
        const prefix = await job.file.slice(0, job.received).arrayBuffer();
        hasher.update(new Uint8Array(prefix));
      }
      while (job.received < job.size) {
        if (job.cancelled) {
          await ctx.post(`/api/uploads/${job.uploadId}/cancel`, {}).catch(() => {});
          return;
        }
        const offset = job.received;
        const end = Math.min(job.size, offset + job.chunkSize);
        const chunk = await job.file.slice(offset, end).arrayBuffer();
        let attempt = 0;
        for (;;) {
          if (job.cancelled) return;
          try {
            const response = await fetch(`/api/uploads/${job.uploadId}/chunk?offset=${offset}`, {
              method: 'PUT',
              headers: {
                'Content-Type': 'application/octet-stream',
                ...(ctx.state.lowData ? { 'X-OR-Low-Data': '1' } : {}),
              },
              body: chunk,
              signal: job.abort.signal,
            });
            const text = await response.text();
            let decoded = {};
            try { decoded = text ? JSON.parse(text) : {}; } catch {}
            if (!response.ok) {
              const error = new Error(decoded.message || `chunk upload failed (${response.status})`);
              error.code = decoded.code || 'WEB_UPLOAD_FAILED';
              error.status = response.status;
              error.body = decoded;
              throw error;
            }
            hasher.update(new Uint8Array(chunk));
            job.received = Number(decoded.next_offset ?? end);
            render();
            break;
          } catch (error) {
            if (job.cancelled || error.name === 'AbortError') return;
            attempt += 1;
            if (attempt >= 3) throw error;
            try {
              const status = await ctx.get(`/api/uploads/${job.uploadId}`);
              if (Number(status.received) === offset) {
                await sleep(300 * attempt);
                continue;
              }
              if (Number(status.received) === end) {
                hasher.update(new Uint8Array(chunk));
                job.received = Number(status.received);
                render();
                break;
              }
              await ctx.post(`/api/uploads/${job.uploadId}/retry`, {});
              job.received = 0;
              throw Object.assign(new Error('The host restarted the upload; press Retry to resend.'), { code: 'WEB_UPLOAD_RESTARTED' });
            } catch (statusError) {
              if (statusError?.code === 'WEB_UPLOAD_RESTARTED') throw statusError;
              await sleep(300 * attempt);
              continue;
            }
          }
        }
      }
      if (job.cancelled) return;
      job.status = 'finishing';
      render();
      const result = await ctx.post(`/api/uploads/${job.uploadId}/finish`, {
        size: job.size,
        sha256: hasher.hex(),
      });
      if (result?.succeeded === false || result?.error_code) {
        const error = new Error(result.message || result.error_code || 'The host refused the upload.');
        error.code = result.error_code || 'WEB_UPLOAD_REFUSED';
        error.body = result;
        throw error;
      }
      job.status = 'done';
      job.received = job.size;
      job.result = result;
      render();
      if (result.kind === 'project') {
        ctx.toast('Project uploaded to host storage and opened.', 'success');
        await ctx.refreshWorkspace({ reloadActive: true });
        ctx.state.page = 'editor';
        ctx.renderRoot();
      } else {
        ctx.toast(`Uploaded ${job.name} to host media.`, 'success');
        await onJobDone?.(job, result);
      }
    } catch (error) {
      if (job.cancelled || error?.name === 'AbortError') {
        job.status = 'cancelled';
      } else {
        job.status = 'error';
        job.error = error?.code ? `${error.code}: ${error.message || ''}` : (error?.message || String(error));
      }
      render();
    }
  }

  function pump() {
    while (activeCount < 2) {
      const next = jobs.find((job) => job.status === 'queued');
      if (!next) break;
      activeCount += 1;
      runJob(next).finally(() => {
        activeCount -= 1;
        pump();
      });
    }
  }

  function enqueue(files) {
    for (const file of files) {
      jobs.push({
        id: ctx.freshId(),
        file,
        name: file.name || 'upload',
        size: file.size,
        kind: uploadKindForName(file.name || ''),
        status: 'queued',
        received: 0,
        error: '',
        uploadId: null,
        chunkSize: 1024 * 1024,
        cancelled: false,
      });
    }
    render();
    pump();
  }

  async function cancelJob(job) {
    job.cancelled = true;
    try { job.abort?.abort(); } catch {}
    if (job.uploadId) await ctx.post(`/api/uploads/${job.uploadId}/cancel`, {}).catch(() => {});
    job.status = 'cancelled';
    render();
  }

  function retryJob(job) {
    job.cancelled = false;
    job.error = '';
    job.received = 0;
    job.status = 'queued';
    job.retryExisting = Boolean(job.uploadId);
    render();
    pump();
  }

  function handleAction(action, id) {
    const job = jobs.find((entry) => entry.id === id);
    if (!job) return;
    if (action === 'cancel') cancelJob(job);
    if (action === 'retry') retryJob(job);
    if (action === 'dismiss') {
      const index = jobs.indexOf(job);
      if (index >= 0) jobs.splice(index, 1);
      render();
    }
  }

  return { jobs, enqueue, render, handleAction, pump };
}

function devicePickerHtml(ctx) {
  const view = ctx.activeView();
  const projectName = view?.name || null;
  return `<div class="drop-zone">
    <div>Select files on <strong>this device</strong> to upload them to the host.</div>
    <div class="note-box" style="margin:10px 0 0">
      <label class="button primary" style="cursor:pointer">Choose files on this device
        <input id="device-file-input" type="file" multiple accept=".orproj,video/*,audio/*,image/*,application/json" style="display:none" />
      </label>
      <div class="hint" style="margin-top:8px">Media uploads import into ${projectName ? `the open host project <strong>${ctx.esc(projectName)}</strong>` : 'an open host project — open or create one first'}. A <code>.orproj</code> file is validated and opened through the normal project import path, never overwriting an existing host project.</div>
    </div>
  </div>
  <div class="modal-kicker">Upload to host</div>
  <div id="upload-queue"></div>`;
}

function bindUploadInput(ctx, node, queue) {
  const input = node.querySelector('#device-file-input');
  input?.addEventListener('change', () => {
    if (input.files?.length) queue.enqueue([...input.files]);
    input.value = '';
  });
  const listEl = node.querySelector('#upload-queue');
  listEl?.addEventListener('click', (event) => {
    const button = event.target.closest('[data-upload-action]');
    if (!button) return;
    queue.handleAction(button.dataset.uploadAction, button.dataset.job);
  });
}

function openUploadDialog(ctx, { onDone } = {}) {
  ctx.showModal({
    title: 'Upload to host',
    size: 'wide',
    html: `<div class="modal-kicker">This device → Host storage</div>
      <p>Files chosen here are on the phone or laptop using this browser. Uploading copies them to the machine running OR Core.</p>
      ${devicePickerHtml(ctx)}`,
    foot: `<button class="button primary" type="button" data-action="close-modal">Done</button>`,
    onMount: (node) => {
      const listEl = node.querySelector('#upload-queue');
      const queue = createUploadQueue(ctx, listEl, { onJobDone: onDone });
      queue.render();
      bindUploadInput(ctx, node, queue);
    },
    onAction: (action) => {
      if (action === 'close-modal') ctx.closeModal();
    },
  });
}

function openDownloadDialog(ctx, { url, name, size }) {
  const dl = {
    received: 0,
    total: Number(size) || 0,
    chunks: [],
    status: 'idle',
    error: '',
    resumed: false,
    controller: null,
  };
  function update(node) {
    const bar = node.querySelector('#download-bar');
    const status = node.querySelector('#download-status');
    const bytes = node.querySelector('#download-bytes');
    const note = node.querySelector('#download-note');
    const percent = dl.total ? Math.min(100, Math.round((dl.received / dl.total) * 100)) : 0;
    if (bar) bar.style.width = `${percent}%`;
    if (status) status.textContent = dl.status === 'downloading'
      ? `Downloading ${percent}%${dl.resumed ? ' (resumed with Range)' : ''}…`
      : dl.status === 'done' ? 'Downloaded to this device'
      : dl.status === 'cancelled' ? 'Cancelled'
      : dl.status === 'error' ? dl.error
      : 'Ready';
    if (bytes) bytes.textContent = `${formatBytes(dl.received)}${dl.total ? ` / ${formatBytes(dl.total)}` : ''}`;
    if (note && dl.status === 'error') note.textContent = 'Press Start download again to retry — it resumes from the received byte with an HTTP Range request.';
  }

  function finishDownload() {
    const blob = new Blob(dl.chunks, { type: 'application/octet-stream' });
    ctx.triggerBlobDownload(blob, name || 'download');
    dl.status = 'done';
  }

  async function run(container) {
    if (dl.status === 'downloading') return;
    dl.status = 'downloading';
    dl.error = '';
    dl.controller = new AbortController();
    update(container);
    try {
      const headers = {};
      if (dl.received > 0) {
        headers.Range = `bytes=${dl.received}-`;
        dl.resumed = true;
      }
      if (ctx.state.lowData) headers['X-OR-Low-Data'] = '1';
      const response = await fetch(url, { headers, signal: dl.controller.signal });
      if (response.status === 416) {
        finishDownload();
        update(container);
        return;
      }
      if (!response.ok) {
        let message = `download failed (${response.status})`;
        try { const decoded = await response.json(); if (decoded.message) message = decoded.message; } catch {}
        throw new Error(message);
      }
      if (response.status === 200 && dl.received > 0) {
        dl.chunks = [];
        dl.received = 0;
        dl.resumed = false;
      }
      const lengthHeader = response.headers.get('Content-Length');
      const rangeHeader = response.headers.get('Content-Range');
      if (rangeHeader) {
        const match = rangeHeader.match(/\/(\d+)$/);
        if (match) dl.total = Number(match[1]);
      } else if (lengthHeader) {
        dl.total = dl.received + Number(lengthHeader);
      }
      if (!response.body?.getReader) {
        const blob = await response.blob();
        dl.chunks.push(await blob.arrayBuffer());
        dl.received += blob.size;
        finishDownload();
        update(container);
        return;
      }
      const reader = response.body.getReader();
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        if (!value) continue;
        dl.chunks.push(value.buffer.slice(value.byteOffset, value.byteOffset + value.byteLength));
        dl.received += value.byteLength;
        update(container);
      }
      finishDownload();
      update(container);
      ctx.toast(`${name || 'File'} downloaded to this device.`, 'success');
    } catch (error) {
      if (dl.controller.signal.aborted) dl.status = 'cancelled';
      else {
        dl.status = 'error';
        dl.error = error.message || String(error);
      }
      update(container);
    }
  }

  ctx.showModal({
    title: 'Download to this device',
    html: `<div class="modal-kicker">Host storage → This device</div>
      <p><strong>${ctx.esc(name || 'download')}</strong> is stored on the host. Downloading copies it to this device.</p>
      <div class="progress-track"><div class="progress-bar" id="download-bar" style="width:0%"></div></div>
      <div class="progress-row"><span id="download-status">Ready</span><span id="download-bytes">0 B</span></div>
      <div class="note-box" id="download-note">Streams with progress and HTTP Range resume. Files never leave the host unless the host allows the path.</div>`,
    foot: `<button class="button ghost" type="button" data-action="download-fallback">Direct browser download</button>
      <button class="button" type="button" data-action="download-cancel">Cancel</button>
      <button class="button primary" type="button" data-download-run="1">Start download</button>`,
    onMount: (node) => {
      node.querySelector('[data-download-run]')?.addEventListener('click', () => run(node));
      node.querySelector('[data-action="download-cancel"]')?.addEventListener('click', () => {
        try { dl.controller?.abort(); } catch {}
        if (dl.status === 'downloading') dl.status = 'cancelled';
        if (dl.status !== 'done') update(node);
      });
      node.querySelector('[data-action="download-fallback"]')?.addEventListener('click', () => {
        ctx.downloadToDevice(url, name);
      });
      run(node);
    },
    onAction: (action) => {
      if (action === 'close-modal') {
        try { dl.controller?.abort(); } catch {}
        ctx.closeModal();
      }
    },
  });
}

function renderFilesPage(container, ctx) {
  const moduleState = ctx.moduleState('filesPage', {
    section: 'host',
    scope: ctx.state.panels.filesScope || 'projects',
    offset: 0,
    items: [],
    total: 0,
    next: null,
    roots: [],
    loading: false,
    uploadQueue: null,
  });
  if (ctx.state.panels.filesScope) {
    moduleState.section = 'host';
    moduleState.scope = ctx.state.panels.filesScope;
    moduleState.offset = 0;
    moduleState.items = [];
    moduleState.next = null;
    ctx.state.panels.filesScope = '';
  }

  // Survives the page re-render a finished media import triggers; the queue is
  // UI state for uploads that already began, not part of the page markup.
  let queue = moduleState.uploadQueue;

  function shellHtml() {
    const isHost = moduleState.section === 'host';
    return `<div class="page-screen"><div class="page-wrap">
      <div class="page-kicker">Host &amp; device</div>
      <h1 class="page-title">Host storage &amp; this device</h1>
      <p class="page-lede">Host storage is the disk of the machine running OR Core. This device is the phone or laptop using this browser. Files never change sides unless you upload or download them.</p>
      <div class="tabs-pill" role="tablist">
        <button class="${isHost ? 'is-active' : ''}" type="button" data-files-tab="host" role="tab" aria-selected="${isHost}">Host storage</button>
        <button class="${!isHost ? 'is-active' : ''}" type="button" data-files-tab="device" role="tab" aria-selected="${!isHost}">This device</button>
      </div>
      <div id="files-body"></div>
    </div></div>`;
  }

  function hostBodyHtml() {
    const scope = moduleState.scope;
    const rows = moduleState.items.map((item) => {
      if (item.kind === 'project') {
        return `<div class="list-row">
          <div class="row-main"><div class="row-title">${ctx.esc(item.name || 'Project')}</div><div class="row-sub">${ctx.esc(item.path || '')} · ${formatBytes(item.size)} · ${formatDate(item.modified_ms)}</div></div>
          ${item.open ? '<span class="chip">Open</span>' : ''}
          <button class="button small primary" type="button" data-files-project-open="${ctx.esc(item.path)}">Open</button>
        </div>`;
      }
      if (item.kind === 'media') {
        const mediaId = item.media_id || '';
        return `<div class="list-row">
          <div class="row-main"><div class="row-title">${ctx.esc(item.name || 'Media')}</div><div class="row-sub">${ctx.esc(item.path || '')} · ${formatBytes(item.size)} · ${formatDate(item.modified_ms)}</div></div>
          ${mediaId ? `<button class="button small" type="button" data-files-media-download="${ctx.esc(mediaId)}" data-files-name="${ctx.esc(item.name || 'media')}" data-files-size="${item.size || 0}">${ctx.icon('download')} Download to this device</button>` : ''}
        </div>`;
      }
      return `<div class="list-row">
        <div class="row-main"><div class="row-title">${ctx.esc(item.name || 'Export')}</div><div class="row-sub">${ctx.esc(item.path || '')} · ${item.is_directory ? 'PNG sequence (ZIP)' : formatBytes(item.size)} · ${formatDate(item.modified_ms)}</div></div>
        <button class="button small" type="button" data-files-export-download="${ctx.esc(item.download_url || '')}" data-files-name="${ctx.esc(item.name || 'export')}" data-files-size="${item.size || 0}">${ctx.icon('download')} Download to this device</button>
      </div>`;
    }).join('');
    const roots = moduleState.roots.length
      ? `<div class="host-paths">Host roots this page may browse: ${moduleState.roots.map((root) => ctx.esc(root)).join(' · ')}</div>`
      : '';
    const more = moduleState.next != null
      ? `<button class="button small load-more" type="button" data-files-more="1">Load more on host</button>`
      : '';
    return `<div class="modal-kicker">Host storage</div>
      <p class="inspector-note">Only permitted project, media and export roots are readable. Paths outside them are refused by the host.</p>
      <div class="chip-row" style="margin:10px 0 14px">
        ${['projects', 'media', 'exports'].map((name) => `<button class="chip ${scope === name ? 'is-active' : ''}" type="button" data-files-scope="${name}">${name === 'projects' ? 'Browse host projects' : name === 'media' ? 'Browse host media' : 'Browse host exports'}</button>`).join('')}
      </div>
      ${roots}
      <div class="card-section"><div class="card-section-head"><h2>${scope === 'projects' ? 'Host projects' : scope === 'media' ? 'Host media' : 'Host exports'}</h2><span class="list-count">${moduleState.total} item(s)</span></div>
        <div class="card-section-body">${moduleState.loading ? '<div class="empty-state"><span class="spinner"></span> Reading host storage…</div>' : (rows || `<div class="empty-card">No ${ctx.esc(scope)} found on the host.</div>`)}${more}</div>
      </div>`;
  }

  function deviceBodyHtml() {
    return `<div class="modal-kicker">This device → Host storage</div>${devicePickerHtml(ctx)}`;
  }

  async function loadHostItems() {
    if (moduleState.loading) return;
    moduleState.loading = true;
    const body = container.querySelector('#files-body');
    if (body && moduleState.section === 'host') body.innerHTML = hostBodyHtml();
    try {
      const params = new URLSearchParams({
        scope: moduleState.scope,
        offset: String(moduleState.offset),
        limit: '100',
      });
      const answer = await ctx.get(`/api/host/browse?${params}`);
      if (moduleState.offset === 0) moduleState.items = [];
      const known = new Set(moduleState.items.map((item) => `${item.kind}:${item.path || item.media_id}`));
      for (const item of answer.items || []) {
        const key = `${item.kind}:${item.path || item.media_id}`;
        if (!known.has(key)) {
          moduleState.items.push(item);
          known.add(key);
        }
      }
      moduleState.total = answer.total ?? moduleState.items.length;
      moduleState.next = answer.next_offset ?? null;
      moduleState.roots = answer.roots || [];
    } catch (error) {
      ctx.toast(error.message || 'Host storage could not be read.', 'error');
    } finally {
      moduleState.loading = false;
      const body2 = container.querySelector('#files-body');
      if (body2 && moduleState.section === 'host') {
        body2.innerHTML = hostBodyHtml();
        bind();
      }
    }
  }

  function renderAll() {
    container.innerHTML = shellHtml();
    const body = container.querySelector('#files-body');
    const isHost = moduleState.section === 'host';
    if (body) body.innerHTML = isHost ? hostBodyHtml() : deviceBodyHtml();
    if (isHost) loadHostItems();
    else mountUploadQueue();
    bind();
  }

  function mountUploadQueue() {
    const list = container.querySelector('#upload-queue');
    if (!list) return;
    if (!queue) {
      queue = moduleState.uploadQueue = createUploadQueue(ctx, list, { onJobDone: async () => {
        const view = ctx.activeView();
        if (view) {
          view.mediaDirty = true;
          await (ctx.refreshMediaOnly || ctx.refreshProject)(view);
        }
      } });
    }
    queue.render();
    const holder = list.parentElement || list;
    if (!holder._uploadBound) {
      holder._uploadBound = true;
      holder.addEventListener('click', (event) => {
        const button = event.target.closest('[data-upload-action]');
        if (!button || !queue) return;
        queue.handleAction(button.dataset.uploadAction, button.dataset.job);
      });
    }
    // Bound directly to the input: a workspace event can replace the page (and
    // the delegated parent) while the chooser is open, but this listener and
    // the queue object stay alive, so the chosen file still uploads.
    const input = container.querySelector('#device-file-input');
    if (input && !input._orUploadBound) {
      input._orUploadBound = true;
      input.addEventListener('change', () => {
        if (!queue) return;
        if (input.files?.length) queue.enqueue([...input.files]);
        input.value = '';
      });
    }
  }

  function bind() {
    if (container._filesBound) return;
    container._filesBound = true;
    container.addEventListener('click', async (event) => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const tab = target.closest('[data-files-tab]');
      if (tab) {
        moduleState.section = tab.dataset.filesTab;
        renderAll();
        return;
      }
      const scope = target.closest('[data-files-scope]');
      if (scope) {
        moduleState.scope = scope.dataset.filesScope;
        moduleState.offset = 0;
        moduleState.items = [];
        moduleState.next = null;
        const body = container.querySelector('#files-body');
        if (body) body.innerHTML = hostBodyHtml();
        loadHostItems();
        return;
      }
      const more = target.closest('[data-files-more]');
      if (more) {
        moduleState.offset = moduleState.next ?? 0;
        await loadHostItems();
        return;
      }
      const open = target.closest('[data-files-project-open]');
      if (open) {
        try {
          await ctx.post('/api/projects/open', { path: open.dataset.filesProjectOpen });
          ctx.state.page = 'editor';
          await ctx.refreshWorkspace({ reloadActive: true });
          ctx.renderRoot();
        } catch (error) {
          ctx.toast(error.message || 'Project could not be opened.', 'error');
        }
        return;
      }
      const mediaDownload = target.closest('[data-files-media-download]');
      if (mediaDownload) {
        openDownloadDialog(ctx, {
          url: `/api/media/${encodeURIComponent(mediaDownload.dataset.filesMediaDownload)}/stream`,
          name: mediaDownload.dataset.filesName,
          size: Number(mediaDownload.dataset.filesSize) || 0,
        });
        return;
      }
      const exportDownload = target.closest('[data-files-export-download]');
      if (exportDownload) {
        openDownloadDialog(ctx, {
          url: exportDownload.dataset.filesExportDownload,
          name: exportDownload.dataset.filesName,
          size: Number(exportDownload.dataset.filesSize) || 0,
        });
        return;
      }
    });
  }

  renderAll();
}

export {
  renderFilesPage,
  openUploadDialog,
  openDownloadDialog,
  uploadKindForName,
  Sha256,
  formatBytes,
};
