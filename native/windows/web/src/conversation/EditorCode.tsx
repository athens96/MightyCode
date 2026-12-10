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
  mergeStreamedLines,
  plainLines,
  requestHighlight,
  type CodeRun,
  type HighlightDebouncer,
} from './codeHighlight';

/** Optional pane ID provided by `Markdown` so highlight cache entries can be evicted when that pane closes. */
export const HighlightPaneContext = createContext<string | undefined>(undefined);

interface HighlightJob {
  text: string;
  lang: string;
  key: string;
  paneId?: string;
}

interface HighlightedState {
  code: string;
  grammar: string;
  key: string;
  lines: CodeRun[][];
}

/**
 * A block's lines, coloured off the main thread in the Shiki Web Worker with bounded LRU caching and a max-wait throttle.
 * While a block streams, retains the last highlighted prefix with plain lines for any new tail so colouring never flickers off,
 * and guarantees re-colouring runs at least once every `HIGHLIGHT_DEBOUNCE_MS` during continuous streaming.
 */
export function useCodeLines(code: string, grammar: string | null, paneId?: string): CodeRun[][] {
  const wanted = grammar !== null && highlightable(code);
  const cacheKey = wanted && grammar ? highlightCacheKey(grammar, CODE_THEME, code) : null;
  const cached = cacheKey ? highlightCache.get(cacheKey, paneId) : undefined;

  const [highlighted, setHighlighted] = useState<HighlightedState | null>(() =>
    cached && cacheKey && grammar ? { code, grammar, key: cacheKey, lines: cached } : null,
  );
  const mountedRef = useRef(true);
  const seenCodeRef = useRef<string | null>(null);
  const latestKeyRef = useRef<string | null>(cacheKey);
  latestKeyRef.current = cacheKey;

  // Persistent throttler across `code` chunks so rapid streaming updates do not reset the max-wait timer.
  const throttlerRef = useRef<HighlightDebouncer<HighlightJob> | null>(null);
  if (throttlerRef.current === null) {
    throttlerRef.current = createHighlightDebouncer<HighlightJob>(({ text, lang, key, paneId: jobPaneId }) => {
      void requestHighlight(text, lang, CODE_THEME, jobPaneId).then((lines) => {
        if (!mountedRef.current || !lines) return;
        // Accept exact latest result, or an intermediate streaming result that is still a prefix of the current block.
        if (latestKeyRef.current === key || (seenCodeRef.current !== null && seenCodeRef.current.startsWith(text))) {
          setHighlighted({ code: text, grammar: lang, key, lines });
        }
      });
    }, HIGHLIGHT_DEBOUNCE_MS);
  }

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      throttlerRef.current?.cancel();
    };
  }, []);

  useEffect(() => {
    if (!wanted || !grammar || !cacheKey) {
      seenCodeRef.current = code;
      throttlerRef.current?.cancel();
      return;
    }
    const alreadyCached = highlightCache.get(cacheKey, paneId);
    if (alreadyCached) {
      seenCodeRef.current = code;
      throttlerRef.current?.cancel();
      setHighlighted((prev) => (prev?.key === cacheKey ? prev : { code, grammar, key: cacheKey, lines: alreadyCached }));
      return;
    }

    // First highlight for a newly mounted settled block runs immediately; subsequent streaming chunks throttle with max-wait.
    const isUpdate = seenCodeRef.current !== null && seenCodeRef.current !== code;
    seenCodeRef.current = code;
    throttlerRef.current?.schedule({ text: code, lang: grammar, key: cacheKey, paneId }, !isUpdate);
  }, [wanted, grammar, cacheKey, code, paneId]);

  return useMemo(() => {
    if (cacheKey) {
      if (cached) return cached;
      if (highlighted?.key === cacheKey) return highlighted.lines;
      if (highlighted && highlighted.grammar === grammar && code.startsWith(highlighted.code)) {
        return mergeStreamedLines(highlighted.code, highlighted.lines, code);
      }
    }
    return plainLines(code);
  }, [cacheKey, cached, highlighted, grammar, code]);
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
