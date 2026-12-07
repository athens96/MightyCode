import { createElement } from 'react';
import { Text, View } from 'react-native';
import TestRenderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { AssistantMarkdown } from '@/components/assistant-markdown';
import { fenceLanguage } from '@/lib/code-fence';
import { highlight, splitLines } from '@/lib/highlight';

describe('fenceLanguage', () => {
  it('keeps the fence word for the bar and maps it to the highlighter', () => {
    expect(fenceLanguage('ts')).toEqual({ label: 'ts', language: 'javascript' });
    expect(fenceLanguage('Bash')).toEqual({ label: 'Bash', language: 'shell' });
    expect(fenceLanguage('rust title=main.rs')).toEqual({ label: 'rust', language: 'rust' });
    expect(fenceLanguage('py')).toEqual({ label: 'py', language: 'python' });
  });

  it('draws a fence with no word, or an unknown one, uncoloured', () => {
    expect(fenceLanguage('')).toEqual({ label: null, language: 'plain' });
    expect(fenceLanguage(undefined)).toEqual({ label: null, language: 'plain' });
    expect(fenceLanguage('mermaid')).toEqual({ label: 'mermaid', language: 'plain' });
  });

  it('colours a TypeScript fence by keyword, string and comment', () => {
    const code = "export const a = 'x'; // note";
    const kinds = splitLines(code, highlight(code, fenceLanguage('ts').language))[0]!
      .filter((segment) => segment.kind)
      .map((segment) => segment.kind);
    expect(kinds).toEqual(['keyword', 'keyword', 'string', 'comment']);
  });
});

jest.mock('expo-clipboard', () => ({ setStringAsync: jest.fn(() => Promise.resolve(true)) }));

function draw(text: string): ReactTestRenderer {
  let renderer!: ReactTestRenderer;
  act(() => {
    renderer = TestRenderer.create(createElement(AssistantMarkdown, { text }));
  });
  return renderer;
}

const flat = (style: unknown) => Object.assign({}, ...[style].flat(Infinity).filter(Boolean)) as Record<string, unknown>;

describe('AssistantMarkdown on the phone', () => {
  it('lays a paragraph out as a column, not the wrapping row that clipped long lines', () => {
    const renderer = draw('첫 줄입니다 아주 긴 한국어 문장이 이어집니다\n둘째 줄 `code` 끝');
    const boxes = renderer.root.findAllByType(View).filter((view) => flat(view.props.style).width === '100%');
    expect(boxes.length).toBeGreaterThan(0);
    for (const box of boxes) {
      expect(flat(box.props.style).flexDirection).toBeUndefined();
      expect(flat(box.props.style).flexWrap).toBeUndefined();
    }
    const inline = renderer.root.findAllByType(Text).find((node) => node.props.children === 'code')!;
    expect(flat(inline.props.style).padding).toBe(0);
    expect(flat(inline.props.style).borderWidth).toBe(0);
  });

  it('draws a fence under a bar with its language and a copy button, coloured', () => {
    const renderer = draw("```ts\nexport const a = 'x';\n```");
    const words = renderer.root.findAllByType(Text).map((node) => node.props.children);
    expect(words).toContain('ts');
    expect(renderer.root.findAll((node) => typeof node.type === 'string' && node.props.accessibilityRole === 'button').length).toBe(1);
    const coloured = renderer.root.findAllByType(Text).filter((node) => typeof flat(node.props.style).color === 'string' && node.props.children === 'export');
    expect(coloured.length).toBe(1);
  });

  it("puts a fence's code straight on the block's ink, not on the library's light box (MC-267)", () => {
    for (const source of ["```bash\nbash /tmp/install.sh\n```", '    indented code']) {
      const renderer = draw(source);
      const code = renderer.root.findAllByType(Text).find((node) => node.props.selectable === true)!;
      const style = flat(code.props.style);
      expect(style.backgroundColor).toBe('transparent');
      expect(style.borderWidth).toBe(0);
      expect(style.padding).toBe(0);
    }
  });
});
