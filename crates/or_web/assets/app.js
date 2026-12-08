/* The remote editor's whole client.
 *
 * It has no framework and no build step: the server it talks to is the desktop
 * app's own Rust core, so the only thing this file has to do is ask for state
 * and show it in the desktop's shape. Every edit is a command the core already
 * validates; nothing here decides what an edit means, and nothing here computes
 * a timeline. If a rule needs to exist in one place, that place is the Rust core.
 */
"use strict";

const state = {
  summary: null,
  media: [],
  tracks: [],
  trackLabels: new Map(),
  clips: new Map(),
  sequences: [],
  selectedClipId: null,
  selectedTrackId: null,
  duration: 0,
  playhead: 0,
  playing: false,
  lastFrameKey: null,
  tool: "Media",
};

const element = (id) => document.getElementById(id);
const refs = {
  projectName: element("project-name"),
  status: element("status"),
  revision: element("revision"),
  save: element("save"),
  mediaList: element("media-list"),
  inspectorBody: element("inspector-body"),
  frame: element("frame"),
  viewerEmpty: element("viewer-empty"),
  scrub: element("scrub"),
  timecode: element("timecode"),
  play: element("play"),
  undo: element("undo"),
  redo: element("redo"),
  ruler: element("ruler"),
  tracks: element("tracks"),
  leftPanelTitle: document.querySelector(".left-panel .panel-title"),
};

/** One application request. The body is the contract, verbatim. */
async function send(path, payload) {
  const response = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  const text = await response.text();
  let decoded = null;
  try {
    decoded = text ? JSON.parse(text) : null;
  } catch {
    decoded = { code: "WEB_BAD_REPLY", message: text };
  }
  if (!response.ok) {
    const error = new Error(decoded?.message ?? `request failed (${response.status})`);
    error.code = decoded?.code ?? "WEB_HTTP_ERROR";
    throw error;
  }
  return decoded;
}

/** The envelope every command and query is wrapped in. */
function envelope(kind, id, key, argumentsObject, schemaVersion = 1) {
  const summary = state.summary;
  const payload = {
    kind,
    request: {
      [key]: id,
      schema_version: schemaVersion,
      project_id: summary.project_id,
      project_instance_id: summary.project_instance_id,
    },
  };
  if (kind === "command") {
    payload.request.expected_project_revision = summary.project_revision;
  }
  payload.request.arguments = argumentsObject ?? {};
  return payload;
}

/**
 * One query, unwrapped.
 *
 * The route answers with the application's own `ApplicationResponse`, whose shape is
 * `{kind, result}`. The result is what this file reads fields from, so the envelope is
 * peeled here, once: every caller below wants the query result, and a caller that had
 * to remember `result.` would be a caller that forgets it. The first version of this
 * file forgot it and the timeline drew "This sequence has no tracks." over a project
 * with two.
 */
const query = async (id, args, schemaVersion = 1) => {
  const reply = await send(
    "/api/query",
    envelope("query", id, "query_id", args, schemaVersion),
  );
  return reply?.result ?? reply;
};
const command = (id, args) =>
  send("/api/command", envelope("command", id, "command_id", args));

function setStatus(text, kind) {
  refs.status.textContent = text;
  refs.status.className = `status ${kind ?? ""}`.trim();
}

function reconcileSummary(summary) {
  state.summary = summary;
  refs.projectName.textContent = summary.name;
  refs.revision.textContent = `rev ${summary.project_revision}`;
  refs.save.disabled = !summary.dirty;
}

async function loadSession() {
  const result = await (await fetch("/api/session")).json();
  reconcileSummary(result);
  state.sequences = result.project_sequences ?? [];
  await Promise.all([loadMedia(), loadTimeline()]);
}

/** The page size the core accepts for a media or clip page; larger is refused. */
const PAGE = 100;

