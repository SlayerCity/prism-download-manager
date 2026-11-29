import { directVideoPreviewUrl, loadVideoPreview } from './video-preview';
import { audioPreviewUrl } from './audio-preview';
import { api, sendInternal } from '../shared/api';
import { icons, prismMark } from '../shared/icons';
import { type MediaItem, humanSize } from '../shared/media';
import type { ActionResult, ConnectionInfo, PopupState } from '../shared/messages';
import type { BatchKind } from '../shared/protocol';

const app = document.getElementById('app')!;
let tabId = -1;
let state: PopupState | null = null;
let busy = false;

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);
}

function toast(text: string, bad = false): void {
  let t = document.querySelector<HTMLDivElement>('.toast');
  if (!t) {
    t = document.createElement('div');
    t.className = 'toast glass';
    t.setAttribute('role', 'status');
    document.body.append(t);
  }
  t.textContent = text;
  t.classList.toggle('bad', bad);
  t.classList.add('show');
  clearTimeout(Number(t.dataset.timer));
  t.dataset.timer = String(setTimeout(() => t!.classList.remove('show'), 2200));
}

function chip(c: ConnectionInfo): string {
  if (c.state === 'connected') return `<span class="chip ok" id="conn" data-state="connected"><span class="dot"></span>Connected${c.appVersion ? ` · v${esc(c.appVersion)}` : ''}</span>`;
  if (c.state === 'unknown') return `<span class="chip unknown" id="conn" data-state="unknown"><span class="dot"></span>Checking…</span>`;
  return `<span class="chip bad" id="conn" data-state="${c.state}"><span class="dot"></span>Not connected</span>`;
}

function alertCard(c: ConnectionInfo): string {
  if (c.state === 'connected' || c.state === 'unknown') return '';
  const missing = c.state === 'host_missing';
  const startFailed = c.state === 'host_start_failed';
  const title = missing ? 'Browser integration isn’t installed'
    : startFailed ? 'The browser couldn’t start the Prism helper' : 'Prism isn’t reachable';
  const hint = missing
    ? 'Fix: open Prism › Settings › Browser integration and click Repair.'
    : startFailed
      ? 'Open Prism › Settings › Browser integration › Repair, then restart your browser. Downloads stay in the browser meanwhile.'
      : 'Start Prism, or open Prism › Settings › Browser integration › Repair. Downloads stay in the browser meanwhile.';
  return `<section class="alert glass" id="fix">
    <span class="ic">${icons.alert(18)}</span><b>${title}</b>
    <p>${hint}${c.error ? `<br><span class="small">Details: ${esc(c.error)}</span>` : ''}</p>
    <div class="actions">
      ${missing || startFailed ? '' : `<button class="btn primary" data-act="launch">${icons.external(14)}Start Prism</button>`}
      <button class="btn" data-act="retry">${icons.refresh(14)}Retry</button>
    </div>
  </section>`;
}

function kindIcon(m: MediaItem): string {
  if (m.kind === 'audio') return icons.audio(16);
  if (m.kind === 'hls' || m.kind === 'dash') return icons.stream(16);
  return icons.film(16);
}

function mediaMeta(m: MediaItem): string {
  const format = /^(?:audio|video)\/([a-z0-9.+-]{1,24})(?:;|$)/i.exec(m.mime ?? '')?.[1]?.toUpperCase();
  const kind = m.kind === 'hls' ? 'HLS' : m.kind === 'dash' ? 'DASH' : format ? (m.kind === 'audio' ? 'Audio' : 'Video') : m.mime || m.kind;
  return [kind, format, m.quality, humanSize(m.size)].filter(Boolean).join(' · ');
}

