import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { shallowEqual, useServices } from '../app/context';
import { usePaneStoreSelector } from './shown';
import { Markdown } from '../conversation/MarkdownView';
import { useReferenceClick, useReferenceKey } from '../conversation/referenceClick';
import type { ReferenceTarget } from '../conversation/references';
import { showsChanges } from '../panes/files/diff';
import { ImageView, SourceView } from '../panes/files/FilesView';
import { HtmlFrame, HtmlToggle, isHtmlPreview } from '../panes/files/HtmlView';
import { VideoView } from '../panes/files/VideoView';
import type { FileChanges, FilePreview } from '../panes/files/types';
import { BubbleTail, bubbleDrag, bubbleFrame, lineScrollTop, referenceName, referenceSymbol, tailTop, wantedBubbleSize, type BubbleSize } from './reference';

const LazyDiffView = lazy(() => import('../panes/files/DiffView').then((m) => ({ default: m.DiffView })));

/** What `referencePreview` answers (MainWindow.WebShell.cs): null for a pane the page offers no bubble in. */
interface ReferenceAnswer {
  found: boolean;
  relativePath?: string;
  line?: number | null;
  preview?: FilePreview;
}

export interface ReferenceRequest extends ReferenceTarget {
  /** MC-421. Require the same final answer and its exact worktree path. */
  petOrigin?: string;
  /** Counts the clicks, so the same file twice opens again. */
  seq: number;
}

/** The head's height (Layout.PreviewHead): the tail's middle stands at it. */
const Head = 30;

function HeadSymbol({ kind }: { kind: string }) {
  return (
    <svg className="reference-symbol" viewBox="0 0 14 14" aria-hidden="true">
      {kind === 'image' && <><rect x="1.5" y="2.5" width="11" height="9" rx="1" /><path d="M2.5 10.5l3-3 2 2 1.5-1.5 2.5 2.5" /></>}
      {kind === 'video' && <><rect x="1.5" y="2.5" width="11" height="9" rx="1" /><path d="M5.8 5v4l3.2-2z" /></>}
      {kind === 'html' && <><circle cx="7" cy="7" r="5.5" /><path d="M1.5 7h11M7 1.5c-2 2-2 9 0 11M7 1.5c2 2 2 9 0 11" /></>}
      {kind === 'markdown' && <><path d="M3 1.5h5.5l2.5 2.5v8.5H3z" /><path d="M5 7h4M5 9h4" /></>}
      {kind === 'source' && <><path d="M3 1.5h5.5l2.5 2.5v8.5H3z" /><path d="M5 6h4M5 8h4M5 10h2" /></>}
      {kind === 'missing' && <><path d="M1.5 3.5h4l1.2 1.3h5.8v6.7h-11z" /><path d="M6 7.2a1 1 0 1 1 1.4.9c-.4.2-.4.5-.4.9M7 10.3v.1" /></>}
    </svg>
  );
}

function Notice({ text }: { text: string }) {
  return (
    <div className="reference-notice" data-testid="reference-notice">
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 2.5h8.5l4 4v15H6z" /><path d="M10 11a2.2 2.2 0 1 1 3 2c-.8.4-.8 1-.8 1.8M12.2 17.6v.2" /></svg>
      <span>{text}</span>
    </div>
  );
}

/** The clicks already handed to a default app: a bubble drawn again for the same click does not open the file twice. */
const openedOutside = new WeakSet<ReferenceRequest>();

/**
 * The reference bubble (WinUI MainWindow.ReferencePreview.cs, M/MightyGraphReferenceBubble.swift): a file a pane named, shown in
 * a speech bubble docked 12 inside the pane's content (under the Mighty bar while the Mighty view shows) on the right until
 * flipped, its tail and its resize grip on the side that faces the content. The head names the file (with the line asked
 * for) over its path, with flip, show in Explorer, open in its default app and close; the body is the files pane's preview
 * of it (source with line numbers scrolled to the line, rendered Markdown, a picture) or the reason there is none. The
 * host resolves the path inside the workspace (ReferencePreview.Resolve) and reads it (FilePreviewLoader); the size a drag
 * leaves is saved for every pane (ReferenceBubbleWidth/Height), a double click on the grip forgets it. A source or Markdown
 * file the request changed gets 변경사항 | 전체 보기 in the head (referenceChanges, against the request's run when the click
 * came from a run), opening on 변경사항; the choice is this bubble's only. A file the app cannot show opens in its default app and the
 * bubble closes (MC-562); one that was not opened (it may run code, or no app takes it) stays with the reason.
 */