async function loadMedia() {
  // Paged for the same reason the timeline is: the core caps a page at
  // `MAX_MEDIA_PAGE_SIZE`, and asking for more is not "all the media", it is a
  // refused request. The first version asked for 500 and the library drew its
  // empty state over a project that had media in it.
  const collected = [];
  let offset = 0;
  for (;;) {
    const page = await query("media.list", { offset, limit: PAGE });
    const items = page.media_page?.items ?? [];
    collected.push(...items);
    const next = page.media_page?.next_offset;
    if (next == null || items.length === 0) break;
    offset = next;
  }
  state.media = collected;
  renderMedia();
}

/** The clip page size the core will accept; anything larger is refused. */
const CLIP_PAGE = PAGE;

async function loadTimeline() {
  const tracks = await query("timeline.tracks", {}, 2);
  state.tracks = tracks.timeline_tracks_v2 ?? [];
  state.clips.clear();
  await Promise.all(
    state.tracks.map(async (track) => {
      const collected = [];
      let offset = 0;
      // Pages of one hundred, because that is the largest page the core hands
      // out. A sequence longer than that is read to its end rather than cut to
      // the first page: a timeline that silently stops drawing is worse than one
      // that takes two round trips.
      for (;;) {
        const page = await query(
          "timeline.clips",
          { track_id: track.track_id, offset, limit: CLIP_PAGE },
          2,
        );
        const items = page.timeline_clip_page_v2?.items ?? [];
        collected.push(...items);
        const next = page.timeline_clip_page_v2?.next_offset;
        if (next == null || items.length === 0) break;
        offset = next;
      }
      state.clips.set(track.track_id, collected);
    }),
  );
  measureDuration();
  renderTimeline();
}

function measureDuration() {
  let end = 0;
  for (const clips of state.clips.values()) {
    for (const clip of clips) {
      const start = seconds(clip.timeline_start);
      const duration = seconds(clip.timeline_duration);
      end = Math.max(end, start + duration);
    }
  }
  state.duration = end;
  refs.scrub.max = String(Math.max(end, 0.001));
}

const seconds = (rational) =>
  rational ? rational.numerator / rational.denominator : 0;

/**
 * The file name of one media item.
 *
 * `source.uri` is a plain string for a `local_file` item, not an object with a
 * `path`, so reading only `.path` answered undefined and the timeline labelled
 * every clip with the literal word "clip" while the library beside it showed
 * the right name. One reader, used by both, is the fix.
 */
function mediaName(item) {
  const source = item?.source ?? {};
  const raw = typeof source.uri === "string" ? source.uri : source.uri?.path ?? item?.id ?? "";
  const text = String(raw);
  // A `file://` URI is percent-encoded; `decodeURIComponent` refuses a stray
  // `%`, and a name is not worth an exception.
  let name = text;
  try {
    name = decodeURIComponent(text);
  } catch {
    name = text;
  }
  return name.split("/").pop() || "clip";
}

/**
 * The second line of a media row, in the shape the desktop library uses:
 * `mp4, mov · 0.512 s · 32×24 h264`.
 *
 * The first version printed `streams[0].type`, and a stream says `kind`, never
 * `type` — so every row read "media" no matter what the file was. The parts
 * here are the ones the core's own media view exposes; nothing is invented from
 * the file name.
 */
function mediaDetails(item) {
  const metadata = item.metadata ?? {};
  const parts = [];
  if (metadata.format_names?.length) parts.push(metadata.format_names.slice(0, 2).join(", "));
  const duration = metadata.duration;
  if (duration?.denominator) {
    const secs = duration.numerator / duration.denominator;
    parts.push(`${Number(secs.toFixed(3))} s`);
  }
  for (const stream of metadata.streams ?? []) {
    if (stream.kind === "video") {
      const video = stream.metadata ?? {};
      const codec = video.codec_name ? ` ${video.codec_name}` : "";
      if (video.width && video.height) parts.push(`${video.width}×${video.height}${codec}`);
    } else if (stream.kind === "audio") {
      const audio = stream.metadata ?? {};
      parts.push(audio.codec_name ? `Audio ${audio.codec_name}` : "Audio");
    }
  }
  return parts.join(" · ");
}

