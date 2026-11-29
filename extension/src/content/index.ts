/** Content script (all frames, document_start): bypass modifier + video button. */
import { api } from '../shared/api';
import { COMPACT_VIDEO_BUTTON_KEY, STATE_KEY, VIDEO_BUTTON_OPACITY_KEY, normalizeState, normalizeVideoButtonOpacity } from '../shared/settings';
import { initBypass, setBypassKey } from './bypass';
import { loadedImagePreviews, localPreview } from './preview';
import { VideoButton } from './video-button';

declare global {
  interface Window {
    __prismContentLoaded?: boolean;
  }
}

if (!window.__prismContentLoaded) {
  window.__prismContentLoaded = true;
  initBypass();
  const button = new VideoButton();

  const apply = (raw: unknown) => {
    const st = normalizeState(raw);
    setBypassKey(st.settings.bypassKey, st.settings.holdToCapture);
    button.setVideoSites(st.settings.videoSites);
    button.setExcludedSites(st.settings.excludedSites);
    const enable = () => button.setEnabled(st.settings.showVideoButton);
    if (document.documentElement) enable();
    else document.addEventListener('DOMContentLoaded', enable, { once: true });
  };

  api.storage.local
    .get([STATE_KEY, COMPACT_VIDEO_BUTTON_KEY, VIDEO_BUTTON_OPACITY_KEY])
    .then((r) => {
      button.setCompact(r[COMPACT_VIDEO_BUTTON_KEY] === true);
      button.setOpacity(normalizeVideoButtonOpacity(r[VIDEO_BUTTON_OPACITY_KEY]));
      apply(r[STATE_KEY]);
    })
    .catch(() => apply(undefined));
  api.storage.onChanged.addListener((changes, area) => {
    if (area !== 'local') return;
    if (changes[COMPACT_VIDEO_BUTTON_KEY]) button.setCompact(changes[COMPACT_VIDEO_BUTTON_KEY].newValue === true);
    if (changes[VIDEO_BUTTON_OPACITY_KEY]) button.setOpacity(normalizeVideoButtonOpacity(changes[VIDEO_BUTTON_OPACITY_KEY].newValue));
    if (changes[STATE_KEY]) apply(changes[STATE_KEY].newValue);
  });
  // Context menu "Download with Prism" on a video that has no downloadable URL (blob:).
  api.runtime.onMessage.addListener((msg: { kind?: string; url?: string } | undefined, sender, sendResponse) => {
    if (msg?.kind === 'loadedImagePreviews' && sender.id === api.runtime.id) {
      sendResponse(loadedImagePreviews());
      return false;
    }
    if (msg?.kind === 'localMediaPreview' && sender.id === api.runtime.id && typeof msg.url === 'string') {
      sendResponse(localPreview(msg.url));
      return false;
    }
    if (msg?.kind !== 'showVideoMenu') return false;
    sendResponse({ ok: button.openForContextMenu() });
    return false;
  });
}
