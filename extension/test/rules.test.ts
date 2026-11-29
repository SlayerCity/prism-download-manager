import { describe, expect, it, test } from 'vitest';
import {
  decideCapture,
  fileExtension,
  filenameFromContentDisposition,
  filenameFromUrl,
  isAttachment,
  isHandoffUrl,
  matchesExtension,
  matchesMime,
  siteMatches,
} from '../src/shared/rules';
import { DEFAULT_SETTINGS, normalizeSettings, normalizeState } from '../src/shared/settings';

const S = DEFAULT_SETTINGS;
const ctx = { paused: false, bypass: false };

describe('file names and extensions', () => {
  it('extracts extensions from names, paths and URLs', () => {
    expect(fileExtension('setup.EXE')).toBe('EXE');
    expect(fileExtension('archive.tar.gz')).toBe('GZ');
    expect(fileExtension('C:\\Users\\me\\Downloads\\a.zip')).toBe('ZIP');
    expect(fileExtension('https://x.com/dl/file.iso?token=1#frag')).toBe('ISO');
    expect(fileExtension('https://x.com/download?id=5')).toBe('');
    expect(fileExtension('.bashrc')).toBe('');
    expect(fileExtension('noext')).toBe('');
    expect(fileExtension(undefined)).toBe('');
  });
  it('decodes URL file names', () => {
    expect(filenameFromUrl('https://x.com/a/My%20File.zip?x=1')).toBe('My File.zip');
    expect(filenameFromUrl('https://x.com/')).toBe('');
  });
  it('matches extension wildcards', () => {
    expect(matchesExtension('R01', S.extensions)).toBe(true);
    expect(matchesExtension('R15', S.extensions)).toBe(true);
    expect(matchesExtension('R2', S.extensions)).toBe(false);
    expect(matchesExtension('APPIMAGE', S.extensions)).toBe(true);
    expect(matchesExtension('HTML', S.extensions)).toBe(false);
    expect(matchesExtension('', S.extensions)).toBe(false);
  });
  it('parses Content-Disposition', () => {
    expect(filenameFromContentDisposition('attachment; filename="a b.zip"')).toBe('a b.zip');
    expect(filenameFromContentDisposition("attachment; filename*=UTF-8''%C5%BElu%C5%A5ou%C4%8Dk%C3%BD.zip")).toBe('žluťoučký.zip');
    expect(filenameFromContentDisposition('attachment; filename=plain.iso')).toBe('plain.iso');
    expect(filenameFromContentDisposition('inline')).toBeUndefined();
    expect(isAttachment('Attachment; filename=x')).toBe(true);
    expect(isAttachment('inline; filename=x')).toBe(false);
  });
});

describe('MIME matching', () => {
  it('handles prefixes and parameters', () => {
    expect(matchesMime('video/mp4', S.mimeTypes)).toBe(true);
    expect(matchesMime('audio/mpeg; charset=binary', S.mimeTypes)).toBe(true);
    expect(matchesMime('application/zip', S.mimeTypes)).toBe(true);
    expect(matchesMime('text/html', S.mimeTypes)).toBe(false);
    expect(matchesMime('application/x-foo', ['application/x-'])).toBe(true);
    expect(matchesMime('application/xml', ['application/x-'])).toBe(false);
    expect(matchesMime('image/png', ['image/*'])).toBe(true);
    expect(matchesMime(undefined, S.mimeTypes)).toBe(false);
  });
});

describe('site patterns', () => {
  it('matches hosts, subdomains, wildcards and URL globs', () => {
    expect(siteMatches('https://example.com/a', 'example.com')).toBe(true);
    expect(siteMatches('https://cdn.example.com/a', 'example.com')).toBe(true);
    expect(siteMatches('https://notexample.com/a', 'example.com')).toBe(false);
    expect(siteMatches('https://a.example.com/', '*.example.com')).toBe(true);
    expect(siteMatches('https://example.com/files/x.zip', 'https://example.com/files/*')).toBe(true);
    expect(siteMatches('https://example.com/other/x.zip', 'https://example.com/files/*')).toBe(false);
    expect(siteMatches('http://example.com/files/x.zip', 'example.com/files/')).toBe(true);
    expect(siteMatches('https://mirror3.dl.net/', 'mirror?.dl.net')).toBe(true);
  });
});

