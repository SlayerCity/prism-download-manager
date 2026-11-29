import { api, sendInternal } from '../shared/api';
import { prismMark } from '../shared/icons';
import type { CaptureSettings } from '../shared/protocol';
import { COMPACT_VIDEO_BUTTON_KEY, DEFAULT_SETTINGS, STATE_KEY, VIDEO_BUTTON_OPACITY_KEY, normalizeState, normalizeVideoButtonOpacity, type StoredState } from '../shared/settings';

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const form = $<HTMLFormElement>('form');
const status = $<HTMLSpanElement>('status');

$('mark').innerHTML = prismMark(40);

function setStatus(text: string, kind: '' | 'ok' | 'bad' = ''): void {
  status.textContent = text;
  status.className = `muted small ${kind}`;
}

function fill(s: CaptureSettings, st?: StoredState): void {
  $<HTMLInputElement>('captureEnabled').checked = s.captureEnabled;
  $<HTMLInputElement>('showVideoButton').checked = s.showVideoButton;
  $<HTMLSelectElement>('bypassKey').value = s.bypassKey;
  $<HTMLInputElement>('holdToCapture').checked = s.holdToCapture;
  $<HTMLTextAreaElement>('extensions').value = s.extensions.join(' ');
  $<HTMLTextAreaElement>('mimeTypes').value = s.mimeTypes.join('\n');
  $<HTMLInputElement>('minSize').value = String(Math.round(s.minSize / 1024));
  $<HTMLTextAreaElement>('excludedSites').value = s.excludedSites.join('\n');
  $<HTMLTextAreaElement>('videoSites').value = s.videoSites.join('\n');
  if (st) {
    $('source-line').textContent =
      st.settingsSource === 'app'
        ? `Settings follow the Prism app${st.appVersion ? ` (v${st.appVersion})` : ''}. Saving here overrides them locally.`
        : 'Using local settings. “Sync from Prism” goes back to the app’s settings.';
  }
}

function read(): Partial<CaptureSettings> {
  const lines = (id: string) => $<HTMLTextAreaElement>(id).value.split(/\n+/).map((s) => s.trim()).filter(Boolean);
  return {
    captureEnabled: $<HTMLInputElement>('captureEnabled').checked,
    showVideoButton: $<HTMLInputElement>('showVideoButton').checked,
    holdToCapture: $<HTMLInputElement>('holdToCapture').checked,
    bypassKey: $<HTMLSelectElement>('bypassKey').value as CaptureSettings['bypassKey'],
    extensions: $<HTMLTextAreaElement>('extensions').value.split(/[\s,;]+/).filter(Boolean),
    mimeTypes: lines('mimeTypes'),
    minSize: Math.max(0, Number($<HTMLInputElement>('minSize').value) || 0) * 1024,
    excludedSites: lines('excludedSites'),
    videoSites: lines('videoSites'),
  };
}

const compactVideoButton = $<HTMLInputElement>('compactVideoButton');
const videoButtonOpacity = $<HTMLInputElement>('videoButtonOpacity');
const videoButtonOpacityValue = $<HTMLOutputElement>('videoButtonOpacityValue');
const setOpacityValue = (value: unknown): void => {
  const opacity = normalizeVideoButtonOpacity(value);
  videoButtonOpacity.value = String(opacity);
  videoButtonOpacityValue.value = `${opacity}%`;
};
compactVideoButton.addEventListener('change', async () => {
  const checked = compactVideoButton.checked;
  compactVideoButton.disabled = true;
  try {
    await api.storage.local.set({ [COMPACT_VIDEO_BUTTON_KEY]: checked });
  } catch {
    compactVideoButton.checked = !checked;
    setStatus('Could not save compact video button preference.', 'bad');
  } finally {
    compactVideoButton.disabled = false;
  }
});

videoButtonOpacity.addEventListener('input', () => setOpacityValue(Number(videoButtonOpacity.value)));
let savedOpacity = 100;
videoButtonOpacity.addEventListener('change', async () => {
  const opacity = normalizeVideoButtonOpacity(Number(videoButtonOpacity.value));
  videoButtonOpacity.disabled = true;
  try {
    await api.storage.local.set({ [VIDEO_BUTTON_OPACITY_KEY]: opacity });
    savedOpacity = opacity;
    setStatus('Saved.', 'ok');
  } catch {
    setOpacityValue(savedOpacity);
    setStatus('Could not save video button opacity.', 'bad');
  } finally {
    videoButtonOpacity.disabled = false;
  }
});

async function load(): Promise<void> {
  const r = await api.storage.local.get([STATE_KEY, COMPACT_VIDEO_BUTTON_KEY, VIDEO_BUTTON_OPACITY_KEY]);
  compactVideoButton.checked = r[COMPACT_VIDEO_BUTTON_KEY] === true;
  savedOpacity = normalizeVideoButtonOpacity(r[VIDEO_BUTTON_OPACITY_KEY]);
  setOpacityValue(savedOpacity);
  const st = normalizeState(r[STATE_KEY]);
  fill(st.settings, st);
}

form.addEventListener('submit', async (e) => {
  e.preventDefault();
  const r = await sendInternal<{ ok: boolean; state?: StoredState; error?: string }>({ kind: 'saveSettings', settings: read() });
  if (r?.ok && r.state) {
    fill(r.state.settings, r.state);
    setStatus('Saved.', 'ok');
  } else setStatus(r?.error ?? 'Could not save.', 'bad');
});

$('reset').addEventListener('click', () => {
  fill(DEFAULT_SETTINGS);
  setStatus('Defaults restored — click Save to keep them.');
});

$('sync').addEventListener('click', async () => {
  setStatus('Asking Prism…');
  const r = await sendInternal<{ ok: boolean; state?: StoredState; error?: string }>({ kind: 'syncSettings' });
  if (r?.ok && r.state) {
    fill(r.state.settings, r.state);
    setStatus('Settings synced from Prism.', 'ok');
  } else setStatus(`Couldn’t reach Prism: ${r?.error ?? 'no answer'}. Is the app running?`, 'bad');
});

void load();
