/* Host Assistant panel. The browser never starts a local process: it talks to
 * the one ACP session the host owns, polls its transcript and sends prompts
 * through the same project command path the desktop and CLI use. */
'use strict';

const SUGGESTIONS = [
  'What is on the timeline right now?',
  'Add a 4-second title at 2 s that says "First cut".',
  'Create an illustration from src/main.rs and append it to the timeline.',
];

let monitorTimer = null;
let monitor = null;

function moduleRoot(ctx) {
  return ctx.moduleState('assistant', { views: new Map() });
}

function viewState(ctx, view) {
  const rootState = moduleRoot(ctx);
  let vs = rootState.views.get(view.key);
  if (!vs) {
    vs = {
      key: view.key,
      loaded: false,
      loading: false,
      running: false,
      connecting: false,
      error: null,
      activeSessionId: null,
      sessionId: null,
      sessions: [],
      harnesses: [],
      selectedHarness: '',
      configOptions: [],
      agentInfo: null,
      workspace: '',
      entries: [],
      entryById: new Map(),
      openAssistantKey: null,
      openThoughtKey: null,
      permissions: new Map(),
      cursor: 0,
      afterBySession: new Map(),
      busy: false,
      prompt: '',
      usageUsed: 0,
      usageSize: 0,
      autoSelectedFor: null,
    };
    rootState.views.set(view.key, vs);
  }
  return vs;
}

function contentText(content) {
  if (!content) return '';
  if (typeof content === 'string') return content;
  if (Array.isArray(content)) return content.map(contentText).join('');
  if (typeof content === 'object') {
    if (typeof content.text === 'string') return content.text;
    if (content.content) return contentText(content.content);
    if (content.type === 'text' && content.text) return content.text;
  }
  return '';
}

function toolDetail(update) {
  const raw = update.rawInput;
  if (raw != null) {
    if (typeof raw === 'string') return raw;
    try { return JSON.stringify(raw, null, 2); } catch { return String(raw); }
  }
  const content = update.content;
  if (Array.isArray(content)) {
    const texts = content.map((item) => {
      if (typeof item === 'string') return item;
      if (item?.text) return item.text;
      if (item?.content) return contentText(item.content);
      return '';
    }).filter(Boolean);
    if (texts.length) return texts.join('\n');
  }
  return '';
}

