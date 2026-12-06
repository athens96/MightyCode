import { useEffect, useMemo, useState, type ReactNode } from 'react';
import type { DiffsHighlighter } from '@pierre/diffs';
import { useServices } from '../app/context';
import { Icon } from '../icons/Icon';
import { CODE_THEME, codeText, fenceLanguage, highlightable, plainLines, tokenLines, type CodeRun } from './codeHighlight';

/** The shared Shiki highlighter (the file pane's), once it has the theme and a grammar this page asked for. */
let highlighter: DiffsHighlighter | null = null;
const grammars = new Set<string>();
const loading = new Map<string, Promise<void>>();

function loadGrammar(grammar: string): Promise<void> {
  let pending = loading.get(grammar);
  if (!pending) {
    // Loaded on first use, so a page without code never pulls the highlighter in.
    pending = import('@pierre/diffs')
      .then(({ getSharedHighlighter }) => getSharedHighlighter({ themes: [CODE_THEME], langs: [grammar] }))
      .then((loaded) => { highlighter = loaded; grammars.add(grammar); })
      .finally(() => loading.delete(grammar));
    loading.set(grammar, pending);
  }
  return pending;
}

/** A block's lines, coloured once the grammar is loaded; plain until then, and plain for an unknown language or a huge block. */
function useCodeLines(code: string, grammar: string | null): CodeRun[][] {
  const [, setLoaded] = useState(0);
  const wanted = grammar !== null && highlightable(code);
  const ready = wanted && highlighter !== null && !highlighter.isDisposed && grammars.has(grammar) ? highlighter : null;
  useEffect(() => {
    if (!wanted || ready || grammar === null) return undefined;
    let live = true;
    loadGrammar(grammar).then(() => { if (live) setLoaded((n) => n + 1); }, () => {});
    return () => { live = false; };
  }, [wanted, ready, grammar]);
  return useMemo(() => {
    if (ready && grammar) {
      try {
        return tokenLines(ready.codeToTokens(code, { lang: grammar, theme: CODE_THEME, tokenizeMaxLineLength: 2000 }).tokens);
      } catch {
        // A grammar that fails on odd input leaves the block plain.
      }
    }
    return plainLines(code);
  }, [code, grammar, ready]);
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
 * coloured by Shiki in the file pane's dark Pierre theme, always on the dark surface. The numbers are drawn by CSS, so neither
 * a selection nor "copy code block" (the `[data-code]` text) carries them.
 */
export function EditorCode({ text, language, action, shellBlock }: { text: string; language?: string | null; action?: ReactNode; shellBlock?: string }) {
  const code = codeText(text);
  const { label, grammar } = fenceLanguage(language);
  const lines = useCodeLines(code, grammar);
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
