import { audioPreviewUrl } from './audio-preview';

const MAX_BYTES = 16 * 1024 * 1024;
const VIDEO_TYPE = /^video\/(mp4|webm|ogg)$/i;

export function directVideoPreviewUrl(raw: string, tabUrl: string): string | null {
  const url = audioPreviewUrl(raw, tabUrl);
  return url && /\.(mp4|webm|ogv)$/i.test(new URL(url).pathname) ? url : null;
}

/** This download happens only on a click; playback from the blob makes no further requests. */
export async function loadVideoPreview(raw: string, tabUrl: string, signal: AbortSignal): Promise<Blob> {
  const url = directVideoPreviewUrl(raw, tabUrl);
  if (!url) throw new Error('Unsupported video URL');
  const response = await fetch(url, {
    credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer',
    cache: 'no-store', signal,
  });
  const type = response.headers.get('content-type')?.split(';')[0]?.trim() ?? '';
  const length = response.headers.get('content-length');
  if (response.status !== 200 || !VIDEO_TYPE.test(type) ||
      (length !== null && Number(length) > MAX_BYTES) || !response.body) {
    await response.body?.cancel();
    throw new Error('Unsupported or oversized video');
  }
  const reader = response.body.getReader();
  try {
    const parts: Uint8Array<ArrayBuffer>[] = [];
    let size = 0;
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > MAX_BYTES) throw new Error('Video is too large');
      parts.push(new Uint8Array(value));
    }
    if (!size) throw new Error('Empty video');
    return new Blob(parts, { type });
  } catch (error) {
    await reader.cancel().catch(() => {});
    throw error;
  } finally {
    reader.releaseLock();
  }
}
