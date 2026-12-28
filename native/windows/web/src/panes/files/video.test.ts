import { describe, expect, it } from 'vitest';
import { drawsFilm } from './VideoView';

describe('drawsFilm (MC-562)', () => {
  it('needs a picture: a codec the webview lacks gives metadata with none', () => {
    expect(drawsFilm({ videoWidth: 640, videoHeight: 360 })).toBe(true);
    expect(drawsFilm({ videoWidth: 0, videoHeight: 0 })).toBe(false);
  });
});