function applyEvent(vs, event) {
  if (!event || typeof event !== 'object') return;
  if (Number.isFinite(Number(event.sequence)) && Number(event.sequence) > vs.cursor) {
    vs.cursor = Number(event.sequence);
  }
  if (event.kind === 'user') {
    vs.openAssistantKey = null;
    vs.openThoughtKey = null;
    vs.entries.push({ kind: 'user', text: event.text || '' });
    return;
  }
  if (event.kind === 'permission') {
    if (event.request_id != null) {
      vs.permissions.set(String(event.request_id), {
        request_id: event.request_id,
        request: event.request || {},
      });
    }
    return;
  }
  if (event.kind === 'exit') {
    vs.openAssistantKey = null;
    vs.openThoughtKey = null;
    const tail = event.stderr ? String(event.stderr).trim().split('\n').slice(-3).join('\n') : '';
    vs.entries.push({ kind: 'error', text: tail ? `The assistant harness ended: ${tail}` : 'The assistant harness ended.' });
    vs.running = false;
    return;
  }
  if (event.kind !== 'update') return;
  const update = event.update || {};
  const kind = update.sessionUpdate;
  if (kind === 'agent_message_chunk') {
    const text = contentText(update.content);
    if (!text) return;
    const key = update.messageId || '__assistant__';
    if (vs.openAssistantKey !== key) {
      vs.entries.push({ kind: 'assistant', text: '', id: key });
      vs.openAssistantKey = key;
    }
    const entry = vs.entries[vs.entries.length - 1];
    if (entry?.kind === 'assistant') entry.text += text;
    return;
  }
  if (kind === 'agent_thought_chunk') {
    const text = contentText(update.content);
    if (!text) return;
    const key = update.messageId || '__thought__';
    if (vs.openThoughtKey !== key) {
      vs.entries.push({ kind: 'thought', text: '', id: key });
      vs.openThoughtKey = key;
    }
    const entry = vs.entries[vs.entries.length - 1];
    if (entry?.kind === 'thought') entry.text += text;
    return;
  }
  if (kind === 'tool_call') {
    vs.openAssistantKey = null;
    vs.openThoughtKey = null;
    const id = update.toolCallId;
    if (id == null) return;
    const entry = {
      kind: 'tool',
      id: String(id),
      title: update.title || 'Tool call',
      toolName: update.name || '',
      toolKind: update.kind || '',
      state: update.status || 'pending',
      detail: toolDetail(update),
    };
    const existing = vs.entryById.get(String(id));
    if (existing) Object.assign(existing, entry);
    else {
      vs.entries.push(entry);
      vs.entryById.set(String(id), entry);
    }
    return;
  }
  if (kind === 'tool_call_update') {
    const id = update.toolCallId;
    if (id == null) return;
    const existing = vs.entryById.get(String(id));
    if (!existing) {
      const entry = {
        kind: 'tool',
        id: String(id),
        title: update.title || 'Tool call',
        toolName: update.name || '',
        toolKind: update.kind || '',
        state: update.status || 'pending',
        detail: toolDetail(update),
      };
      vs.entries.push(entry);
      vs.entryById.set(String(id), entry);
      return;
    }
    if (update.title) existing.title = update.title;
    if (update.name) existing.toolName = update.name;
    if (update.kind) existing.toolKind = update.kind;
    if (update.status) existing.state = update.status;
    const detail = toolDetail(update);
    if (detail) existing.detail = detail;
    return;
  }
  if (kind === 'usage_update') {
    vs.usageUsed = Number(update.used) || 0;
    vs.usageSize = Number(update.size) || 0;
  }
}

function replayEvents(vs, events) {
  vs.entries = [];
  vs.entryById = new Map();
  vs.openAssistantKey = null;
  vs.openThoughtKey = null;
  vs.permissions = new Map();
  vs.cursor = 0;
  for (const event of events || []) applyEvent(vs, event);
}

function optionValues(options) {
  if (!Array.isArray(options)) return [];
  const flat = [];
  for (const entry of options) {
    if (!entry || typeof entry !== 'object') continue;
    if (Array.isArray(entry.options)) {
      for (const child of entry.options) {
        if (child && typeof child === 'object') {
          flat.push({
            name: child.name || child.value || '',
            value: child.value ?? child.name ?? '',
            description: child.description || '',
            group: entry.group || entry.name || '',
          });
        }
      }
    } else if (entry.value !== undefined || entry.name) {
      flat.push({ name: entry.name || entry.value || '', value: entry.value ?? entry.name ?? '', description: entry.description || '', group: '' });
    }
  }
  return flat;
}

function configSelectHtml(config) {
  const values = optionValues(config.options);
  const current = config.currentValue ?? '';
  const groups = new Map();
  for (const item of values) {
    if (!groups.has(item.group)) groups.set(item.group, []);
    groups.get(item.group).push(item);
  }
  let body = '';
  if (groups.size > 1 && [...groups.keys()].some(Boolean)) {
    for (const [group, items] of groups) {
      body += `<optgroup label="${escapeAttr(group || 'Options')}">${items.map((item) => `<option value="${escapeAttr(String(item.value))}" ${String(item.value) === String(current) ? 'selected' : ''} title="${escapeAttr(item.description)}">${escapeText(item.name)}</option>`).join('')}</optgroup>`;
    }
  } else {
    body = values.map((item) => `<option value="${escapeAttr(String(item.value))}" ${String(item.value) === String(current) ? 'selected' : ''} title="${escapeAttr(item.description)}">${escapeText(item.name)}</option>`).join('');
  }
  return `<select data-assistant-config="${escapeAttr(config.id || config.category || '')}" aria-label="${escapeAttr(config.name || 'Option')}" title="${escapeAttr(config.name || 'Option')}">${body}</select>`;
}