function renderMedia() {
  if (state.media.length === 0) {
    refs.mediaList.innerHTML = `<p class="empty">This project has no media yet. Import from the desktop editor.</p>`;
    return;
  }
  refs.mediaList.innerHTML = "";
  for (const item of state.media) {
    const row = document.createElement("div");
    row.className = "row";
    const name = mediaName(item);
    const details = mediaDetails(item);
    row.innerHTML = `<span class="row-name"></span><span class="row-meta"></span>`;
    row.querySelector(".row-name").textContent = name;
    row.querySelector(".row-meta").textContent = details;
    row.title = details ? `${name}\n${details}` : name;
    row.addEventListener("dblclick", () => {
      const clips = [...state.clips.values()].flat();
      const first = clips.find((clip) => clip.content?.media_id === item.id);
      if (first) selectClip(first.clip_id, trackOf(first.clip_id));
    });
    refs.mediaList.append(row);
  }
}

/**
 * `V1`, `A1`, `T1` — the name the desktop timeline gives a track, counted per
 * kind in the order the sequence holds them (`apps/or_app/lib/support/
 * timeline_labels.dart`). The page first printed the kind as a word and the
 * inspector printed the track's uuid, which is an identifier nobody can act on.
 */
function trackLabels() {
  const counts = { video: 0, audio: 0, text: 0, caption: 0 };
  const prefix = { video: "V", audio: "A", text: "T", caption: "C" };
  const labels = new Map();
  for (const track of state.tracks) {
    const kind = counts[track.kind] == null ? "video" : track.kind;
    counts[kind] += 1;
    labels.set(track.track_id, `${prefix[kind] ?? "V"}${counts[kind]}`);
  }
  return labels;
}

/** The label of one track, or an em dash when no track is selected. */
function trackLabel(trackId) {
  if (!trackId) return "—";
  return state.trackLabels?.get(trackId) ?? "—";
}

function trackOf(clipId) {
  for (const [trackId, clips] of state.clips) {
    if (clips.some((clip) => clip.clip_id === clipId)) return trackId;
  }
  return null;
}

function renderTimeline() {
  refs.tracks.innerHTML = "";
  state.trackLabels = trackLabels();
  if (state.tracks.length === 0) {
    refs.tracks.innerHTML = `<p class="empty">This sequence has no tracks.</p>`;
    renderRuler();
    return;
  }
  const span = Math.max(state.duration, 1);
  for (const track of state.tracks) {
    const row = document.createElement("div");
    row.className = "track";
    const head = document.createElement("div");
    head.className = "track-head";
    head.innerHTML = `<span></span><span class="row-meta"></span>`;
    head.querySelector("span").textContent = track.kind.charAt(0).toUpperCase() + track.kind.slice(1);
    head.querySelector(".row-meta").textContent =
      `${trackLabel(track.track_id)} · ${track.clip_count} clip${track.clip_count === 1 ? "" : "s"}`;
    const lane = document.createElement("div");
    lane.className = "track-lane";
    const clips = state.clips.get(track.track_id) ?? [];
    for (const clip of clips) {
      const box = document.createElement("div");
      box.className = `clip${clip.clip_id === state.selectedClipId ? " is-selected" : ""}`;
      const left = (seconds(clip.timeline_start) / span) * 100;
      const width = Math.max((seconds(clip.timeline_duration) / span) * 100, 0.5);
      box.style.left = `${left}%`;
      box.style.width = `${width}%`;
      box.textContent = labelOf(clip);
      box.title = labelOf(clip);
      box.addEventListener("click", () => selectClip(clip.clip_id, track.track_id));
      lane.append(box);
    }
    const head1 = document.createElement("div");
    head1.className = "playhead";
    head1.style.left = `${(state.playhead / span) * 100}%`;
    lane.append(head1);
    row.append(head, lane);
    refs.tracks.append(row);
  }
  renderRuler();
}

