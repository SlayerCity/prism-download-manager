import { expect, test } from 'vitest';
import { CaptureIntentTracker } from '../src/shared/bypass';

const href = 'https://example.org/a.zip';

test('a real held-click marker is single-use and scoped to its exact link, tab and frame', () => {
  const tracker = new CaptureIntentTracker(() => 2000);
  tracker.record(`${href}#top`, 5, 2, 1900);
  expect(tracker.consume([href], 6, 2, 1901)).toBe(false);
  expect(tracker.consume([href], 5, 3, 1901)).toBe(false);
  expect(tracker.consume(['https://example.org/b.zip'], 5, 2, 1901)).toBe(false);
  expect(tracker.consume([href], 5, 2, 1800)).toBe(false);
  expect(tracker.consume([href], 5, 2, 1901)).toBe(true);
  expect(tracker.consume([href], 5, 2, 1901)).toBe(false);
});

test('old, invalid, or unscoped markers fail open to the browser', () => {
  let now = 1000;
  const tracker = new CaptureIntentTracker(() => now);
  tracker.record(href, 1, 0, 1000);
  tracker.record(href, -1, 0, 1000);
  tracker.record('javascript:0', 1, 0, 1000);
  expect(tracker.consume([href], -1, 0, 1001)).toBe(false);
  expect(tracker.consume(['javascript:0'], 1, 0, 1001)).toBe(false);
  now += 15001;
  expect(tracker.consume([href], 1, 0, now)).toBe(false);
});