export function ReferenceBubble({ paneId, request, top, onClose }: { paneId: string; request: ReferenceRequest; top: number; onClose: () => void }) {
  const { bridge, t } = useServices();
  const onReferenceClick = useReferenceClick();
  const onReferenceKey = useReferenceKey();
  const bubbleSize = usePaneStoreSelector(
    (state) => ({ width: state.snapshot?.referenceBubbleWidth, height: state.snapshot?.referenceBubbleHeight }),
    shallowEqual,
  );
  const room = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const [roomSize, setRoomSize] = useState({ width: 0, height: 0 });
  const [answer, setAnswer] = useState<ReferenceAnswer | 'loading' | 'failed'>('loading');
  const [changes, setChanges] = useState<FileChanges | null>(null);
  const [showFull, setShowFull] = useState(false);
  const [htmlSource, setHtmlSource] = useState(false);
  const [onLeft, setOnLeft] = useState(false);
  const [outside, setOutside] = useState<'asking' | 'refused' | null>(null);
  const [live, setLive] = useState<BubbleSize | null>(null);
  const drag = useRef<{ x: number; y: number; start: { width: number; height: number }; moved: boolean } | null>(null);

  useLayoutEffect(() => {
    const element = room.current;
    if (!element) return;
    const measure = () => setRoomSize((s) => (s.width === element.clientWidth && s.height === element.clientHeight ? s : { width: element.clientWidth, height: element.clientHeight }));
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const closing = useRef(onClose);
  closing.current = onClose;
  const shownRequest = useRef(request);
  shownRequest.current = request;
  const openOutside = useCallback((path: string) => {
    if (openedOutside.has(request)) { setOutside('refused'); return; }
    openedOutside.add(request);
    setOutside('asking');
    void bridge.call<boolean>('referenceOpen', { paneId, path, ...(request.petOrigin ? { petOrigin: request.petOrigin } : {}) }).catch(() => false).then((opened) => {
      if (shownRequest.current !== request) return;
      if (opened) closing.current(); else setOutside('refused');
    });
  }, [bridge, paneId, request]);
  useEffect(() => { setOutside(null); }, [request]);

  useEffect(() => {
    let current = true;
    setAnswer('loading');
    bridge.call<ReferenceAnswer | null>('referencePreview', { paneId, path: request.path, line: request.line, ...(request.petOrigin ? { petOrigin: request.petOrigin } : {}) }).then((value) => {
      if (!current) return;
      if (!value) { onClose(); return; }
      setAnswer(value);
      if (value.found && value.relativePath && value.preview?.external) openOutside(value.relativePath);
    }, () => { if (current) setAnswer('failed'); });
    return () => { current = false; };
  }, [bridge, paneId, request, onClose, openOutside]);

  // What the request changed in the file, asked beside the preview; none (or a failure) leaves the full view alone.
  useEffect(() => {
    let current = true;
    setChanges(null);
    setShowFull(request.rendered === true);
    setHtmlSource(false);
    if (request.petOrigin) return;
    bridge.call<FileChanges | null>('referenceChanges', { paneId, path: request.path, ...(request.runId ? { runId: request.runId } : {}) })
      .then((value) => { if (current) setChanges(value ?? null); }, () => {});
    return () => { current = false; };
  }, [bridge, paneId, request]);

  // Escape closes it while the focus is in its pane.
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      const pane = room.current?.closest('.pane');
      if (drag.current) { drag.current = null; setLive(null); event.preventDefault(); return; }
      if (pane && (pane.contains(document.activeElement) || document.activeElement === document.body)) { onClose(); event.preventDefault(); }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [onClose]);

  const found = typeof answer === 'object' && answer.found ? answer : null;
  const preview = found?.preview;
  const line = found ? found.line ?? null : request.line;
  // A rendered preview opens on 전체 보기. Other links still start on 변경사항 when there is a diff.
  const diffable = !preview?.failure && (preview?.kind === 'source' || preview?.kind === 'markdown') && showsChanges(changes) ? changes : null;
  const showsDiff = !!diffable && !showFull;
  // An HTML file is a page on 전체 보기 unless 소스 was chosen.
  const htmlPage = isHtmlPreview(preview) && !showsDiff && !htmlSource;
  // The source scrolled to the line asked for once it is drawn.
  useLayoutEffect(() => {
    const source = body.current?.querySelector<HTMLElement>('.files-source');
    if (!source || !line) return;
    const height = parseFloat(getComputedStyle(source).lineHeight) || 17;
    source.scrollTop = lineScrollTop(line, height);
  }, [preview, line, showsDiff]);

  const wanted = live ?? wantedBubbleSize(bubbleSize.width, bubbleSize.height);
  const frame = bubbleFrame(roomSize.width, roomSize.height, wanted);

  const save = (size: BubbleSize | null) => void bridge.call('referenceSize', size ? { width: size.width, height: size.height } : {}).catch(() => {});
  const onGripDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { x: event.clientX, y: event.clientY, start: frame, moved: false };
  };
  const onGripMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    d.moved = true;
    setLive(bubbleDrag(d.start, event.clientX - d.x, event.clientY - d.y, onLeft));
  };
  const onGripUp = () => {
    const d = drag.current;
    drag.current = null;
    // Released, the size is every pane's (clamped as drawn); a press that moved nothing saves nothing.
    if (d?.moved && live) save(bubbleFrame(roomSize.width, roomSize.height, live));
    setLive(null);
  };

  const name = referenceName(request.path);
  const title = line ? t('reference.line', { title: name, line }) : name;
  const symbol = answer === 'loading' || answer === 'failed' || found ? referenceSymbol(request.path) : 'missing';
  const markdownRendered = preview?.kind === 'markdown' && preview.markdown;
  const banners = preview && !preview.failure && !showsDiff && !htmlPage ? (markdownRendered ? preview.renderedBanners ?? [] : preview.banners) : [];
  let content;
  if (answer === 'loading') content = <div className="files-progress" />;
  else if (answer === 'failed') content = <Notice text={t('files.preview.failed')} />;
  else if (!found || !preview) content = <Notice text={t('files.preview.missing')} />;
  else if (preview.failure) content = <Notice text={preview.failure} />;
  else if (diffable && showsDiff) content = <Suspense fallback={<div className="files-progress" />}><LazyDiffView changes={diffable} name={found?.relativePath ?? preview.name} /></Suspense>;
  else if (markdownRendered) content = <div className="files-markdown" onClick={onReferenceClick} onKeyDown={onReferenceKey}><Markdown text={preview.text ?? ''} /></div>;
  else if (htmlPage && found.relativePath) content = <HtmlFrame paneId={paneId} path={found.relativePath} name={preview.name} reference petOrigin={request.petOrigin} />;
  else if (preview.kind === 'source' || preview.kind === 'markdown') content = <SourceView preview={preview} />;
  else if (preview.kind === 'image' && preview.image) content = <ImageView preview={preview} zoom={null} />;
  else if (outside === 'refused') content = <Notice text={t('files.preview.openRefused')} />;
  else if (outside === 'asking') content = <div className="files-progress" />;
  else if (preview.kind === 'video' && found.relativePath) {
    const path = found.relativePath;
    content = <VideoView key={request.seq} paneId={paneId} path={path} name={preview.name} reference petOrigin={request.petOrigin} onFailed={(played) => { if (!played) openOutside(path); }} />;
  }
  else content = <Notice text={preview.reason ?? t('files.preview.unsupported')} />;

  const relative = found?.relativePath;
  const origin = request.petOrigin ? { petOrigin: request.petOrigin } : {};
  const act = (method: string) => { if (relative) void bridge.call(method, { paneId, path: relative, ...origin }).catch(() => {}); };
  // 편집기에서 열기 at the line asked for (src-tauri editor.rs resolves the path in the pane's folder again).
  const editor = () => { if (relative) void bridge.call('openInEditor', { source: 'reference', paneId, path: relative, ...origin, ...(line ? { line } : {}) }).catch(() => {}); };
  const side = onLeft ? 'left' : 'right';
  return (
    <div className="reference-room" ref={room} style={{ top }}>
      <div className={'reference-bubble on-' + side} role="dialog" aria-label={t('reference.title')} data-testid="reference-bubble"
        data-reference-path={request.path} data-reference-line={line ?? ''} data-reference-kind={answer === 'loading' ? 'loading' : !found ? 'missing' : preview?.failure ? 'failed' : preview?.kind ?? ''}
        style={{ width: frame.width + BubbleTail, height: frame.height }}>
        <svg className="reference-tail" width={BubbleTail + 2} height={18} style={{ top: tailTop(frame.height, Head) }} aria-hidden="true">
          <path className="reference-tail-fill" d={`M${BubbleTail + 2} 0.5L0.7 9L${BubbleTail + 2} 17.5Z`} />
          <path className="reference-tail-edge" d={`M${BubbleTail + 0.5} 0L0.5 9L${BubbleTail + 0.5} 18`} />
        </svg>
        <div className="reference-card">
          <div className="reference-head">
            <HeadSymbol kind={symbol} />
            <div className="reference-names">
              <span className="reference-title">{title}</span>
              <span className="reference-path" title={request.path}>{request.path}</span>
            </div>
            <div className="reference-tools">
              {diffable && (
                <div className="files-segment" role="group" aria-label={t('files.changes.view')} data-testid="reference-changes-toggle">
                  <button type="button" className={showsDiff ? 'chosen' : ''} title={t('tooltip.files.showChanges')} aria-pressed={showsDiff} onClick={() => setShowFull(false)}>{t('files.changes.show')}</button>
                  <button type="button" className={showsDiff ? '' : 'chosen'} title={t('tooltip.files.showFull')} aria-pressed={!showsDiff} onClick={() => setShowFull(true)}>{t('files.changes.full')}</button>
                </div>
              )}
              {isHtmlPreview(preview) && !showsDiff && <HtmlToggle source={htmlSource} onChoose={setHtmlSource} />}
              <button type="button" className="files-tool" data-testid="reference-flip" aria-label={t(onLeft ? 'reference.flipRight' : 'reference.flipLeft')} title={t(onLeft ? 'reference.flipRight' : 'reference.flipLeft')} onClick={() => setOnLeft((v) => !v)}>
                <svg viewBox="0 0 14 14" aria-hidden="true">{onLeft ? <path d="M1.5 2.5h11v9h-11zM9 2.5v9M4 7h3M5.5 5.5 7 7 5.5 8.5" /> : <path d="M1.5 2.5h11v9h-11zM5 2.5v9M10 7H7M8.5 5.5 7 7 8.5 8.5" />}</svg>
              </button>
              {relative && (
                <>
                  <button type="button" className="files-tool" data-testid="reference-reveal" aria-label={t('menu.showInExplorer')} title={t('menu.showInExplorer')} onClick={() => act('referenceReveal')}>
                    <svg viewBox="0 0 14 14" aria-hidden="true"><path d="M1.5 3.5h4l1.2 1.3h5.8v6.7h-11z" /></svg>
                  </button>
                  <button type="button" className="files-tool" data-testid="reference-editor" aria-label={line ? t('editor.openLine', { line }) : t('editor.open')}
                    title={line ? t('editor.openLine', { line }) : t('editor.open')} onClick={editor}>
                    <svg viewBox="0 0 14 14" aria-hidden="true"><path d="M5 4.5 2 7l3 2.5M9 4.5 12 7 9 9.5M7.8 3 6.2 11" /></svg>
                  </button>
                  <button type="button" className="files-tool" data-testid="reference-open" aria-label={t('reference.openExternal')} title={t('reference.openExternal')} onClick={() => act('referenceOpen')}>
                    <svg viewBox="0 0 14 14" aria-hidden="true"><path d="M8 2h4v4M12 2 6.5 7.5M10.5 8.5V12h-8.5V3.5H5.5" /></svg>
                  </button>
                </>
              )}
              <button type="button" className="files-tool" data-testid="reference-close" aria-label={t('reference.close')} title={t('reference.close')} onClick={onClose}>
                <svg viewBox="0 0 14 14" aria-hidden="true"><path d="M3 3l8 8M11 3l-8 8" /></svg>
              </button>
            </div>
          </div>
          {banners.map((banner) => <div key={banner} className="files-banner">{banner}</div>)}
          <div className="reference-body" ref={body}>{content}</div>
          <div className="reference-grip" role="separator" aria-label={t('reference.resize')} title={t('reference.resizeHelp')}
            onPointerDown={onGripDown} onPointerMove={onGripMove} onPointerUp={onGripUp} onPointerCancel={() => { drag.current = null; setLive(null); }}
            onDoubleClick={() => { setLive(null); save(null); }}>
            <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M1.5 4.5v-3h3M1.5 1.5l3 3M8.5 5.5v3h-3M8.5 8.5l-3-3" /></svg>
          </div>
        </div>
      </div>
    </div>
  );
}
