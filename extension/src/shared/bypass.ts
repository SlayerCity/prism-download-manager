/**
 * Remembers recent "let the browser handle it" clicks (link clicked while the
 * bypass modifier was held). Entries with a URL match that download for a
 * while (redirect chains, slow servers); entries without a URL (modifier held
 * but no link found) only cover a short window.
 */
export class BypassTracker {
  private entries: Array<{ url?: string; ts: number }> = [];

  constructor(
    private readonly urlTtlMs = 15_000,
    private readonly anyTtlMs = 2_500,
    private readonly now: () => number = Date.now,
  ) {}

  record(url?: string, ts = this.now()): void {
    this.prune();
    this.entries.push(url ? { url: normalize(url), ts } : { ts });
    if (this.entries.length > 50) this.entries.shift();
  }

  /** True when a recent bypass click applies to a download with these URLs. Does not consume. */
  isActive(urls: Array<string | undefined>): boolean {
    this.prune();
    const t = this.now();
    const wanted = urls.filter((u): u is string => !!u).map(normalize);
    return this.entries.some((e) => (e.url ? wanted.includes(e.url) : t - e.ts <= this.anyTtlMs));
  }

  private prune(): void {
    const t = this.now();
    this.entries = this.entries.filter((e) => t - e.ts <= (e.url ? this.urlTtlMs : this.anyTtlMs));
  }
}

function normalize(u: string): string {
  const i = u.indexOf('#');
  return i >= 0 ? u.slice(0, i) : u;
}

/** A held click grants one matching browser request, never another tab or frame. */
export class CaptureIntentTracker {
  private entries: Array<{ url: string; tab: number; frame: number; ts: number }> = [];
  private readonly ttlMs = 15_000;

  constructor(private readonly now: () => number = Date.now) {}

  record(url: string, tab: number, frame: number, ts: number): void {
    this.prune();
    const now = this.now();
    if (!/^https?:\/\//i.test(url) || url.length > 8192 || tab < 0 || frame < 0 || !Number.isFinite(ts) || ts > now || now - ts > 1000) return;
    this.entries.push({ url: normalize(url), tab, frame, ts });
    if (this.entries.length > 50) this.entries.shift();
  }

  consume(urls: Array<string | undefined>, tab: number, frame: number, requestTime: number): boolean {
    this.prune();
    if (!Number.isFinite(requestTime)) return false;
    const wanted = urls.filter((u): u is string => !!u).map(normalize);
    const i = this.entries.findIndex((e) => e.tab === tab && e.frame === frame && e.ts <= requestTime && wanted.includes(e.url));
    if (i < 0) return false;
    this.entries.splice(i, 1);
    return true;
  }

  private prune(): void {
    const now = this.now();
    this.entries = this.entries.filter((e) => now - e.ts <= this.ttlMs);
  }
}