function escapeText(value) {
  return String(value ?? '').replace(/[&<>"']/g, (ch) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[ch]);
}
function escapeAttr(value) {
  return escapeText(value).replace(/\n/g, '&#10;');
}

function entriesHtml(vs) {
  if (!vs.entries.length) return '';
  return vs.entries.map((entry) => {
    if (entry.kind === 'user') return `<div class="assistant-entry user"><div class="entry-head">You</div>${escapeText(entry.text)}</div>`;
    if (entry.kind === 'assistant') return `<div class="assistant-entry"><div class="entry-head">Assistant</div>${escapeText(entry.text)}</div>`;
    if (entry.kind === 'thought') return `<div class="assistant-entry"><div class="entry-head">Thinking</div>${escapeText(entry.text)}</div>`;
    if (entry.kind === 'tool') {
      return `<div class="assistant-entry tool"><div class="entry-head">${escapeText(entry.title || entry.toolName || 'Tool')}${entry.state ? ` · ${escapeText(entry.state)}` : ''}</div>${entry.toolName ? `<div>${escapeText(entry.toolName)}</div>` : ''}${entry.detail ? `<pre>${escapeText(entry.detail)}</pre>` : ''}</div>`;
    }
    return `<div class="assistant-entry error"><div class="entry-head">Error</div>${escapeText(entry.text || '')}</div>`;
  }).join('');
}

function permissionCardsHtml(vs) {
  if (!vs.permissions.size) return '';
  return [...vs.permissions.values()].map((card) => {
    const request = card.request || {};
    const toolCall = request.toolCall || request;
    const raw = toolCall.rawInput ?? toolCall;
    let detail = '';
    try { detail = typeof raw === 'string' ? raw : JSON.stringify(raw, null, 2); } catch { detail = String(raw); }
    const options = Array.isArray(request.options) ? request.options : [];
    const title = toolCall.title || 'Allow this action?';
    return `<div class="permission-card">
      <div class="title">${escapeText(title)}</div>
      <div class="detail">${escapeText(detail)}</div>
      <div class="actions">
        ${options.map((option) => `<button class="button small" type="button" data-assistant-action="permission" data-request-id="${escapeAttr(String(card.request_id))}" data-option-id="${escapeAttr(String(option.optionId ?? option.option_id ?? ''))}">${escapeText(option.name || option.optionId || 'Allow')}</button>`).join('')}
        <button class="button small ghost" type="button" data-assistant-action="permission" data-request-id="${escapeAttr(String(card.request_id))}" data-option-id="">Deny</button>
      </div>
    </div>`;
  }).join('');
}

function statusKind(vs) {
  if (vs.connecting) return 'is-busy';
  if (vs.error && !vs.running) return 'is-error';
  if (vs.running) return 'is-ready';
  return '';
}
function statusText(vs) {
  if (vs.connecting) return 'Connecting…';
  if (vs.running) return vs.busy ? 'Working' : 'Connected';
  if (vs.error) return 'Not connected';
  return 'Disconnected';
}

function controlsHtml(ctx, view, vs) {
  const sessions = vs.sessions || [];
  const sessionOptions = sessions.length
    ? sessions.map((session) => `<option value="${escapeAttr(session.session_id)}" ${session.session_id === vs.sessionId ? 'selected' : ''}>${escapeText(session.name || 'Session')}${session.busy ? ' · busy' : ''}</option>`).join('')
    : '<option value="">No session</option>';
  const configs = (vs.configOptions || []).map((config) => configSelectHtml(config)).join('');
  const harnessOptions = (vs.harnesses || []).length
    ? (vs.harnesses || []).map((harness) => `<option value="${escapeAttr(harness.kind)}" ${!harness.available ? 'disabled' : ''} ${harness.kind === vs.selectedHarness || (!vs.selectedHarness && harness.available) ? 'selected' : ''}>${escapeText(harness.label || harness.kind)}${harness.available ? '' : ' (unavailable)'}</option>`).join('')
    : '<option value="">Default harness</option>';
  const connectBlock = !vs.running
    ? `<div class="note-box" id="assistant-connect-box">
        ${vs.connecting ? '<div class="note-box" style="margin-bottom:8px"><span class="spinner"></span> Starting the host assistant harness…</div>' : ''}
        ${vs.error && !vs.connecting ? `<div class="note-box danger" style="margin-bottom:8px">${escapeText(vs.error)}</div>` : ''}
        <div class="field"><span>Harness</span><select id="assistant-harness">${harnessOptions}</select></div>
        <button class="button primary block" type="button" data-assistant-action="connect">${vs.connecting ? '<span class="spinner"></span> Connecting…' : 'Connect host Assistant'}</button>
      </div>`
    : `<div class="assistant-head" style="margin-top:-2px">
        <span class="status-dot is-ready"></span>
        <span class="name" style="font-weight:500;color:var(--text-secondary);font-size:11px">${escapeText(vs.agentInfo?.name || vs.selectedHarness || 'Assistant')}${vs.selectedHarness ? ` · ${escapeText(vs.selectedHarness)}` : ''}</span>
        <button class="icon-button" type="button" data-assistant-action="cancel" title="Stop the current turn" aria-label="Stop" ${vs.busy ? '' : 'disabled'}>${ctx.icon('close')}</button>
      </div>`;
  return `<div class="assistant-head">
      <span class="status-dot ${statusKind(vs)}" id="assistant-status-dot"></span>
      <span class="name">${vs.busy ? 'Assistant working…' : 'Assistant'}</span>
      <span class="hint" id="assistant-status-text">${escapeText(statusText(vs))}</span>
      <button class="icon-button" type="button" data-assistant-action="refresh" title="Refresh Assistant" aria-label="Refresh Assistant">${ctx.icon('refresh')}</button>
      <button class="icon-button" type="button" data-assistant-action="new-session" title="New session" aria-label="New Assistant session">${ctx.icon('plus')}</button>
      <button class="icon-button" type="button" data-assistant-action="session-menu" title="Session actions" aria-label="Session actions">${ctx.icon('more')}</button>
    </div>
    ${connectBlock}
    <div class="assistant-controls">
      <select id="assistant-session" aria-label="Assistant session">${sessionOptions}</select>
      ${configs || '<select disabled aria-label="Model"><option>Model</option></select>'}
    </div>
    <div id="assistant-session-actions" style="display:none"></div>`;
}

function panelHtml(ctx, view, vs) {
  return `<div class="assistant-panel" id="assistant-panel-root">
    <div id="assistant-controls">${controlsHtml(ctx, view, vs)}</div>
    <div class="assistant-intro" id="assistant-intro" ${vs.entries.length ? 'style="display:none"' : ''}>
      <strong>Ask for an edit</strong>
      <p>The assistant reads this project and edits it through the same commands as the editor. Its clips, markers and timeline are shared with the page.</p>
    </div>
    <div class="suggestion-list" id="assistant-suggestions" ${vs.entries.length ? 'style="display:none"' : ''}>
      ${SUGGESTIONS.map((text) => `<button class="suggestion" type="button" data-assistant-action="suggest" data-text="${escapeAttr(text)}">${escapeText(text)}</button>`).join('')}
    </div>
    <div class="assistant-transcript" id="assistant-transcript"></div>
    <div id="assistant-permissions">${permissionCardsHtml(vs)}</div>
    <div class="assistant-composer">
      <div class="context"><span>Playhead</span><span id="assistant-playhead">${view.playhead.toFixed(2)} s</span><span id="assistant-usage">${vs.usageSize ? `${vs.usageUsed} / ${vs.usageSize} tokens` : ''}</span></div>
      <div class="assistant-input-wrap">
        <textarea id="assistant-prompt" rows="2" placeholder="Ask to edit this project…" aria-label="Ask the Assistant">${escapeText(vs.prompt)}</textarea>
        <button class="icon-button" type="button" data-assistant-action="send" id="assistant-send" title="Send to Assistant" aria-label="Send to Assistant">${ctx.icon('chevron')}</button>
      </div>
      <div class="assistant-footnote">Edits go through the project's command path on the host. Session: ${escapeText(vs.sessionId ? vs.sessionId.slice(0, 8) : 'none')}</div>
    </div>
  </div>`;
}

function updateTranscript(container, vs) {
  const transcript = container.querySelector('#assistant-transcript');
  if (transcript) {
    const body = container.closest('.right-body') || container;
    const wasNearBottom = body.scrollHeight - body.scrollTop - body.clientHeight < 140;
    transcript.innerHTML = entriesHtml(vs) || (vs.sessionId ? '<div class="empty-state">Session ready. Send a prompt to begin.</div>' : '');
    const intro = container.querySelector('#assistant-intro');
    const suggestions = container.querySelector('#assistant-suggestions');
    const hide = vs.entries.length > 0;
    if (intro) intro.style.display = hide ? 'none' : '';
    if (suggestions) suggestions.style.display = hide ? 'none' : '';
    if (wasNearBottom) body.scrollTop = body.scrollHeight;
  }
  const permissions = container.querySelector('#assistant-permissions');
  if (permissions) permissions.innerHTML = permissionCardsHtml(vs);
  const usage = container.querySelector('#assistant-usage');
  if (usage) usage.textContent = vs.usageSize ? `${vs.usageUsed} / ${vs.usageSize} tokens` : '';
  const playhead = container.querySelector('#assistant-playhead');
  if (playhead && vs.view) playhead.textContent = `${vs.view.playhead.toFixed(2)} s`;
}

function updateControls(container, ctx, view, vs) {
  const controls = container.querySelector('#assistant-controls');
  if (controls) controls.innerHTML = controlsHtml(ctx, view, vs);
  const send = container.querySelector('#assistant-send');
  if (send) send.disabled = !vs.sessionId;
}

async function refreshStatus(ctx, vs, { history = false } = {}) {
  try {
    const [status, sessionsReply] = await Promise.all([
      ctx.get('/api/assistant/status'),
      ctx.get('/api/assistant/sessions'),
    ]);
    vs.running = Boolean(sessionsReply.running ?? status.running);
    vs.connecting = Boolean(sessionsReply.connecting ?? status.connecting);
    vs.error = sessionsReply.error ?? status.error ?? null;
    vs.harnesses = status.harnesses || vs.harnesses || [];
    vs.selectedHarness = status.selected_harness || vs.selectedHarness || '';
    vs.configOptions = sessionsReply.config_options || status.config_options || vs.configOptions || [];
    vs.agentInfo = status.agent_info || sessionsReply.agent_info || vs.agentInfo;
    vs.workspace = status.workspace || vs.workspace;
    vs.sessions = sessionsReply.sessions || status.sessions || [];
    if (!vs.sessionId) vs.sessionId = sessionsReply.active_session_id || status.active_session_id || null;
    if (!vs.selectedHarness) vs.selectedHarness = (vs.harnesses.find((harness) => harness.available) || {}).kind || '';
    if (vs.sessionId && (history || !vs.afterBySession.has(vs.sessionId))) {
      const answer = await ctx.get(`/api/assistant/events?after=0&session_id=${encodeURIComponent(vs.sessionId)}`);
      replayEvents(vs, answer.events || []);
      vs.afterBySession.set(vs.sessionId, vs.cursor);
    } else if (vs.sessionId) {
      const answer = await ctx.get(`/api/assistant/events?after=${vs.afterBySession.get(vs.sessionId) || 0}&session_id=${encodeURIComponent(vs.sessionId)}`);
      if (answer.events?.length) {
        for (const event of answer.events) applyEvent(vs, event);
        vs.afterBySession.set(vs.sessionId, vs.cursor);
      }
    }
  } catch (error) {
    vs.error = error.message || 'Assistant status unavailable';
  }
}

async function pollEvents(ctx, vs) {
  if (!vs.sessionId) return;
  try {
    const after = vs.afterBySession.get(vs.sessionId) ?? vs.cursor ?? 0;
    const answer = await ctx.get(`/api/assistant/events?after=${after}&session_id=${encodeURIComponent(vs.sessionId)}`);
    if (answer.session_id && answer.session_id !== vs.sessionId) return;
    if (answer.events?.length) {
      for (const event of answer.events) applyEvent(vs, event);
      vs.afterBySession.set(vs.sessionId, vs.cursor);
      if (vs.container) updateTranscript(vs.container, vs);
    }
    if (answer.running === false && answer.error && !answer.events?.length) {
      if (vs.running) {
        vs.running = false;
        vs.busy = false;
        if (vs.container) updateControls(vs.container, ctx, vs.view, vs);
      }
    }
  } catch {}
}

function bindPanel(container, ctx, view, vs) {
  container.addEventListener('click', async (event) => {
    const target = event.target.closest('[data-assistant-action]');
    if (!target) return;
    const action = target.dataset.assistantAction;
    if (action === 'connect') {
      const harness = container.querySelector('#assistant-harness')?.value || vs.selectedHarness || '';
      vs.connecting = true;
      vs.error = null;
      updateControls(container, ctx, view, vs);
      try {
        const answer = await ctx.post('/api/assistant/connect', harness ? { harness } : {});
        vs.sessionId = answer.session_id || answer.active_session_id || null;
        vs.configOptions = answer.config_options || vs.configOptions;
        vs.agentInfo = answer.agent_info || vs.agentInfo;
        vs.running = true;
        vs.connecting = false;
        vs.cursor = Number(answer.event_sequence) || 0;
        if (vs.sessionId) {
          vs.afterBySession.set(vs.sessionId, vs.cursor);
          const history = await ctx.get(`/api/assistant/events?after=0&session_id=${encodeURIComponent(vs.sessionId)}`);
          replayEvents(vs, history.events || []);
          vs.afterBySession.set(vs.sessionId, vs.cursor);
        }
        await refreshStatus(ctx, vs);
        updateControls(container, ctx, view, vs);
        updateTranscript(container, vs);
      } catch (error) {
        vs.connecting = false;
        vs.error = error.code ? `${error.code}: ${error.message}` : error.message;
        updateControls(container, ctx, view, vs);
        ctx.toast(error.message || 'Assistant could not connect.', 'error');
      }
      return;
    }
    if (action === 'refresh') {
      await refreshStatus(ctx, vs, { history: false });
      await pollEvents(ctx, vs);
      updateControls(container, ctx, view, vs);
      updateTranscript(container, vs);
      return;
    }
    if (action === 'new-session') {
      try {
        const answer = await ctx.post('/api/assistant/new-session', {});
        vs.sessionId = answer.session_id || null;
        vs.configOptions = answer.config_options || vs.configOptions;
        vs.entries = [];
        vs.entryById = new Map();
        vs.permissions = new Map();
        vs.cursor = 0;
        if (vs.sessionId) vs.afterBySession.set(vs.sessionId, 0);
        vs.running = Boolean(vs.running);
        await refreshStatus(ctx, vs);
        updateControls(container, ctx, view, vs);
        updateTranscript(container, vs);
      } catch (error) {
        ctx.toast(error.message || 'A new session could not be created.', 'error');
      }
      return;
    }
    if (action === 'session-menu') {
      const box = container.querySelector('#assistant-session-actions');
      if (box) {
        box.style.display = box.style.display === 'none' ? 'block' : 'none';
        box.innerHTML = box.style.display === 'block' ? `<div class="chip-row" style="margin:4px 0 2px">
          <button class="button small" type="button" data-assistant-action="rename-session">Rename session</button>
          <button class="button small danger" type="button" data-assistant-action="delete-session">Delete session</button>
        </div>` : '';
      }
      return;
    }
    if (action === 'rename-session') {
      if (!vs.sessionId) return;
      const name = window.prompt('Session name', (vs.sessions.find((session) => session.session_id === vs.sessionId) || {}).name || 'Session');
      if (name == null || !name.trim()) return;
      try {
        await ctx.post('/api/assistant/sessions/rename', { session_id: vs.sessionId, name: name.trim() });
        await refreshStatus(ctx, vs);
        updateControls(container, ctx, view, vs);
      } catch (error) {
        ctx.toast(error.message, 'error');
      }
      return;
    }
    if (action === 'delete-session') {
      if (!vs.sessionId) return;
      if (!window.confirm('Delete this Assistant session? Its transcript will be gone.')) return;
      try {
        const answer = await ctx.post('/api/assistant/sessions/delete', { session_id: vs.sessionId });
        vs.afterBySession.delete(vs.sessionId);
        vs.sessionId = answer.session_id || null;
        vs.entries = [];
        vs.permissions = new Map();
        vs.cursor = 0;
        if (vs.sessionId) {
          const history = await ctx.get(`/api/assistant/events?after=0&session_id=${encodeURIComponent(vs.sessionId)}`);
          replayEvents(vs, history.events || []);
        }
        await refreshStatus(ctx, vs);
        updateControls(container, ctx, view, vs);
        updateTranscript(container, vs);
      } catch (error) {
        ctx.toast(error.message, 'error');
      }
      return;
    }
    if (action === 'cancel') {
      if (!vs.sessionId) return;
      ctx.post('/api/assistant/cancel', { session_id: vs.sessionId }).catch(() => {});
      vs.busy = false;
      updateControls(container, ctx, view, vs);
      return;
    }
    if (action === 'suggest') {
      const text = target.dataset.text || '';
      const textarea = container.querySelector('#assistant-prompt');
      if (textarea) textarea.value = text;
      vs.prompt = text;
      return;
    }
    if (action === 'send') {
      await sendPrompt(ctx, view, vs, container);
      return;
    }
    if (action === 'permission') {
      const requestId = target.dataset.requestId;
      const optionId = target.dataset.optionId || null;
      try {
        await ctx.post('/api/assistant/permission', {
          request_id: requestId,
          option_id: optionId,
          session_id: vs.sessionId,
        });
      } catch {}
      vs.permissions.delete(String(requestId));
      updateTranscript(container, vs);
    }
  });

  container.addEventListener('change', async (event) => {
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;
    if (target.id === 'assistant-session') {
      const sessionId = target.value;
      if (!sessionId) return;
      try {
        const answer = await ctx.post('/api/assistant/sessions/select', { session_id: sessionId });
        vs.sessionId = answer.session_id || sessionId;
        vs.configOptions = answer.config_options || vs.configOptions;
        vs.afterBySession.set(vs.sessionId, Number(answer.event_sequence) || 0);
        const history = await ctx.get(`/api/assistant/events?after=0&session_id=${encodeURIComponent(vs.sessionId)}`);
        replayEvents(vs, history.events || []);
        vs.afterBySession.set(vs.sessionId, vs.cursor);
        await refreshStatus(ctx, vs);
        updateControls(container, ctx, view, vs);
        updateTranscript(container, vs);
      } catch (error) {
        ctx.toast(error.message || 'Session could not be selected.', 'error');
      }
      return;
    }
    if (target.dataset.assistantConfig) {
      try {
        const answer = await ctx.post('/api/assistant/config', {
          config_id: target.dataset.assistantConfig,
          value: target.value,
          ...(vs.sessionId ? { session_id: vs.sessionId } : {}),
        });
        vs.configOptions = answer.config_options || vs.configOptions;
        updateControls(container, ctx, view, vs);
      } catch (error) {
        ctx.toast(error.message || 'Option could not be changed.', 'error');
      }
    }
  });

  container.addEventListener('input', (event) => {
    const target = event.target;
    if (target instanceof HTMLElement && target.id === 'assistant-prompt') {
      vs.prompt = target.value;
      target.style.height = 'auto';
      target.style.height = `${Math.min(120, target.scrollHeight)}px`;
    }
  });

  container.addEventListener('keydown', (event) => {
    const target = event.target;
    if (target instanceof HTMLElement && target.id === 'assistant-prompt') {
      if (event.key === 'Enter' && !event.shiftKey) {
        event.preventDefault();
        sendPrompt(ctx, view, vs, container);
      }
    }
  });
}

async function sendPrompt(ctx, view, vs, container) {
  const textarea = container.querySelector('#assistant-prompt');
  const text = (textarea?.value || vs.prompt || '').trim();
  if (!text) return;
  if (!vs.sessionId) {
    ctx.toast('Connect the Assistant before sending a prompt.', 'warn');
    return;
  }
  vs.prompt = '';
  if (textarea) textarea.value = '';
  vs.busy = true;
  updateControls(container, ctx, view, vs);
  try {
    await ctx.post('/api/assistant/prompt', { text, session_id: vs.sessionId });
  } catch (error) {
    vs.entries.push({ kind: 'error', text: error.code ? `${error.code}: ${error.message}` : (error.message || 'Prompt failed') });
  } finally {
    vs.busy = false;
    await refreshStatus(ctx, vs);
    await pollEvents(ctx, vs);
    if (vs.container) {
      updateControls(vs.container, ctx, vs.view, vs);
      updateTranscript(vs.container, vs);
    }
    const active = ctx.activeView();
    if (active && active.key === view.key) {
      try {
        await ctx.refreshProject(active);
        ctx.renderRoot();
      } catch {}
    }
  }
}

function ensureMonitor() {
  if (monitorTimer) return;
  monitorTimer = setInterval(async () => {
    if (!monitor || !monitor.vs || !monitor.vs.container) return;
    try {
      await pollEvents(monitor.ctx, monitor.vs);
    } catch {}
  }, 350);
}

async function autoSelectForView(ctx, vs, view) {
  if (vs.autoSelecting) return;
  if (!vs.sessionId) return;
  vs.autoSelecting = true;
  try {
    const sessionsReply = await ctx.get('/api/assistant/sessions');
    const activeId = sessionsReply.active_session_id;
    if (activeId && activeId === vs.sessionId) return;
    const known = (sessionsReply.sessions || []).some((session) => session.session_id === vs.sessionId);
    if (!known) return;
    await ctx.post('/api/assistant/sessions/select', { session_id: vs.sessionId });
    const history = await ctx.get(`/api/assistant/events?after=0&session_id=${encodeURIComponent(vs.sessionId)}`);
    replayEvents(vs, history.events || []);
    vs.afterBySession.set(vs.sessionId, vs.cursor);
    if (vs.container && monitor && monitor.vs === vs) {
      updateControls(vs.container, ctx, vs.view, vs);
      updateTranscript(vs.container, vs);
    }
  } catch {} finally {
    vs.autoSelecting = false;
  }
}

function renderPanel(container, ctx, view) {
  const vs = viewState(ctx, view);
  vs.container = container;
  vs.view = view;
  vs.ctx = ctx;
  container.innerHTML = panelHtml(ctx, view, vs);
  bindPanel(container, ctx, view, vs);
  monitor = { ctx, vs };
  ensureMonitor();
  updateTranscript(container, vs);
  if (!vs.loaded) {
    vs.loaded = true;
    refreshStatus(ctx, vs, { history: true }).then(() => {
      if (vs.container !== container) return;
      updateControls(container, ctx, view, vs);
      updateTranscript(container, vs);
      autoSelectForView(ctx, vs, view);
    });
  } else {
    pollEvents(ctx, vs).then(() => {
      if (vs.container === container) updateTranscript(container, vs);
    });
    autoSelectForView(ctx, vs, view);
  }
}

function onViewActivated(ctx, view) {
  const rootState = moduleRoot(ctx);
  const vs = rootState.views.get(view.key);
  if (!vs) return;
  autoSelectForView(ctx, vs, view);
}

export { renderPanel, onViewActivated };