function render(): void {
  if (!state) return;
  stopAudioPreview();
  stopVideoPlayback();
  const { connection, media, state: st } = state;
  const capturing = st.settings.captureEnabled && !st.paused;
  app.innerHTML = `
    <header class="top">
      <span class="tile">${prismMark(24)}</span>
      <div class="brand"><b>Prism</b><span class="muted">Download manager</span></div>
      ${chip(connection)}
    </header>
    ${alertCard(connection)}
    <section class="row glass">
      <div class="tx"><b>Capture downloads</b><span>${
        !st.settings.captureEnabled ? 'Disabled in settings' : st.paused ? 'Paused — the browser downloads files itself' : st.settings.holdToCapture ? 'Hold the capture key while clicking a download link' : 'Matching files open in Prism'
      }</span></div>
      <label class="switch" title="Pause capture"><input type="checkbox" id="capture" ${capturing ? 'checked' : ''} ${
        st.settings.captureEnabled ? '' : 'disabled'
      } aria-label="Capture downloads"><span></span></label>
    </section>
    <section class="section glass">
      <h2>Media on this page <span class="count" id="media-count">${media.length}</span></h2>
      ${state.tabUrl && /^https?:/.test(state.tabUrl) ? `<button class="btn preview-images" data-act="preview-images" aria-expanded="false">${icons.image(14)}Preview page images</button>` : ''}
      <div class="list" id="media">${
        media.length
          ? media
              .map(
                (m) => `<div class="media" data-key="${esc(m.key)}">
                  <span class="kind">${kindIcon(m)}</span>
                  <span class="tx"><span class="name" title="${esc(m.url)}">${esc(m.name)}</span><span class="meta">${esc(mediaMeta(m))}</span></span>
                  ${m.kind === 'video' && state?.tabUrl && samePreviewOrigin(m.url, state.tabUrl) ? `<button class="btn" data-act="preview" data-key="${esc(m.key)}" aria-label="Preview video" aria-expanded="false">${icons.film(14)}</button>` : ''}
                  ${m.kind === 'audio' && state?.tabUrl && audioPreviewUrl(m.url, state.tabUrl) ? `<button class="btn" data-act="preview-audio" data-key="${esc(m.key)}" aria-pressed="false" title="Play an anonymous audio preview">Play</button>` : ''}
                  ${m.kind === 'video' && state?.tabUrl && directVideoPreviewUrl(m.url, state.tabUrl) ? `<button class="btn" data-act="preview-play-video" data-key="${esc(m.key)}" aria-pressed="false" title="Load up to 16 MiB without credentials">Play</button>` : ''}
                  <button class="btn" data-act="media" data-key="${esc(m.key)}">${icons.download(14)}Download</button>
                </div>`,
              )
              .join('')
          : `<div class="empty"><b>No media detected yet</b>Play a video or audio on the page and it will show up here.</div>`
      }</div>
    </section>
    <section class="grab">
      <button class="btn" data-act="collect" data-mode="links">${icons.link(18)}All links</button>
      <button class="btn" data-act="collect" data-mode="images">${icons.image(18)}All images</button>
      <button class="btn" data-act="collect" data-mode="videos">${icons.film(18)}All videos</button>
    </section>
    <footer class="foot">
      <button class="btn ghost" data-act="open">${prismMark(16)}Open Prism</button>
      <span class="spacer"></span>
      <button class="btn ghost icon" data-act="options" title="Options" aria-label="Options">${icons.gear(16)}</button>
    </footer>`;
}

async function load(): Promise<void> {
  const s = await sendInternal<PopupState>({ kind: 'popupState', tabId });
  if (s) {
    state = s;
    render();
  }
}

async function refreshStatus(): Promise<void> {
  const c = await sendInternal<ConnectionInfo>({ kind: 'refreshStatus' });
  if (c && state) {
    state.connection = c;
    render();
  }
}

async function act(el: HTMLElement): Promise<void> {
  if (busy) return;
  const a = el.dataset.act;
  if (a === 'options') {
    await api.runtime.openOptionsPage();
    return;
  }
  busy = true;
  (el as HTMLButtonElement).disabled = true;
  try {
    let r: ActionResult | undefined;
    switch (a) {
      case 'media':
        r = await sendInternal<ActionResult>({ kind: 'downloadMedia', tabId, key: el.dataset.key! });
        if (r?.ok) toast('Sent to Prism');
        break;
      case 'collect':
        r = await sendInternal<ActionResult>({ kind: 'collect', tabId, mode: el.dataset.mode as BatchKind });
        if (r?.ok) toast(r.count ? `Sent ${r.count} item${r.count === 1 ? '' : 's'} to Prism` : 'Nothing found on this page');
        break;
      case 'open':
      case 'launch':
        r = await sendInternal<ActionResult>({ kind: 'openApp', page: 'main' });
        if (r?.ok) {
          if (a === 'open') window.close();
          else await refreshStatus();
        }
        break;
      case 'retry':
        await refreshStatus();
        r = { ok: true };
        break;
    }
    if (r && !r.ok) toast(r.error ?? 'Something went wrong', true);
    if (!r) toast('Prism extension is restarting — try again', true);
  } finally {
    busy = false;
    (el as HTMLButtonElement).disabled = false;
    if (a !== 'retry' && a !== 'launch') void refreshStatus();
  }
}

function samePreviewOrigin(media: string, page: string): boolean {
  try {
    const url = new URL(media);
    return ['http:', 'https:'].includes(url.protocol) && !url.username && !url.password && url.origin === new URL(page).origin;
  } catch { return false; }
}

