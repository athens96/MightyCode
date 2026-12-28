import { useEffect, useRef, useState } from 'react';
import { useServices } from '../../app/context';
import { usePaneShown } from '../../pane/shown';

/** Whether the player got a film it can draw: metadata with no picture is a codec this webview does not have (or sound alone). */
export function drawsFilm(video: { videoWidth: number; videoHeight: number }): boolean {
  return video.videoWidth > 0 && video.videoHeight > 0;
}

/**
 * A film of the workspace in the webview's own player (MC-562): the host serves it from its folder's name (`htmlFrame` with `video`),
 * a part at a time as the player asks. It never starts by itself, and pauses when its pane goes behind another tab. `onFailed` says it
 * cannot be played here; `played` when it had already been showing (the file was moved or cut meanwhile).
 */
export function VideoView({ paneId, path, name, reference, petOrigin, onFailed }: {
  paneId: string; path: string; name: string; reference: boolean; petOrigin?: string; onFailed: (played: boolean) => void;
}) {
  const { bridge } = useServices();
  const shown = usePaneShown();
  const [address, setAddress] = useState<string | null>(null);
  const video = useRef<HTMLVideoElement>(null);
  const ready = useRef(false);
  const failed = useRef(onFailed);
  failed.current = onFailed;
  useEffect(() => {
    let current = true;
    ready.current = false;
    setAddress(null);
    const settle = (value: string | null) => {
      if (!current) return;
      if (value) setAddress(value); else failed.current(false);
    };
    bridge.call<string | null>('htmlFrame', { paneId, path, video: true, ...(reference ? { reference: true } : {}), ...(petOrigin ? { petOrigin } : {}) })
      .then((value) => settle(value ?? null), () => settle(null));
    return () => { current = false; };
  }, [bridge, paneId, path, reference, petOrigin]);
  useEffect(() => { if (!shown) video.current?.pause(); }, [shown]);
  if (!address) return <div className="files-progress" />;
  return (
    <div className="files-video" data-testid="files-video">
      <video ref={video} src={address} aria-label={name} controls playsInline preload="metadata"
        onLoadedMetadata={(event) => { if (drawsFilm(event.currentTarget)) ready.current = true; else failed.current(false); }}
        onError={() => failed.current(ready.current)} />
    </div>
  );
}
