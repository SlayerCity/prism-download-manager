/** Don't replay credentials, tokenized URLs, manifest requests or private-looking addresses. */
export function audioPreviewUrl(raw: string, tabUrl: string): string | null {
  try {
    const url = new URL(raw);
    const host = url.hostname.replace(/\.$/, '');
    if (url.protocol !== 'https:' || url.origin !== new URL(tabUrl).origin || url.port ||
        url.username || url.password || url.search || url.hash || !host.includes('.') ||
        /^[\d.]+$/.test(host) || /(?:^|\.)(localhost|local|lan|internal|home\.arpa)$/.test(host)) return null;
    return url.href;
  } catch { return null; }
}
