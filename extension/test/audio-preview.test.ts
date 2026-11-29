import { describe, expect, it } from 'vitest';
import { audioPreviewUrl } from '../src/popup/audio-preview';

describe('anonymous audio preview URL', () => {
  it('requires a clean HTTPS URL on the current page origin', () => {
    const page = 'https://example.org/page';
    expect(audioPreviewUrl('https://example.org/a.mp3', page)).toBe('https://example.org/a.mp3');
    for (const url of ['https://other.example/a.mp3', 'https://example.org/a.mp3?token=x',
      'https://example.org/a.mp3#fragment', 'https://user:secret@example.org/a.mp3',
      'http://example.org/a.mp3', 'blob:https://example.org/a.mp3']) {
      expect(audioPreviewUrl(url, page)).toBeNull();
    }
    for (const host of ['127.0.0.1', 'home.internal', 'home.arpa', '[::1]', 'example.org:444']) {
      const url = `https://${host}/a.mp3`;
      expect(audioPreviewUrl(url, url)).toBeNull();
    }
  });
});