function renderRuler() {
  const span = Math.max(state.duration, 1);
  refs.ruler.innerHTML = "";
  const steps = 8;
  for (let index = 0; index <= steps; index += 1) {
    const tick = document.createElement("span");
    tick.className = "tick";
    tick.style.left = `${(index / steps) * 100}%`;
    tick.textContent = formatTime((span * index) / steps);
    refs.ruler.append(tick);
  }
}

function labelOf(clip) {
  if (clip.content?.text) return clip.content.text.slice(0, 40);
  if (clip.content?.media_id) {
    const item = state.media.find((candidate) => candidate.id === clip.content.media_id);
    // A clip whose media has not loaded yet keeps the word the editor uses for
    // an unnamed span rather than a uuid, which is unreadable in a lane 44 px tall.
    return item ? mediaName(item) : "Media";
  }
  return clip.content?.type ?? "Clip";
}

function selectClip(clipId, trackId) {
  state.selectedClipId = clipId;
  state.selectedTrackId = trackId;
  renderTimeline();
  renderInspector();
  seekTo(secondsOfClip(clipId));
}

function secondsOfClip(clipId) {
  for (const clips of state.clips.values()) {
    const clip = clips.find((candidate) => candidate.clip_id === clipId);
    if (clip) return seconds(clip.timeline_start);
  }
  return 0;
}

function renderInspector() {
  const clip = [...state.clips.values()].flat().find((c) => c.clip_id === state.selectedClipId);
  if (!clip) {
    refs.inspectorBody.innerHTML = `<p class="empty">Select a clip to inspect it.</p>`;
    return;
  }
  const rows = [
    ["Clip", labelOf(clip)],
    ["Start", formatTime(seconds(clip.timeline_start))],
    ["Duration", formatTime(seconds(clip.timeline_duration))],
    ["Track", trackLabel(state.selectedTrackId)],
  ];
  refs.inspectorBody.innerHTML = "";
  for (const [name, value] of rows) {
    const row = document.createElement("div");
    row.className = "row";
    row.innerHTML = `<span class="row-name"></span><span class="row-meta"></span>`;
    row.querySelector(".row-name").textContent = name;
    row.querySelector(".row-meta").textContent = value;
    refs.inspectorBody.append(row);
  }
}

function formatTime(totalSeconds) {
  const whole = Math.max(0, totalSeconds);
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor((whole % 3600) / 60);
  const secs = Math.floor(whole % 60);
  const frames = Math.floor((whole % 1) * 24);
  const pad = (value) => String(value).padStart(2, "0");
  return `${pad(hours)}:${pad(minutes)}:${pad(secs)}:${pad(frames)}`;
}

function seekTo(position) {
  state.playhead = Math.min(Math.max(position, 0), Math.max(state.duration, 0));
  refs.scrub.value = String(state.playhead);
  refs.timecode.textContent = formatTime(state.playhead);
  for (const playhead of document.querySelectorAll(".playhead")) {
    const span = Math.max(state.duration, 1);
    playhead.style.left = `${(state.playhead / span) * 100}%`;
  }
  requestFrame();
}

/** Asks the host's preview runtime for the picture at the playhead. */
const FRAME_DEBOUNCE_MS = 60;
let frameTimer = null;

function requestFrame() {
  if (frameTimer !== null) clearTimeout(frameTimer);
  frameTimer = setTimeout(drawFrame, FRAME_DEBOUNCE_MS);
}

