import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useServices } from '../app/context';
import { Icon } from '../icons/Icon';
import {
  CODE_THEME,
  HIGHLIGHT_DEBOUNCE_MS,
  codeText,
  createHighlightDebouncer,
  fenceLanguage,
  highlightCache,
  highlightCacheKey,
  highlightable,
  plainLines,
  requestHighlight,
  type CodeRun,
} from './codeHighlight';

/** Optional pane ID provided by `Markdown` so highlight cache entries can be evicted when that pane closes. */
export const HighlightPaneContext = createContext<string | undefined>(undefined);

/**
 * A block's lines, coloured off the main thread in the Shiki Web Worker with bounded LRU caching and streaming debounce.
 * Renders plain text immediately on cache miss so the main thread is never blocked; re-colours a growing streamed block
 * at most once per `HIGHLIGHT_DEBOUNCE_MS`.
 */
function useCodeLines(code: string, grammar: string | null, paneId?: string): CodeRun[][] {
  const wanted = grammar !== null && highlightable(code);
  const cacheKey = wanted && grammar ? highlightCacheKey(grammar, CODE_THEME, code) : null;
  const cached = cacheKey ? highlightCache.get(cacheKey, paneId) : undefined;

  const [highlighted, setHighlighted] = useState<{ key: string; lines: CodeRun[][] } | null>(() =>
    cached && cacheKey ? { key: cacheKey, lines: cached } : null,
  );
  const seenCodeRef = useRef<string | null>(null);
  const latestKeyRef = useRef<string | null>(cacheKey);
  latestKeyRef.current = cacheKey;

  useEffect(() => {
    if (!wanted || !grammar || !cacheKey) {
      seenCodeRef.current = code;
      return undefined;
    }
    const alreadyCached = highlightCache.get(cacheKey, paneId);
    if (alreadyCached) {
      seenCodeRef.current = code;
      setHighlighted((prev) => (prev?.key === cacheKey ? prev : { key: cacheKey, lines: alreadyCached }));
      return undefined;
    }

    // First highlight for a newly mounted settled block runs immediately; subsequent changes (streaming chunks) debounce.
    const isUpdate = seenCodeRef.current !== null && seenCodeRef.current !== code;
    seenCodeRef.current = code;

    let live = true;
    const debouncer = createHighlightDebouncer<{ text: string; lang: string; key: string }>(
      ({ text, lang, key }) => {
        void requestHighlight(text, lang, CODE_THEME, paneId).then((lines) => {
          if (!live || !lines || latestKeyRef.current !== key) return;
          setHighlighted({ key, lines });
        });
      },
      HIGHLIGHT_DEBOUNCE_MS,
    );
    debouncer.schedule({ text: code, lang: grammar, key: cacheKey }, !isUpdate);
    return () => {
      live = false;
      debouncer.cancel();
    };
  }, [wanted, grammar, cacheKey, code, paneId]);

  return useMemo(() => {
    if (cacheKey) {
      if (cached) return cached;
      if (highlighted?.key === cacheKey) return highlighted.lines;
    }
    return plainLines(code);
  }, [cacheKey, cached, highlighted, code]);
}

function Run({ run }: { run: CodeRun }) {
  if (!run.color && !run.italic && !run.bold) return run.text;
  return <span style={{ color: run.color, fontStyle: run.italic ? 'italic' : undefined, fontWeight: run.bold ? 600 : undefined }}>{run.text}</span>;
}

/** The bar's copy button: the block's whole code, a check for a moment after. */
function CopyCode({ code }: { code: string }) {
  const { t } = useServices();
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return undefined;
    const timer = window.setTimeout(() => setCopied(false), 1500);
    return () => window.clearTimeout(timer);
  }, [copied]);
  const copy = () => void navigator.clipboard.writeText(code).then(() => setCopied(true), () => {});
  return (
    <button type="button" className={'code-copy' + (copied ? ' copied' : '')} title={t('menu.copyCodeBlock')} onClick={copy}>
      <Icon name={copied ? 'check' : 'copy'} size={12} weight={2} />
      <span>{t('pane.copyButton')}</span>
    </button>
  );
}

/**
 * A reply's fenced code as an editor tab (MC-259 A): a bar with the language and Copy (and a shell block's Run), numbered lines,
 * coloured by Shiki in a Web Worker using the dark Pierre theme, always on the dark surface. The numbers are drawn by CSS, so
 * neither a selection nor "copy code block" (the `[data-code]` text) carries them.
 */
export function EditorCode({ text, language, action, shellBlock, paneId }: {
  text: string; language?: string | null; action?: ReactNode; shellBlock?: string; paneId?: string;
}) {
  const contextPaneId = useContext(HighlightPaneContext);
  const code = codeText(text);
  const { label, grammar } = fenceLanguage(language);
  const lines = useCodeLines(code, grammar, paneId ?? contextPaneId);
  return (
    <div className="code-block code-editor" data-code-block="" data-shell-block={shellBlock}>
      <div className="code-bar">
        {label && <span className="code-bar-lang">{label}</span>}
        <span className="code-bar-fill" />
        {action}
        <CopyCode code={code} />
      </div>
      <pre data-text="" data-code="">
        <code>
          {lines.map((runs, at) => (
            <span key={at} className="code-line">
              {runs.map((run, index) => <Run key={index} run={run} />)}
              {at < lines.length - 1 ? '\n' : ''}
            </span>
          ))}
        </code>
      </pre>
    </div>
  );
}
