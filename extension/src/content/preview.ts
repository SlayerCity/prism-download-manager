function frameOf(element: CanvasImageSource, width: number, height: number, doc: Document) {
  const canvas = doc.createElement('canvas');
  const scale = Math.min(1, 240 / Math.max(width, height));
  canvas.width = Math.max(1, Math.round(width * scale));
  canvas.height = Math.max(1, Math.round(height * scale));
  try {
    const context = canvas.getContext('2d');
    if (!context) return null;
    context.drawImage(element, 0, 0, canvas.width, canvas.height);
    const frame = canvas.toDataURL('image/jpeg', 0.8);
    if (!frame.startsWith('data:image/jpeg;base64,') || frame.length > 96 * 1024) return null;
    return { frame, width, height };
  } catch {
    return null; // The browser rejects origin-unclean pixels.
  }
}

/** Return a bounded set of already-decoded same-origin stills; never fetch more images. */
export function loadedImagePreviews(doc: Document = document) {
  const seen = new Set<string>();
  const result: { frame: string; width: number; height: number; label: string }[] = [];
  for (const image of Array.from(doc.querySelectorAll('img')).slice(0, 256)) {
    if (result.length === 12) break;
    if (!image.complete || image.naturalWidth < 32 || image.naturalHeight < 32) continue;
    const source = sameOriginSource(image.currentSrc, doc);
    if (!source || seen.has(source.href)) continue;
    seen.add(source.href);
    const data = frameOf(image, image.naturalWidth, image.naturalHeight, doc);
    if (data) result.push({ ...data, label: image.alt.trim().slice(0, 120) });
  }
  return result;
}

function sameOriginSource(raw: string, doc: Document): URL | null {
  try {
    const source = new URL(raw);
    return ['http:', 'https:'].includes(source.protocol) && source.origin === doc.location.origin && !source.username && !source.password ? source : null;
  } catch { return null; }
}

/** Use a decoded frame or poster already in the active page, without fetching or starting playback. */
export function localPreview(raw: string, doc: Document = document) {
  const source = sameOriginSource(raw, doc);
  if (!source) return null;
  const video = Array.from(doc.querySelectorAll('video')).slice(0, 256).find((v) => v.currentSrc === source.href);
  if (!video) return null;
  let preview = video.readyState >= 2 && video.videoWidth && video.videoHeight
    ? frameOf(video, video.videoWidth, video.videoHeight, doc) : null;
  if (!preview && video.poster) {
    // Reuse the poster only if the page has also decoded it as an image.
    const poster = sameOriginSource(video.poster, doc);
    const image = poster && Array.from(doc.querySelectorAll('img')).slice(0, 256).find((img) =>
      img.complete && img.naturalWidth > 0 && img.naturalHeight > 0 && img.currentSrc === poster.href);
    if (image) preview = frameOf(image, image.naturalWidth, image.naturalHeight, doc);
  }
  if (!preview) return null;
  return Number.isFinite(video.duration) && video.duration > 0 ? { ...preview, duration: video.duration } : preview;
}