async function showPreview(button: HTMLButtonElement): Promise<void> {
  const media = state?.media.find((m) => m.key === button.dataset.key);
  const row = button.closest('.media');
  if (!media || !row) return;
  const current = row.querySelector('.media-preview:not(.video-playback)');
  if (current) { current.remove(); button.setAttribute('aria-expanded', 'false'); return; }
  button.disabled = true;
  try {
    const result = await api.tabs.sendMessage(tabId, { kind: 'localMediaPreview', url: media.url }, { frameId: 0 }) as { frame?: string; width?: number; height?: number; duration?: number; title?: string } | null;
    if (!button.isConnected) return;
    const frame = typeof result?.frame === 'string' && result.frame.length <= 96 * 1024
      && /^data:image\/jpeg;base64,[A-Za-z0-9+/=]+$/.test(result.frame) ? result.frame : null;
    const title = typeof result?.title === 'string' ? result.title.trim().slice(0, 120) : '';
    const { width, height } = result ?? {};
    const dimensions = typeof width === 'number' && typeof height === 'number'
      && Number.isSafeInteger(width) && Number.isSafeInteger(height) && width > 0 && height > 0
      ? `${width} × ${height}` : '';
    const seconds = typeof result?.duration === 'number' && Number.isFinite(result.duration) && result.duration > 0
      ? Math.floor(result.duration) : null;
    if (!frame && !title && !dimensions && seconds === null) {
      toast('No loaded preview available for this video');
      return;
    }
    app.querySelector('.media-preview:not(.video-playback)')?.remove();
    app.querySelector('[data-act=preview][aria-expanded=true]')?.setAttribute('aria-expanded', 'false');
    const preview = document.createElement('div');
    preview.className = 'media-preview';
    if (frame) {
      const image = document.createElement('img');
      image.src = frame;
      image.alt = 'Video preview';
      preview.append(image);
    }
    const metadata = [title, dimensions, seconds === null ? '' : `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`];
    preview.append(metadata.filter(Boolean).join(' · '));
    row.append(preview);
    button.setAttribute('aria-expanded', 'true');
  } catch { toast('No loaded preview available for this video'); }
  finally { button.disabled = false; }
}

let previewRequest = 0;
async function showLoadedImages(button: HTMLButtonElement): Promise<void> {
  const existing = button.parentElement?.querySelector('.loaded-image-previews');
  if (existing) { existing.remove(); button.setAttribute('aria-expanded', 'false'); return; }
  const request = ++previewRequest;
  button.disabled = true;
  try {
    const result: unknown = await api.tabs.sendMessage(tabId, { kind: 'loadedImagePreviews' }, { frameId: 0 });
    if (!button.isConnected || request !== previewRequest) return;
    const panel = document.createElement('div');
    panel.className = 'loaded-image-previews';
    const enlarged = document.createElement('div');
    enlarged.className = 'loaded-image-enlarged';
    enlarged.hidden = true;
    let selected: HTMLButtonElement | undefined;
    if (Array.isArray(result)) for (const item of result.slice(0, 12)) {
      if (typeof item?.frame !== 'string' || item.frame.length > 96 * 1024 || !/^data:image\/jpeg;base64,[A-Za-z0-9+/=]+$/.test(item.frame)) continue;
      const image = document.createElement('img');
      image.src = item.frame;
      image.alt = typeof item.label === 'string' && item.label ? item.label.slice(0, 120) : 'Image from the current page';
      const thumbnail = document.createElement('button');
      thumbnail.type = 'button';
      thumbnail.className = 'btn loaded-image-thumbnail';
      thumbnail.setAttribute('aria-expanded', 'false');
      thumbnail.setAttribute('aria-label', `Enlarge image ${panel.childElementCount + 1}: ${image.alt}`);
      thumbnail.append(image);
      thumbnail.addEventListener('click', () => {
        const closing = selected === thumbnail;
        selected?.setAttribute('aria-expanded', 'false');
        selected = closing ? undefined : thumbnail;
        enlarged.hidden = closing;
        if (closing) { enlarged.replaceChildren(); return; }
        thumbnail.setAttribute('aria-expanded', 'true');
        enlarged.replaceChildren(image.cloneNode());
      });
      panel.append(thumbnail);
    }
    if (!panel.childElementCount) { toast('No loaded same-origin images available'); return; }
    panel.append(enlarged);
    button.after(panel);
    button.setAttribute('aria-expanded', 'true');
  } catch { toast('No loaded same-origin images available'); }
  finally { button.disabled = false; }
}

let audioPreview: { audio: HTMLAudioElement; button: HTMLButtonElement } | null = null;

function stopAudioPreview(): void {
  const current = audioPreview;
  if (!current) return;
  audioPreview = null;
  current.audio.pause();
  current.audio.removeAttribute('src');
  current.audio.load();
  current.button.textContent = 'Play';
  current.button.setAttribute('aria-pressed', 'false');
}