describe('decideCapture', () => {
  const base = { url: 'https://dl.example.com/file.zip', filename: 'file.zip', mime: 'application/zip', fileSize: 5_000_000 };

  it('captures image downloads with the defaults, including extensionless image responses', () => {
    expect(decideCapture({ url: 'https://x.com/photo.png', filename: 'photo.png', mime: 'image/png' }, S, ctx).capture).toBe(true);
    expect(decideCapture({ url: 'https://x.com/download?id=1', mime: 'image/jpeg' }, S, ctx).capture).toBe(true);
  });
  it('captures newly supported game package downloads by default', () => {
    for (const ext of ['mrpack', 'pext', 'pthm']) {
      expect(decideCapture({ url: `https://x.com/file.${ext}` }, S, ctx).capture).toBe(true);
    }
  });
  it('captures listed types', () => {
    expect(decideCapture(base, S, ctx).capture).toBe(true);
    expect(decideCapture({ url: 'https://x.com/get?id=1', mime: 'video/mp4' }, S, ctx).capture).toBe(true);
    expect(decideCapture({ url: 'https://x.com/get?id=1', filename: 'a.r01' }, S, ctx).capture).toBe(true);
  });
  it('leaves other types, blob/data URLs and POSTs to the browser', () => {
    expect(decideCapture({ url: 'https://x.com/a.html', mime: 'text/html' }, S, ctx).capture).toBe(false);
    expect(decideCapture({ ...base, url: 'blob:https://x.com/123' }, S, ctx).capture).toBe(false);
    expect(decideCapture({ ...base, url: 'data:application/zip;base64,AAAA' }, S, ctx).capture).toBe(false);
    expect(decideCapture({ ...base, method: 'POST' }, S, ctx).reason).toMatch(/POST/);
    expect(isHandoffUrl('ftp://x/y.zip')).toBe(true);
  });
  it('honours pause, bypass, disable, exclusions and minimum size', () => {
    expect(decideCapture(base, S, { paused: true, bypass: false }).capture).toBe(false);
    expect(decideCapture(base, S, { paused: false, bypass: true }).capture).toBe(false);
    expect(decideCapture(base, { ...S, captureEnabled: false }, ctx).capture).toBe(false);
    expect(decideCapture({ ...base, pageUrl: 'https://intranet.corp/x' }, { ...S, excludedSites: ['intranet.corp'] }, ctx).capture).toBe(false);
    expect(decideCapture(base, { ...S, excludedSites: ['example.com'] }, ctx).capture).toBe(false);
    expect(decideCapture({ ...base, fileSize: 1000 }, { ...S, minSize: 1 << 20 }, ctx).capture).toBe(false);
    // unknown size is captured even with a minimum
    expect(decideCapture({ ...base, fileSize: undefined }, { ...S, minSize: 1 << 20 }, ctx).capture).toBe(true);
  });
  it('uses the final URL extension after redirects', () => {
    expect(decideCapture({ url: 'https://x.com/dl?id=9', finalUrl: 'https://cdn.x.com/f/setup.msi' }, S, ctx).capture).toBe(true);
  });
});

describe('settings normalization', () => {
  it('fills defaults and cleans values', () => {
    const s = normalizeSettings({ extensions: '.zip, *.iso rar zip', minSize: -5, bypassKey: 'hyper', mimeTypes: ['Video/'] });
    expect(s.extensions).toEqual(['ZIP', 'ISO', 'RAR']);
    expect(s.minSize).toBe(DEFAULT_SETTINGS.minSize);
    expect(s.bypassKey).toBe('alt');
    expect(s.mimeTypes).toEqual(['video/']);
    expect(s.showVideoButton).toBe(true);
    expect(normalizeState(null).settingsSource).toBe('app');
    expect(normalizeState({ settingsSource: 'local', paused: true }).paused).toBe(true);
  });
});


test('hold to capture preserves normal filters and requires explicit intent', () => {
  const candidate = { url: 'https://example.com/test.zip' };
  const s = normalizeSettings({ holdToCapture: true, extensions: ['zip'] });
  const context = { paused: false, bypass: false };
  expect(decideCapture(candidate, s, context).capture).toBe(false);
  expect(decideCapture(candidate, s, { ...context, captureIntent: true }).capture).toBe(true);
  expect(decideCapture(candidate, { ...s, bypassKey: 'none' }, { ...context, captureIntent: true }).capture).toBe(false);
  expect(decideCapture(candidate, { ...s, excludedSites: ['example.com'] }, { ...context, captureIntent: true }).capture).toBe(false);
});
