import { afterEach, describe, expect, it, vi } from 'vitest';
import { directVideoPreviewUrl, loadVideoPreview } from '../src/popup/video-preview';

const tab = 'https://www.example.com/watch';
const video = 'https://www.example.com/video.mp4';
const signal = new AbortController().signal;

afterEach(() => vi.unstubAllGlobals());

describe('direct video preview', () => {
  it('rejects cross-origin, tokenized, and adaptive streams', () => {
    expect(directVideoPreviewUrl(video, tab)).toBe(video);
    for (const url of [video + '?token=x', video.replace('www.', 'cdn.'), video.replace('mp4', 'm3u8')]) {
      expect(directVideoPreviewUrl(url, tab)).toBeNull();
    }
  });
  it('uses a single credential-free, non-redirecting request and returns only video bytes', async () => {
    const fetch = vi.fn().mockResolvedValue(new Response(new Uint8Array([1, 2]), { headers: { 'content-type': 'video/mp4' } }));
    vi.stubGlobal('fetch', fetch);
    const blob = await loadVideoPreview(video, tab, signal);
    expect([blob.type, blob.size]).toEqual(['video/mp4', 2]);
    expect(fetch).toHaveBeenCalledExactlyOnceWith(video, {
      credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer', cache: 'no-store', signal,
    });
  });
  it('cancels the body when an unbounded response crosses the cap', async () => {
    const cancel = vi.fn();
    const body = new ReadableStream({
      start(controller) { controller.enqueue(new Uint8Array(16 * 1024 * 1024 + 1)); }, cancel,
    });
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(body, { headers: { 'content-type': 'video/mp4' } })));
    await expect(loadVideoPreview(video, tab, signal)).rejects.toThrow('too large');
    expect(cancel).toHaveBeenCalledOnce();
  });
  it('rejects non-video content even if the URL has a video suffix', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('<html>')));
    await expect(loadVideoPreview(video, tab, signal)).rejects.toThrow('Unsupported');
  });
});
