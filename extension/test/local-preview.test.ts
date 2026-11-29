import { describe, expect, it, vi } from 'vitest';
import { loadedImagePreviews, localPreview } from '../src/content/preview';

const url = 'https://example.org/video.mp4';
const frame = 'data:image/jpeg;base64,aGVsbG8=';
function fixture(readyState = 2, output = () => frame) {
  const draw = vi.fn();
  const canvas = { width: 0, height: 0, getContext: () => ({ drawImage: draw }), toDataURL: output };
  const video = { currentSrc: url, readyState, videoWidth: readyState ? 1920 : 0, videoHeight: readyState ? 1080 : 0, getAttribute: vi.fn<(name: string) => string | null>(() => null) };
  const doc = { location: new URL(url), querySelectorAll: vi.fn(() => [video]), createElement: () => canvas };
  return { doc: doc as unknown as Document, query: doc.querySelectorAll, canvas, draw, video };
}

describe('popup local preview', () => {
  it('uses only the existing loaded same-origin video and bounds its thumbnail', () => {
    const { doc, canvas, draw, video } = fixture();
    expect(localPreview(url, doc)).toEqual({ frame, width: 1920, height: 1080 });
    expect([canvas.width, canvas.height]).toEqual([240, 135]);
    expect(draw).toHaveBeenCalledWith(video, 0, 0, 240, 135);
  });
  it('uses an already decoded same-origin poster when a video has no decoded frame', () => {
    const { doc, query, draw, video } = fixture(1);
    const poster = 'https://example.org/poster.jpg';
    const image = { currentSrc: poster, complete: true, naturalWidth: 640, naturalHeight: 480 };
    Object.assign(video, { poster });
    query.mockImplementation((selector?: string) => (selector === 'img' ? [image] : [video]) as unknown as ReturnType<typeof query>);
    expect(localPreview(url, doc)).toEqual({ frame, width: 1920, height: 1080 });
    expect(draw).toHaveBeenCalledWith(image, 0, 0, 240, 180);
    draw.mockClear();
    Object.assign(video, { poster: 'https://other.example/poster.jpg' });
    expect(localPreview(url, doc)).toEqual({ width: 1920, height: 1080 });
    expect(draw).not.toHaveBeenCalled();
  });
  it('shows matched video metadata without decoding a frame or fetching anything', () => {
    const { doc, draw, video } = fixture(1);
    Object.assign(video, { duration: 125.5 });
    video.getAttribute.mockImplementation((name) => name === 'aria-label' ? '  Field \n recording  ' : 'Less specific title');
    expect(localPreview(url, doc)).toEqual({ width: 1920, height: 1080, duration: 125.5, title: 'Field recording' });
    expect(localPreview('https://example.org/unrelated.mp4', doc)).toBeNull();
    expect(draw).not.toHaveBeenCalled();
  });
  it('does not access cross-origin or unloaded video and falls back for origin-unclean frames', () => {
    const { doc, query, draw } = fixture(0);
    expect(localPreview('https://other.example/video.mp4', doc)).toBeNull();
    expect(query).not.toHaveBeenCalled();
    expect(localPreview(url, doc)).toBeNull();
    expect(draw).not.toHaveBeenCalled();
    expect(localPreview(url, fixture(2, () => { throw new Error('SecurityError'); }).doc)).toEqual({ width: 1920, height: 1080 });
  });
});

describe('loaded page image previews', () => {
  it('skips duplicate, cross-origin, unloaded, and tiny images without fetching', () => {
    const { doc, query, draw } = fixture();
    const good = { currentSrc: 'https://example.org/a.jpg', complete: true, naturalWidth: 640, naturalHeight: 480, alt: 'Landscape' };
    query.mockReturnValue([good, good, { ...good, currentSrc: 'https://other.example/b.jpg' }, { ...good, currentSrc: 'https://example.org/c.jpg', complete: false }, { ...good, currentSrc: 'https://example.org/d.jpg', naturalWidth: 1 }] as unknown as ReturnType<typeof query>);
    expect(loadedImagePreviews(doc)).toEqual([{ frame, width: 640, height: 480, label: 'Landscape' }]);
    expect(draw).toHaveBeenCalledTimes(1);
    expect(draw).toHaveBeenCalledWith(good, 0, 0, 240, 180);
  });
});