async function drawFrame() {
  frameTimer = null;
  const numerator = Math.round(state.playhead * 24000);
  const denominator = 24000;
  const key = `${numerator}/${denominator}`;
  if (key === state.lastFrameKey) return;
  state.lastFrameKey = key;
  const url = `/api/preview/frame?numerator=${numerator}&denominator=${denominator}&max_width=1280`;
  try {
    const response = await fetch(url);
    if (!response.ok) {
      refs.frame.removeAttribute("src");
      refs.viewerEmpty.textContent = "The host has no picture at this position.";
      refs.viewerEmpty.style.display = "block";
      return;
    }
    const blob = await response.blob();
    const objectUrl = URL.createObjectURL(blob);
    const previous = refs.frame.dataset.objectUrl;
    refs.frame.src = objectUrl;
    refs.frame.dataset.objectUrl = objectUrl;
    refs.viewerEmpty.style.display = "none";
    if (previous) URL.revokeObjectURL(previous);
  } catch {
    refs.frame.removeAttribute("src");
  }
}

function startPlayback() {
  if (state.playing) return;
  state.playing = true;
  refs.play.textContent = "Pause";
  const began = performance.now() - state.playhead * 1000;
  const tick = () => {
    if (!state.playing) return;
    const position = (performance.now() - began) / 1000;
    if (position >= state.duration) {
      seekTo(state.duration);
      stopPlayback();
      return;
    }
    seekTo(position);
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

function stopPlayback() {
  state.playing = false;
  refs.play.textContent = "Play";
  requestFrame();
}

function subscribe() {
  const events = new EventSource("/api/events");
  events.addEventListener("project_changed", (event) => {
    const payload = JSON.parse(event.data);
    setStatus(`edited · rev ${payload.project_revision}`, payload.dirty ? "" : "is-live");
    if (state.summary && payload.project_revision !== state.summary.project_revision) {
      state.summary.dirty = payload.dirty;
      state.summary.project_revision = payload.project_revision;
      refs.revision.textContent = `rev ${payload.project_revision}`;
      refs.save.disabled = !payload.dirty;
      refreshAfterEdit();
    }
  });
  events.addEventListener("project_saved", (event) => {
    const payload = JSON.parse(event.data);
    setStatus("saved", "is-live");
    if (state.summary) state.summary.dirty = false;
    refs.revision.textContent = `rev ${payload.project_revision}`;
    refs.save.disabled = true;
  });
  events.onopen = () => setStatus("live", "is-live");
  events.onerror = () => setStatus("reconnecting", "is-down");
}

let refreshTimer = null;
function refreshAfterEdit() {
  if (refreshTimer !== null) return;
  refreshTimer = setTimeout(async () => {
    refreshTimer = null;
    await Promise.all([loadMedia(), loadTimeline()]);
    renderInspector();
  }, 120);
}

function applyTool(tool) {
  state.tool = tool;
  for (const item of document.querySelectorAll(".rail-item")) {
    item.classList.toggle("is-selected", item.dataset.tool === tool);
  }
  refs.leftPanelTitle.textContent =
    { Media: "Media library", Text: "Text", Audio: "Audio", Motion: "Motion", Scopes: "Scopes", Levels: "Levels" }[
      tool
    ] ?? tool;
  if (tool !== "Media") {
    refs.mediaList.innerHTML = `<p class="empty">${tool} lives in the desktop editor for now. This panel mirrors the frame and the timeline.</p>`;
  } else {
    renderMedia();
  }
}

refs.save.addEventListener("click", async () => {
  try {
    const result = await send("/api/save", {});
    setStatus("saved", "is-live");
    refs.revision.textContent = `rev ${result.project_revision}`;
    refs.save.disabled = true;
    if (state.summary) state.summary.dirty = false;
  } catch (error) {
    setStatus(error.code ?? "save failed", "is-down");
  }
});

/**
 * Runs one editing command and then asks the host again.
 *
 * The page does not guess what an edit did to the document: it sends the core's
 * command with the revision it last saw and reloads. A stale revision answers `409`
 * with the current one, which is the same refusal a second window gets, and the
 * reload is what makes the two views agree again.
 */
async function edit(id, args) {
  try {
    await command(id, args);
    await Promise.all([loadMedia(), loadTimeline()]);
    renderInspector();
    return true;
  } catch (error) {
    setStatus(error.code ?? "refused", "is-down");
    return false;
  }
}

/** The clip under the playhead on a track, which is what `S` splits. */
function clipAtPlayhead() {
  for (const [trackId, clips] of state.clips) {
    for (const clip of clips) {
      const start = seconds(clip.timeline_start);
      const end = start + seconds(clip.timeline_duration);
      if (state.playhead > start && state.playhead < end) {
        return { clip, trackId };
      }
    }
  }
  return null;
}

const splitAtPlayhead = async () => {
  const target = clipAtPlayhead();
  if (!target) return setStatus("nothing under the playhead", "is-down");
  // `timeline.clip.split` takes the id the new right-hand clip will have; the
  // desktop's own split generates it in Rust, so generating one here is the same
  // contract, not a second rule.
  await edit("timeline.clip.split", {
    clip_id: target.clip.clip_id,
    new_clip_id: crypto.randomUUID(),
    timeline_time: { numerator: Math.round(state.playhead * 1000), denominator: 1000 },
  });
};

const deleteSelected = async () => {
  if (!state.selectedClipId) return setStatus("select a clip first", "is-down");
  const removed = await edit("timeline.clip.delete", { clip_id: state.selectedClipId });
  if (removed) {
    state.selectedClipId = null;
    renderInspector();
  }
};

const undo = () => edit("history.undo", {});
const redo = () => edit("history.redo", {});

refs.undo.addEventListener("click", () => void undo());
refs.redo.addEventListener("click", () => void redo());

// The editing chords the desktop window answers, answered here through the same
// commands. A letter only reaches these when no field has focus, which is the
// same rule `app_shell.dart` states for its own editing verbs.
window.addEventListener("keydown", (event) => {
  const typing = ["INPUT", "TEXTAREA"].includes(event.target?.tagName);
  const modify = event.ctrlKey || event.metaKey;
  if (modify && event.key.toLowerCase() === "z") {
    event.preventDefault();
    void (event.shiftKey ? redo() : undo());
    return;
  }
  if (typing) return;
  if (modify && event.key.toLowerCase() === "b") {
    event.preventDefault();
    void splitAtPlayhead();
    return;
  }
  if (!modify && event.key.toLowerCase() === "s") {
    event.preventDefault();
    void splitAtPlayhead();
    return;
  }
  if (!modify && (event.key === "Delete" || event.key === "Backspace")) {
    event.preventDefault();
    void deleteSelected();
  }
});

refs.play.addEventListener("click", () => {
  if (state.playing) stopPlayback();
  else startPlayback();
});

refs.scrub.addEventListener("input", () => {
  const position = Number(refs.scrub.value);
  if (state.playing) stopPlayback();
  seekTo(position);
});

for (const item of document.querySelectorAll(".rail-item")) {
  item.addEventListener("click", () => applyTool(item.dataset.tool));
}

(async () => {
  try {
    await loadSession();
    seekTo(0);
    subscribe();
    setStatus("live", "is-live");
  } catch (error) {
    setStatus(error.code ?? "unavailable", "is-down");
    refs.viewerEmpty.textContent = error.message;
  }
})();

/* The one edit this surface owns end to end: renaming the project.
 *
 * It is here to prove the path rather than to be the whole editor. The renaming
 * command is the core's, so the web surface cannot rename a project the desktop
 * would refuse to rename. */
async function renameProject(name) {
  await command("project.rename", { name });
  reconcileSummary({ ...state.summary, name });
}

void renameProject;

/* Exposed for the host's own smoke check and for a person at a console. */
window.orRemote = {
  state,
  query,
  command,
  seekTo,
  loadSession,
  renameProject,
  splitAtPlayhead,
  deleteSelected,
  undo,
  redo,
};
