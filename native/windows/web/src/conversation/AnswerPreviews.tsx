import { useContext, useEffect, useMemo, useRef, useState } from 'react';
import { useServices } from '../app/context';
import type { Block, Inline } from './markdown';
import { ReferenceContext } from './referenceClick';
import { localPath } from './references';

interface Candidate {
  path: string;
  label: string;
}

interface Preview {
  path: string;
  kind: 'image' | 'html';
  url: string;
}

// Keep the automatic strip to the same six items as a collapsed picture gallery. All links remain in the answer.
const limit = 6;
const supported = /\.(?:png|jpe?g|gif|webp|bmp|ico|svg|html?)$/iu;

function labelOf(nodes: readonly Inline[]): string {
  return nodes.map((node) => 'children' in node ? labelOf(node.children) : 'text' in node ? node.text : '').join('').trim();
}

/** Use the same parsed links for every provider. Fenced examples and link labels do not add files. */
export function previewCandidates(blocks: readonly Block[]): Candidate[] {
  const files = new Map<string, Candidate>();
  const include = (raw: string, label = '') => {
    const path = raw.replace(/^\.\//, '');
    if (!supported.test(path) || /^(?:[/\\]{2}|~)|[\0\r\n]/.test(path) || files.has(path)) return;
    files.set(path, { path, label: label || path.split(/[/\\]/).at(-1)! });
  };
  function inline(nodes: readonly Inline[]) {
    for (const node of nodes) {
      if (files.size === limit) return;
      if (node.type === 'image' && node.kind === 'local') {
        const path = localPath(node.source);
        if (path) include(path, node.alt);
      } else if (node.type === 'link') {
        if (node.kind === 'local') include(node.target, labelOf(node.children));
      } else if (node.type === 'path' || node.type === 'code') {
        if (node.path && !node.line) include(node.path);
      } else if ('children' in node) inline(node.children);
    }
  }
  function visit(children: readonly Block[]) {
    for (const block of children) {
      if (files.size === limit) return;
      if ('inline' in block) inline(block.inline);
      else if (block.type === 'quote') visit(block.children);
      else if (block.type === 'list') for (const item of block.items) visit(item.children);
      else if (block.type === 'table') for (const row of block.rows) for (const cell of row) inline(cell);
    }
  }
  visit(blocks);
  return [...files.values()];
}

function Tile({ paneId, file, visible }: { paneId: string; file: Candidate; visible: boolean }) {
  const { bridge, t } = useServices();
  const [preview, setPreview] = useState<Preview | null>();
  const missing = preview === null;
  useEffect(() => {
    if (missing) return;
    if (!visible) {
      setPreview(undefined);
      return;
    }
    let current = true;
    bridge.call<Preview | null>('answerPreview', { paneId, path: file.path })
      .then((value) => { if (current) setPreview(value ?? null); }, () => { if (current) setPreview(null); });
    return () => { current = false; };
  }, [bridge, paneId, file.path, visible, missing]);
  // Missing files and older hosts keep the original link in the text.
  if (preview === null) return null;
  if (!visible || !preview) return <span className="answer-tile loading" aria-hidden="true" />;
  const title = t('tooltip.markdown.openFile', { path: preview.path });
  return (
    <span role="link" tabIndex={0} className="answer-tile" data-path={preview.path} data-preview={preview.kind}
      title={title} aria-label={file.label + ' · ' + title}>
      <span className="answer-sample" aria-hidden="true">
        {preview.kind === 'image'
          ? <img alt="" src={preview.url} decoding="async" draggable={false} onError={() => setPreview(null)} />
          : <iframe sandbox="" title={file.label} tabIndex={-1} inert referrerPolicy="no-referrer" src={preview.url} />}
      </span>
      <span className="answer-caption"><span>{file.label}</span><small>{preview.path.split('.').at(-1)?.toUpperCase()}</small></span>
    </span>
  );
}

/** Keep the space while offscreen but let the webview discard the frame and image bytes. */
function Strip({ paneId, files }: { paneId: string; files: Candidate[] }) {
  const { t } = useServices();
  const row = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(typeof IntersectionObserver === 'undefined');
  useEffect(() => {
    if (!row.current || typeof IntersectionObserver === 'undefined') return;
    const observer = new IntersectionObserver(([entry]) => { if (entry) setVisible(entry.isIntersecting); }, { rootMargin: '240px' });
    observer.observe(row.current);
    return () => observer.disconnect();
  }, []);
  return (
    <div className="answer-previews" role="group" aria-label={t('graph.resultFiles.rollUpTitle')} ref={row}>
      {files.map((file) => <Tile key={file.path} paneId={paneId} file={file} visible={visible} />)}
    </div>
  );
}

export function AnswerPreviews({ paneId, blocks }: { paneId: string; blocks: readonly Block[] }) {
  const local = useContext(ReferenceContext) !== null;
  const files = useMemo(() => local ? previewCandidates(blocks) : [], [blocks, local]);
  return files.length > 0 ? <Strip key={paneId} paneId={paneId} files={files} /> : null;
}
