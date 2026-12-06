// A reply's fenced code (MC-259 A): the fence's word → a bundled grammar, the size past which a block stays plain, Shiki's
// tokens → runs, and the editor block's markup (bar, Copy, numbered lines whose numbers stay out of the copied text).
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { MAX_HIGHLIGHT_CHARS, MAX_HIGHLIGHT_LINES, codeText, fenceLanguage, highlightable, plainLines, tokenLines } from './codeHighlight';
import { EditorCode } from './EditorCode';

describe('a fence\'s language', () => {
  it('maps a bundled name or alias to its grammar, keeping the word as written', () => {
    expect(fenceLanguage('ts')).toEqual({ label: 'ts', grammar: 'typescript' });
    expect(fenceLanguage('Bash title=x')).toEqual({ label: 'Bash', grammar: 'shellscript' });
    expect(fenceLanguage('rust')).toEqual({ label: 'rust', grammar: 'rust' });
  });

  it('leaves an unknown or missing language uncoloured', () => {
    expect(fenceLanguage('brainfuck')).toEqual({ label: 'brainfuck', grammar: null });
    expect(fenceLanguage('')).toEqual({ label: null, grammar: null });
    expect(fenceLanguage(null)).toEqual({ label: null, grammar: null });
  });
});

describe('the code of a block', () => {
  it('drops the line ends a fence leaves and keeps the rest', () => {
    expect(codeText('a\n\nb\r\n\n')).toBe('a\n\nb');
  });

  it('is coloured only while it is small enough', () => {
    expect(highlightable('x\n'.repeat(10))).toBe(true);
    expect(highlightable('x'.repeat(MAX_HIGHLIGHT_CHARS + 1))).toBe(false);
    expect(highlightable('\n'.repeat(MAX_HIGHLIGHT_LINES))).toBe(false);
  });

  it('turns Shiki\'s tokens into runs with colour, italic and bold, and plain code into one run a line', () => {
    expect(tokenLines([[{ content: 'const', color: '#f00', fontStyle: 2 }, { content: ' x', fontStyle: 1 }], []])).toEqual([
      [{ text: 'const', color: '#f00', bold: true }, { text: ' x', italic: true }], [],
    ]);
    expect(plainLines('a\n\nb')).toEqual([[{ text: 'a' }], [], [{ text: 'b' }]]);
  });
});

describe('the editor block', () => {
  const services = { t: translator([{ 'pane.copyButton': 'Copy', 'menu.copyCodeBlock': 'Copy code block' }]) } as unknown as AppServices;
  const render = (text: string, language: string | null) =>
    renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(EditorCode, { text, language })));

  it('draws the bar with the language and Copy, then a line per line of code', () => {
    const html = render('let a = 1;\n\nlet b = 2;\n', 'ts');
    expect(html).toContain('data-code-block=""');
    expect(html).toContain('<span class="code-bar-lang">ts</span>');
    expect(html).toContain('title="Copy code block"');
    expect(html.match(/class="code-line"/g)?.length).toBe(3);
  });

  it('keeps the numbers out of the code\'s text, so "copy code block" copies the code alone', () => {
    const html = render('one\ntwo', null);
    const code = /<pre data-text="" data-code=""><code>([\s\S]*)<\/code><\/pre>/.exec(html)?.[1] ?? '';
    expect(code.replace(/<[^>]+>/g, '')).toBe('one\ntwo');
    expect(html).not.toContain('code-bar-lang');
  });
});
