import { createElement, type ComponentProps } from 'react';
import { Image, Linking, Text } from 'react-native';
import TestRenderer, { act, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import { AssistantMarkdown } from '@/components/assistant-markdown';
import { MightyRunList } from '@/components/mighty-blocks';
import { t } from '@/lib/i18n';
import { normalizeMighty, RESULT_PREVIEW_CHARS, RESULT_PREVIEW_LINES } from '@/lib/mighty';
import { RESULT_FILES_FOLDED } from '@/lib/result-files';

function words(node: ReactTestInstance): string {
  return node.children.map((child) => typeof child === 'string' ? child : words(child)).join('');
}

const sheet = { path: 'out/첫 시안.html' };
const image = { path: 'out/phone.png' };
const note = { path: 'docs/read.md', line: 3 };
const workspacePath = '/Users/me/project';

describe('result links in the real phone Markdown renderer', () => {
  let renderer: ReactTestRenderer;
  const show = (props: ComponentProps<typeof AssistantMarkdown>) => {
    act(() => {
      renderer = TestRenderer.create(createElement(AssistantMarkdown, { answer: true, ...props }));
    });
    return renderer.root;
  };
  const links = () => renderer.root.findAllByType(Text).filter((node) => typeof node.props.onPress === 'function');
  const openURL = jest.spyOn(Linking, 'openURL').mockResolvedValue(true);

  afterEach(() => {
    act(() => renderer?.unmount());
    openURL.mockClear();
  });
  afterAll(() => openURL.mockRestore());

  it('preserves labels and file names for HTML, images with and without alt text, and documents', () => {
    const onOpenFile = jest.fn();
    const root = show({
      text: '[시안](./out/첫%20시안.html)\n![화면](out/phone.png)\n![](out/phone.png)\n[문서](file:///Users/me/project/docs/read.md:3)',
      resultFiles: [sheet, image, note],
      workspacePath,
      onOpenFile,
      selectable: true,
    });
    expect(words(root)).toMatch(/시안.*첫 시안\.html/s);
    expect(words(root)).toMatch(/화면.*phone\.png.*phone\.png/s);
    expect(words(root)).toMatch(/문서.*read\.md:3/s);
    expect(links().every((item) => item.props.accessibilityRole === 'link')).toBe(true);
    expect(root.findAllByType(Image)).toHaveLength(0);
    act(() => links().forEach((link) => link.props.onPress()));
    expect(onOpenFile.mock.calls).toEqual([[sheet], [image], [image], [note]]);
    expect(openURL).not.toHaveBeenCalled();
  });

  it('shows destinations on old or read-only hosts and never fetches an image', () => {
    const root = show({ text: '[보고서](out/한글%20파일.md)\n![](out/pic.png)\n![그림](data:image/png;base64,AAAA)' });
    expect(words(root)).toMatch(/보고서.*한글 파일\.md.*pic\.png.*그림/s);
    expect(words(root)).not.toContain('base64');
    expect(links()).toHaveLength(0);
    expect(root.findAllByType(Image)).toHaveLength(0);
    expect(openURL).not.toHaveBeenCalled();
  });

  it('offers remote images only after a tap on an answer, without exposing their query or making nested links', () => {
    const text = [
      '![](https://images.example.org/preview.png?secret=42)', '![외부](https://images.example.org/%FF.png)',
      '[![](https://tracking.example.org/pixel)](https://example.org/)', '![사진](https://user:pass@example.org/photo)',
    ].join('\n');
    const root = show({ text });
    expect(words(root)).toContain('images.example.org');
    expect(words(root)).toContain('외부');
    expect(words(root)).not.toMatch(/secret|%FF|tracking|user:pass/);
    expect(root.findAllByType(Image)).toHaveLength(0);
    expect(openURL).not.toHaveBeenCalled();
    act(() => links().forEach((item) => item.props.onPress()));
    expect(openURL.mock.calls).toEqual([
      ['https://images.example.org/preview.png?secret=42'], ['https://images.example.org/%FF.png'], ['https://example.org/'],
    ]);
  });

  it('keeps the alt-text-only policy for a Markdown file or plan outside an answer', () => {
    const root = show({ answer: false, text: '![설명](https://example.org/image.png)\n![](https://example.org/blank.png)' });
    expect(words(root)).toContain('설명');
    expect(words(root)).not.toContain('example.org');
    expect(links()).toHaveLength(0);
    expect(root.findAllByType(Image)).toHaveLength(0);
  });

  it('does not invent websites from file names or Windows path segments and preserves ordinary web addresses', () => {
    const root = show({
      text: [
        'README.md', 'README.md#help', 'script.sh', 'C:\\Other\\README.md', 'C:\\Other\\example.com',
        'example.com', 'www.example.org', 'naver.com', 'https://example.md', '[문서](https://example.com/README.md)',
        'example.com/docs/read.md',
      ].join('\n'),
    });
    expect(words(root)).toContain('C:\\Other\\README.md');
    act(() => links().forEach((item) => item.props.onPress()));
    expect(openURL.mock.calls).toEqual([
      ['http://example.com'], ['http://www.example.org'], ['http://naver.com'],
      ['https://example.md'], ['https://example.com/README.md'], ['http://example.com/docs/read.md'],
    ]);
  });

  it('uses an entire Windows path, even if the file name on its own looks like a domain', () => {
    const readme = { path: 'README.md' };
    const onOpenFile = jest.fn();
    show({
      text: 'C:\\Work\\README.md\nC:\\Other\\README.md\nREADME.md:3\n[창](C:%2fWork%2FREADME.md)',
      resultFiles: [readme],
      workspacePath: 'C:\\Work',
      onOpenFile,
    });
    expect(links().map(words)).toEqual(['C:\\Work\\README.md', 'README.md:3', '창 (README.md)']);
    act(() => links().forEach((item) => item.props.onPress()));
    expect(onOpenFile.mock.calls).toEqual([[readme], [readme], [readme]]);
    expect(openURL).not.toHaveBeenCalled();
  });

  it('gives a sandbox artifact a name without treating it as a workspace file', () => {
    const onOpenFile = jest.fn();
    const root = show({
      text: [
        '![](sandbox:/mnt/data/phone.png?sig=secret)', '[](sandbox:/mnt/data/첫%20시안.html)',
        '![](sandbox:/mnt/data/a%2Fb.png)', '![](sandbox:/mnt/data/a%E2%80%AEgnp.exe)',
      ].join('\n'),
      resultFiles: [{ path: 'phone.png' }, { path: '첫 시안.html' }],
      onOpenFile,
    });
    expect(words(root)).toMatch(/phone\.png.*첫 시안\.html/s);
    expect(words(root)).not.toMatch(/mnt|secret|a\/b|\u202e/);
    expect(links()).toHaveLength(0);
    expect(openURL).not.toHaveBeenCalled();
  });

  it('does not guess a result file from an unrelated path, a traversal or another scheme', () => {
    const onOpenFile = jest.fn();
    show({
      text: [
        'phone.png', 'other/out/phone.png', '/Users/me/project-copy/out/phone.png', '/tmp/out/phone.png',
        '../out/phone.png', '%2e%2e/out/phone.png', 'file://host/out/phone.png', '//host/out/phone.png',
        'data:text/plain,abc', 'custom:out/phone.png', 'javascript:alert(1)', 'out%00/phone.png',
      ].map((dest) => `[파일](${dest})`).join('\n'),
      resultFiles: [image],
      workspacePath,
      onOpenFile,
    });
    expect(links()).toHaveLength(0);
    expect(onOpenFile).not.toHaveBeenCalled();
    expect(openURL).not.toHaveBeenCalled();
  });

  it('opens only the outer target of a linked image and keeps web and mail links working', () => {
    const onOpenFile = jest.fn();
    const root = show({
      text: '[![화면](out/phone.png)](docs/read.md)\n[홈페이지](https://example.org/)\n[메일](mailto:a@example.org)',
      resultFiles: [image, note],
      onOpenFile,
    });
    expect(words(root)).toContain('화면');
    expect(root.findAllByType(Image)).toHaveLength(0);
    expect(openURL).not.toHaveBeenCalled();
    act(() => links().forEach((link) => link.props.onPress()));
    expect(onOpenFile.mock.calls).toEqual([[note]]);
    expect(openURL.mock.calls).toEqual([['https://example.org/'], ['mailto:a@example.org']]);
  });

  it('keeps a literal filename ahead of a line hint and accepts bracketed spaces', () => {
    const literal = { path: 'docs/read.md#L6' };
    const onOpenFile = jest.fn();
    show({
      text: '[문서](docs/read.md#L3)\n[파일](docs/read.md#L6)\n[](<out/첫 시안.html>)',
      resultFiles: [sheet, note, literal],
      onOpenFile,
    });
    act(() => links().forEach((item) => item.props.onPress()));
    expect(onOpenFile.mock.calls).toEqual([[note], [literal], [sheet]]);
    expect(openURL).not.toHaveBeenCalled();
  });

  it('resolves standalone paths and inline spans, and never makes a second link inside another link or a code fence', () => {
    const readme = { path: 'README.md' };
    const onOpenFile = jest.fn();
    show({
      text: [
        'README.md', 'docs/read.md', '`out/phone.png`', '`https://example.org/`',
        '[`out/phone.png`](https://example.org/page)', '`other/out/phone.png`', '`cat out/phone.png`',
        '```', 'out/phone.png', 'https://example.org/ignored', '```',
      ].join('\n'),
      resultFiles: [readme, note, image],
      onOpenFile,
    });
    act(() => links().forEach((item) => item.props.onPress()));
    expect(onOpenFile.mock.calls).toEqual([[readme], [note], [image]]);
    expect(openURL.mock.calls).toEqual([['https://example.org/'], ['https://example.org/page']]);
  });

  it('requires the current workspace and handler even when the Markdown text is unchanged', () => {
    const text = '[문서](C:%5CProj%5Cdocs%5Cread.md)';
    const before = jest.fn();
    const after = jest.fn();
    const props = { text, answer: true, workspacePath: 'C:\\Proj', resultFiles: [note] };
    show({ ...props, onOpenFile: before });
    act(() => renderer.update(createElement(AssistantMarkdown, { ...props, onOpenFile: after })));
    act(() => links()[0]!.props.onPress());
    expect(before).not.toHaveBeenCalled();
    expect(after).toHaveBeenCalledWith(note);
    act(() => renderer.update(createElement(AssistantMarkdown, { ...props, workspacePath: 'C:\\Other', onOpenFile: after })));
    expect(links()).toHaveLength(0);
    act(() => renderer.update(createElement(AssistantMarkdown, { ...props, workspacePath: undefined, onOpenFile: after })));
    expect(links()).toHaveLength(0);
    act(() => renderer.update(createElement(AssistantMarkdown, { ...props, resultFiles: [image], onOpenFile: after })));
    expect(links()).toHaveLength(0);
    act(() => renderer.update(createElement(AssistantMarkdown, props)));
    expect(links()).toHaveLength(0);
    expect(words(renderer.root)).toContain('read.md');
  });

  it('shows hidden web and read-only artifacts below a preview without re-listing visible links or code', () => {
    const result = [
      '[이미 보임](https://example.org/first)', ...Array(RESULT_PREVIEW_LINES).fill('줄'),
      '[문서](https://example.org/doc?sig=42)', '[같은 주소](https://example.org/doc?sig=42)',
      '[사진](out/photo.png)', '![](sandbox:/mnt/data/첫%20시안.html)', '![](https://cdn.example.org/img?secret=1)',
      '[![썸네일](https://cdn.example.org/tracker)](https://example.org/design)', '[또](https://example.org/first)',
      '~~~', '[명령](https://example.org/code)', '~~~',
    ].join('\n');
    const runs = normalizeMighty({ style: 'cli', runs: [{ id: 'r1', status: 'completed', blocks: [], result }] })!.runs;
    act(() => { renderer = TestRenderer.create(createElement(MightyRunList, { runs })); });
    const shown = words(renderer.root);
    expect(shown).toMatch(/문서.*photo\.png.*첫 시안\.html.*cdn\.example\.org.*썸네일/s);
    expect(shown).not.toMatch(/같은 주소|sig=|secret=|tracker|명령/);
    expect(renderer.root.findAllByType(Image)).toHaveLength(0);
    expect(openURL).not.toHaveBeenCalled();
    act(() => links().forEach((item) => item.props.onPress()));
    expect(openURL.mock.calls).toEqual([
      ['https://example.org/first'], ['https://example.org/doc?sig=42'],
      ['https://cdn.example.org/img?secret=1'], ['https://example.org/design'],
    ]);
  });

  it('never turns a cut through a signed link into a partial URL or exposes its query in the preview', () => {
    const url = 'https://example.org/product?sig=' + 'very-long'.repeat(60);
    const result = '가'.repeat(RESULT_PREVIEW_CHARS - 84) + ' [시안](' + url + ')';
    const runs = normalizeMighty({ style: 'cli', runs: [{ id: 'r1', status: 'completed', result }] })!.runs;
    act(() => { renderer = TestRenderer.create(createElement(MightyRunList, { runs })); });
    expect(words(renderer.root)).not.toContain('sig=');
    expect(links().map(words)).toEqual(['시안 (example.org)']);
    act(() => links()[0]!.props.onPress());
    expect(openURL.mock.calls).toEqual([[url]]);
  });

  it('caps the hidden links and hands them back to the body on expansion', () => {
    const paths = Array.from({ length: RESULT_FILES_FOLDED + 2 }, (_, n) => `[시안 ${n}](https://example.org/${n})`);
    const result = [...Array(RESULT_PREVIEW_LINES).fill('줄'), ...paths].join('\n');
    const runs = normalizeMighty({ style: 'cli', runs: [{ id: 'r', status: 'completed', result }] })!.runs;
    act(() => { renderer = TestRenderer.create(createElement(MightyRunList, { runs })); });
    expect(links()).toHaveLength(RESULT_FILES_FOLDED);
    expect(links().map(words)).not.toContain(`시안 ${RESULT_FILES_FOLDED} (example.org)`);
    const more = renderer.root.findAll((item) => typeof item.props.onPress === 'function' && words(item) === t('phone.blocks.resultMore'));
    act(() => more[0]!.props.onPress());
    expect(links()).toHaveLength(paths.length);
    expect(links().map(words)).toEqual(paths.map((_, n) => `시안 ${n}`));
    expect(openURL).not.toHaveBeenCalled();
  });

  it('routes a folded result’s inline link and the file below its fold to the same run', () => {
    const onOpenFile = jest.fn();
    const result = '[문서](/Users/me/project/docs/read.md)' + '\n줄'.repeat(RESULT_PREVIEW_LINES) + '\n![](out/phone.png)';
    const runs = normalizeMighty({
      style: 'cli',
      runs: [{ id: 'r1', input: 'go', status: 'completed', blocks: [], result, resultFiles: [note, image] }],
    })!.runs;
    act(() => {
      renderer = TestRenderer.create(createElement(MightyRunList, { runs, workspacePath, onOpenFile }));
    });
    expect(links()).toHaveLength(1);
    const imageRow = renderer.root.findAll(
      (node) => typeof node.props.onPress === 'function' && node.props.accessibilityLabel?.includes('out/phone.png'),
    );
    act(() => {
      links()[0]!.props.onPress();
      imageRow[0]!.props.onPress();
    });
    expect(onOpenFile.mock.calls).toEqual([[note, 'r1'], [image, 'r1']]);
  });
});