function playAudioPreview(button: HTMLButtonElement): void {
  if (audioPreview?.button === button) { stopAudioPreview(); return; }
  const media = state?.media.find((m) => m.key === button.dataset.key);
  const url = media?.kind === 'audio' && state?.tabUrl ? audioPreviewUrl(media.url, state.tabUrl) : null;
  if (!url) return;
  stopAudioPreview();
  stopVideoPlayback();
  const audio = document.createElement('audio');
  audio.crossOrigin = 'anonymous';
  audio.preload = 'none';
  audioPreview = { audio, button };
  const failed = () => {
    if (audioPreview?.audio !== audio) return;
    stopAudioPreview();
    toast('This audio can’t be previewed anonymously');
  };
  audio.addEventListener('error', failed, { once: true });
  audio.addEventListener('ended', () => { if (audioPreview?.audio === audio) stopAudioPreview(); }, { once: true });
  audio.src = url;
  button.textContent = 'Stop';
  button.setAttribute('aria-pressed', 'true');
  void audio.play().catch(failed);
}

let videoPlayback: { controller: AbortController; button: HTMLButtonElement; panel?: HTMLDivElement; objectUrl?: string } | null = null;

function stopVideoPlayback(): void {
  const current = videoPlayback;
  if (!current) return;
  videoPlayback = null;
  current.controller.abort();
  current.panel?.querySelector('video')?.pause();
  current.panel?.remove();
  if (current.objectUrl) URL.revokeObjectURL(current.objectUrl);
  current.button.textContent = 'Play';
  current.button.setAttribute('aria-pressed', 'false');
}

async function playVideoPreview(button: HTMLButtonElement): Promise<void> {
  if (videoPlayback?.button === button) { stopVideoPlayback(); return; }
  const media = state?.media.find((m) => m.key === button.dataset.key);
  const tabUrl = state?.tabUrl;
  const row = button.closest('.media');
  if (media?.kind !== 'video' || !tabUrl || !row) return;
  stopVideoPlayback();
  stopAudioPreview();
  const controller = new AbortController();
  const current: NonNullable<typeof videoPlayback> = { controller, button };
  videoPlayback = current;
  button.textContent = 'Cancel';
  button.setAttribute('aria-pressed', 'true');
  const timeout = window.setTimeout(() => controller.abort(), 20_000);
  const failed = () => {
    if (videoPlayback !== current) return;
    stopVideoPlayback();
    toast('Anonymous preview unavailable for this video');
  };
  try {
    const blob = await loadVideoPreview(media.url, tabUrl, controller.signal);
    if (!button.isConnected || videoPlayback !== current) return;
    const panel = document.createElement('div');
    panel.className = 'media-preview video-playback';
    const video = document.createElement('video');
    video.controls = true;
    video.muted = true;
    video.playsInline = true;
    video.setAttribute('aria-label', 'Video preview');
    video.addEventListener('error', failed, { once: true });
    current.objectUrl = URL.createObjectURL(blob);
    video.src = current.objectUrl;
    current.panel = panel;
    panel.append(video);
    row.append(panel);
    button.textContent = 'Close';
    // The controls remain available if the browser blocks playback after the download.
    void video.play().catch(() => {});
  } catch { failed(); }
  finally { window.clearTimeout(timeout); }
}

window.addEventListener('pagehide', () => { stopAudioPreview(); stopVideoPlayback(); });

app.addEventListener('click', (e) => {
  const el = (e.target as HTMLElement).closest<HTMLElement>('[data-act]');
  if (el?.dataset.act === 'preview' && e.isTrusted) void showPreview(el as HTMLButtonElement);
  else if (el?.dataset.act === 'preview-audio' && e.isTrusted) playAudioPreview(el as HTMLButtonElement);
  else if (el?.dataset.act === 'preview-play-video' && e.isTrusted) void playVideoPreview(el as HTMLButtonElement);
  else if (el?.dataset.act === 'preview-images' && e.isTrusted) void showLoadedImages(el as HTMLButtonElement);
  else if (el && !el.dataset.act?.startsWith('preview')) void act(el);
});
app.addEventListener('change', async (e) => {
  const t = e.target as HTMLInputElement;
  if (t.id === 'capture') {
    await sendInternal({ kind: 'setPaused', paused: !t.checked });
    await load();
  }
});

(async () => {
  const q = new URLSearchParams(location.search).get('tabId');
  if (q) tabId = Number(q);
  else {
    const [tab] = await api.tabs.query({ active: true, currentWindow: true });
    tabId = tab?.id ?? -1;
  }
  await load();
  await refreshStatus();
})();
