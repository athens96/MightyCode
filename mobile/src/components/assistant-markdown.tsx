import { Component, useMemo, useState, type ReactNode } from 'react';
import { Linking, Pressable, ScrollView, StyleSheet, Text, View, type TextStyle } from 'react-native';
import * as Clipboard from 'expo-clipboard';
import Markdown, { MarkdownIt, renderRules, stringToTokens, tokensToAST, type ASTNode, type RenderRules } from 'react-native-markdown-display';
import type { MobileResultFile } from '@/api/types';
import { fenceLanguage, MAX_FENCE_HIGHLIGHT } from '@/lib/code-fence';
import { highlight, splitLines, type TokenKind } from '@/lib/highlight';
import { t } from '@/lib/i18n';
import { isOpenableLink, prepareMarkdown } from '@/lib/markdown';
import { RESULT_FILES_FOLDED, resultReference } from '@/lib/result-files';
import { headingFontFamily, monoFontFamily, radius, spacing, usePalette, useStyles, type Palette } from '@/theme';

/**
 * Bare URLs become links, newlines stay line breaks, and raw HTML stays text.
 */
const parser = MarkdownIt({ html: false, linkify: true, breaks: true, typographer: false });
// Only answers can resolve file: destinations against the host's verified file list.
const answerParser = MarkdownIt(parser.options);
answerParser.validateLink = (url: string) => /^file:\/\/\/(?!\/)/i.test(url) || parser.validateLink(url);
// Linkify would turn README.md into http://README.md and split that name off the
// end of a Windows path. Keep file tokens whole without disabling bare domains.
const matchLinks = answerParser.linkify.match.bind(answerParser.linkify);
const sourceName = /^[^/?#]+\.(?:md|rs|sh|py|js|ts|rb|go|kt|cs|cc|pl|mm)(?::\d+)?(?:[?#].*)?$/i;
answerParser.linkify.match = (text: string) =>
  matchLinks(text)?.filter(({ schema, index, raw }: { schema: string; index: number; raw: string }) =>
    schema || (text[index - 1] !== '\\' && !sourceName.test(raw)),
  );

/** A table cell's fixed width, so the columns line up across rows inside the sideways scroller. */
const CELL_WIDTH = 140;

/**
 * The reply reads as GitHub draws Markdown: 1.6 leading, roomy paragraphs, the two top
 * headings ruled underneath, inline code on a neutral grey wash in body ink, fenced code as
 * a coloured ink block under a bar with its language and a copy button, quotes set off by a
 * thin rule. The accent is kept for links.
 *
 * A paragraph is a plain column: the library's own paragraph is a wrapping row, and a row
 * measures its one text child narrower than the line it then draws, so the ends of long
 * lines (often Korean, often after a break) were clipped. Inline code carries no padding or
 * border for the same reason: a nested text with insets is measured without them.
 */
const makeMarkdownStyles = (palette: Palette, size: number) => {
  const gap = size >= 15 ? spacing.xl : spacing.lg;
  return StyleSheet.create({
    body: { color: palette.text, fontSize: size, lineHeight: Math.round(size * 1.6) },
    heading1: {
      borderBottomColor: palette.border,
      borderBottomWidth: StyleSheet.hairlineWidth,
      color: palette.text,
      fontFamily: headingFontFamily,
      fontSize: size + 5,
      fontWeight: '700',
      lineHeight: Math.round((size + 5) * 1.35),
      marginBottom: spacing.lg,
      marginTop: spacing.lg,
      paddingBottom: spacing.sm,
    },
    heading2: {
      borderBottomColor: palette.border,
      borderBottomWidth: StyleSheet.hairlineWidth,
      color: palette.text,
      fontFamily: headingFontFamily,
      fontSize: size + 2,
      fontWeight: '700',
      lineHeight: Math.round((size + 2) * 1.4),
      marginBottom: spacing.lg,
      marginTop: spacing.lg,
      paddingBottom: spacing.sm,
    },
    heading3: {
      color: palette.text,
      fontFamily: headingFontFamily,
      fontSize: size + 1,
      fontWeight: '700',
      lineHeight: Math.round((size + 1) * 1.45),
      marginBottom: spacing.md,
      marginTop: spacing.md,
    },
    heading4: { color: palette.text, fontSize: size, fontWeight: '600', marginBottom: spacing.md, marginTop: spacing.sm },
    heading5: { color: palette.textMuted, fontSize: size - 1, fontWeight: '600', marginBottom: spacing.xs },
    heading6: { color: palette.textMuted, fontSize: size - 2, fontWeight: '600', marginBottom: spacing.xs },
    em: { fontStyle: 'italic' },
    s: { textDecorationLine: 'line-through' },
    paragraph: { marginBottom: gap, marginTop: 0 },
    strong: { fontWeight: '600' },
    link: { color: palette.accent, textDecorationLine: 'underline' },
    bullet_list: { marginBottom: gap },
    ordered_list: { marginBottom: gap },
    list_item: { marginBottom: spacing.sm },
    bullet_list_icon: { color: palette.textMuted, marginLeft: spacing.sm, marginRight: spacing.lg },
    ordered_list_icon: { color: palette.textMuted, marginLeft: spacing.sm, marginRight: spacing.lg },
    code_inline: {
      backgroundColor: palette.codeInline,
      borderRadius: radius.sm,
      borderWidth: 0,
      color: palette.text,
      fontFamily: monoFontFamily,
      fontSize: size - 2,
      padding: 0,
    },
    // The library merges its own light box (#f5f5f5, a grey border, padding) under these
    // entries; the code sits straight on the fence's ink, so that box is cleared (MC-267).
    code_block: fenceCode(palette),
    fence: fenceCode(palette),
    blockquote: {
      backgroundColor: 'transparent',
      borderLeftColor: palette.border,
      borderLeftWidth: 3,
      marginBottom: gap,
      marginLeft: 0,
      paddingHorizontal: spacing.lg,
    },
    hr: { backgroundColor: palette.border, height: 1, marginVertical: spacing.xl },
    table: { borderColor: palette.border, borderRadius: radius.md, borderWidth: StyleSheet.hairlineWidth, marginBottom: gap },
    thead: { backgroundColor: palette.surfaceRaised },
    tr: { borderBottomWidth: StyleSheet.hairlineWidth, borderColor: palette.border, flexDirection: 'row' },
    th: { color: palette.text, flex: 0, fontWeight: '600', padding: spacing.md, width: CELL_WIDTH },
    td: { color: palette.text, flex: 0, padding: spacing.md, width: CELL_WIDTH },
    image: { borderRadius: radius.sm, marginBottom: gap },
    image_alt: { color: palette.textMuted, fontStyle: 'italic' },
    // The rules below draw these themselves; the library's own entries are not used.
    paragraphBox: { marginBottom: gap, marginTop: 0, width: '100%' },
    fenceBox: { backgroundColor: palette.codeSurface, borderRadius: radius.md, marginBottom: gap, overflow: 'hidden' },
    fenceBar: {
      alignItems: 'center',
      backgroundColor: palette.codeBar,
      flexDirection: 'row',
      gap: spacing.md,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.sm,
    },
    fenceLabel: { color: palette.codeLabel, flex: 1, fontFamily: monoFontFamily, fontSize: 11, fontWeight: '600', textTransform: 'uppercase' },
    fenceCopy: { color: palette.codeLabel, fontSize: 12, fontWeight: '600' },
    fenceCopied: { color: palette.codeString, fontSize: 12, fontWeight: '600' },
    fenceScroll: { paddingHorizontal: spacing.xl, paddingVertical: spacing.lg },
  });
};

/** Code text inside a fenced block: no box of its own, on the block's ink. */
export function fenceCode(palette: Palette): TextStyle {
  return {
    backgroundColor: 'transparent',
    borderRadius: 0,
    borderWidth: 0,
    color: palette.codeText,
    fontFamily: monoFontFamily,
    fontSize: 12,
    lineHeight: 19,
    padding: 0,
  };
}

// Two fixed factories: `useStyles` caches by factory identity.
const regularStyles = (palette: Palette) => makeMarkdownStyles(palette, 15);
const compactStyles = (palette: Palette) => makeMarkdownStyles(palette, 13);

function tokenColor(palette: Palette, kind: TokenKind | undefined): string | undefined {
  switch (kind) {
    case 'keyword':
      return palette.codeKeyword;
    case 'string':
      return palette.codeString;
    case 'comment':
      return palette.codeComment;
    case 'number':
      return palette.codeNumber;
    default:
      return undefined;
  }
}

/** The bar's copy button: the whole block's code, then a short "copied" mark. */
function CopyCode({ code, styles }: { code: string; styles: Record<string, TextStyle> }) {
  const [copied, setCopied] = useState(false);
  return (
    <Pressable
      accessibilityLabel={t('menu.copyCodeBlock')}
      accessibilityRole="button"
      hitSlop={spacing.lg}
      onPress={() => {
        void Clipboard.setStringAsync(code).then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        });
      }}
    >
      <Text style={copied ? styles.fenceCopied : styles.fenceCopy}>{copied ? '✓' : t('pane.copyButton')}</Text>
    </Pressable>
  );
}

/** A fenced block: a bar with the fence's language and a copy button over the coloured code. */
function CodeFence({ code, info, styles, codeStyle }: { code: string; info: string | null; styles: Record<string, any>; codeStyle: TextStyle }) {
  const palette = usePalette();
  const { label, language } = fenceLanguage(info);
  const lines = useMemo(
    () => splitLines(code, code.length > MAX_FENCE_HIGHLIGHT ? [] : highlight(code, language)),
    [code, language],
  );
  return (
    <View style={styles.fenceBox}>
      <View style={styles.fenceBar}>
        <Text style={styles.fenceLabel} numberOfLines={1}>
          {label ?? ''}
        </Text>
        <CopyCode code={code} styles={styles} />
      </View>
      <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.fenceScroll}>
        <Text selectable style={codeStyle}>
          {lines.map((segments, row) => (
            <Text key={row}>
              {segments.map((segment, at) => {
                const color = tokenColor(palette, segment.kind);
                return color ? (
                  <Text key={at} style={{ color }}>
                    {segment.text}
                  </Text>
                ) : (
                  segment.text
                );
              })}
              {row < lines.length - 1 ? '\n' : ''}
            </Text>
          ))}
        </Text>
      </ScrollView>
    </View>
  );
}

/** A code block keeps its lines: it scrolls sideways instead of wrapping. */
function codeRule(key: 'fence' | 'code_block'): RenderRules[string] {
  return (node, _children, _parent, styles, inheritedStyles = {}) => {
    const content = typeof node.content === 'string' ? node.content.replace(/\n+$/, '') : '';
    // The fence's info string (` ```ts `); the library keeps it but does not type it.
    const sourceInfo = (node as { sourceInfo?: unknown }).sourceInfo;
    const info = key === 'fence' && typeof sourceInfo === 'string' ? sourceInfo : null;
    return <CodeFence key={node.key} code={content} info={info} styles={styles} codeStyle={StyleSheet.flatten([inheritedStyles, styles[key]])} />;
  };
}

/** A paragraph as a column holding its one run of text (see `makeMarkdownStyles`). */
const paragraphRule: NonNullable<RenderRules[string]> = (node, children, _parent, styles) => (
  <View key={node.key} style={styles.paragraphBox}>
    {children}
  </View>
);

/** A line break as a bare newline inside the paragraph's text, with no box of its own. */
const breakRule: NonNullable<RenderRules[string]> = (node) => <Text key={node.key}>{'\n'}</Text>;

/**
 * An image is never fetched: its alt text stands in, as in the Mac's messages. The
 * library's own rule loads any http(s) address and turns every other source into
 * `https://<src>`, so a result or a workspace file could make the phone call out.
 */
export const imageRule: NonNullable<RenderRules[string]> = (node, _children, _parent, styles) => {
  const alt = referenceLabel(node);
  return alt ? (
    <Text key={node.key} style={styles.image_alt}>
      {alt}
    </Text>
  ) : null;
};

function referenceLabel(node: ASTNode): string {
  if (node.type === 'image') {
    const alt = node.attributes?.alt;
    if (typeof alt === 'string' && alt.trim()) return alt.trim();
  }
  return node.children.length ? node.children.map(referenceLabel).join('') : node.content;
}

/** Show a host name without exposing an image's signed query, or following it. */
function webHost(url: string): string | undefined {
  if (!/^https?:\/\//i.test(url)) return undefined;
  try {
    const target = new URL(url);
    return target.username || target.password ? undefined : target.host;
  } catch {
    return undefined;
  }
}

interface ResultLinks {
  resultFiles?: readonly MobileResultFile[];
  workspacePath?: string;
  onOpenFile?: (file: MobileResultFile) => void;
}

const external = (url: string) => () => void Linking.openURL(url).catch(() => undefined);

/** Use the answer's own parser to skip fenced examples and keep a linked thumbnail's outer destination. */
function answerLinks(text: string): Map<string, string> {
  const links = new Map<string, string>();
  const collect = (nodes: ASTNode[]) => {
    for (const node of nodes) {
      let url: string | undefined;
      if (node.type === 'link') url = node.attributes.href;
      if (node.type === 'image') url = node.attributes.src;
      if (node.type === 'code_inline' && /^https?:\/\/\S+$/i.test(node.content)) url = node.content;
      if (url) {
        // An inferred site can be a filename. Only surface explicit web destinations in this list.
        const label = referenceLabel(node).trim();
        if (node.markup === 'linkify' && !/^https?:\/\//i.test(label)) continue;
        if (!links.has(url)) links.set(url, label);
      } else if (node.children.length) collect(node.children);
    }
  };
  collect(tokensToAST(stringToTokens(prepareMarkdown(text), answerParser)));
  return links;
}

/** Verified files already have a row below the card. Keep other links discoverable above "Show all". */
function hiddenLinks(text: string, preview: string) {
  if (!/https?:\/\/|\]/i.test(text)) return undefined;
  const shown = answerLinks(preview);
  const all = answerLinks(text);
  for (const url of shown.keys()) all.delete(url);
  return all;
}

function foldedLinks(hidden: ReadonlyMap<string, string>, files?: readonly MobileResultFile[], root?: string) {
  const links = [];
  for (const [url, label] of hidden) {
    const host = webHost(url);
    const local = resultReference(url, files, root);
    const path = host ?? local?.path;
    if (local?.file || !path) continue;
    const title = label && label !== path && !/^https?:\/\//i.test(label) ? label + ' (' + path + ')' : path;
    links.push({ url, title, onPress: host ? external(url) : undefined });
    if (links.length === RESULT_FILES_FOLDED) break;
  }
  return links;
}

function referenceRules({ resultFiles, workspacePath, onOpenFile }: ResultLinks): RenderRules {
  const lookup = (target: string) => resultReference(target, resultFiles, workspacePath);
  const insideLink = (parents: ASTNode[]) => parents.some((node) => node.type === 'link' || node.type === 'blocklink');
  const open = (file?: MobileResultFile) => file && onOpenFile ? () => onOpenFile(file) : undefined;

  const reference: NonNullable<RenderRules[string]> = (node, children, parents, styles) => {
    const image = node.type === 'image';
    if (image && insideLink(parents)) return imageRule(node, children, parents, styles);
    const url: string = image ? node.attributes.src : node.attributes.href;
    const host = image ? webHost(url) : undefined;
    const label = referenceLabel(node).trim() || (host ? t('images.remote') : '');
    // An exact file wins over an inferred domain. An explicit link always uses its destination.
    const inferred = node.markup === 'linkify' && resultFiles?.length ? lookup(label) : undefined;
    const local = inferred?.file ? inferred : lookup(url);
    if (image && !local && !host) return imageRule(node, children, parents, styles);
    const web = image ? !!host : !local && isOpenableLink(url);
    const onPress = web ? external(url) : open(local?.file);
    const path = local?.path ?? host;
    const title = web && label && node.type === 'link' ? children : label || path || (web ? url : '');
    return (
      <Text
        key={node.key}
        accessibilityRole={onPress ? 'link' : undefined}
        onPress={onPress}
        style={[styles.body, onPress && styles.link]}
      >
        {title}
        {label && path && path !== label ? ' (' + path + ')' : null}
      </Text>
    );
  };

  // An entire inline-code span or plain text token can name a file. Do not scan
  // prose, code fences, or link labels for things to open.
  const inline: NonNullable<RenderRules[string]> = (node, children, parents, styles, inherited) => {
    const text = node.content;
    if (!insideLink(parents)) {
      const file = resultFiles?.length && onOpenFile ? lookup(text)?.file : undefined;
      const web = node.type === 'code_inline' && /^(https?:\/\/|mailto:)\S+$/i.test(text);
      const onPress = web ? external(text) : open(file);
      if (onPress) {
        return (
          <Text key={node.key} accessibilityRole="link" onPress={onPress} style={[inherited, styles[node.type], styles.link]}>
            {text}
          </Text>
        );
      }
    }
    return renderRules[node.type]!(node, children, parents, styles, inherited);
  };
  return { link: reference, blocklink: reference, image: reference, code_inline: inline, text: inline };
}

/** A table wider than the phone scrolls sideways instead of squeezing every column. */
export const rules: RenderRules = {
  paragraph: paragraphRule,
  hardbreak: breakRule,
  softbreak: breakRule,
  fence: codeRule('fence'),
  code_block: codeRule('code_block'),
  image: imageRule,
  table: (node, children, _parent, styles) => (
    <ScrollView key={node.key} horizontal showsHorizontalScrollIndicator>
      <View style={styles._VIEW_SAFE_table}>{children}</View>
    </ScrollView>
  ),
};

/** The same rules with every run of prose selectable, so a long press can copy it. */
export const selectableRules: RenderRules = {
  ...rules,
  textgroup: (node, children, _parent, styles) => (
    <Text key={node.key} selectable style={styles.textgroup}>
      {children}
    </Text>
  ),
};

interface BoundaryProps {
  text: string;
  fallbackStyle: TextStyle;
  selectable: boolean;
  children: ReactNode;
}

/** Renders markdown, degrading to plain text if the renderer throws on odd input. */
class MarkdownBoundary extends Component<BoundaryProps, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError(): { failed: boolean } {
    return { failed: true };
  }

  render(): ReactNode {
    if (this.state.failed) {
      return (
        <Text selectable={this.props.selectable} style={this.props.fallbackStyle}>
          {this.props.text}
        </Text>
      );
    }
    return this.props.children;
  }
}

/**
 * Markdown as the Mac's result wrote it: headings, lists, quotes, tables, code,
 * links, and images as their alt text. `compact` is the smaller size the Mighty blocks use;
 * `selectable` lets the prose be long-pressed and copied, as code always can.
 */
export function AssistantMarkdown({
  text,
  compact = false,
  selectable = false,
  answer = false,
  foldedAnswer,
  resultFiles,
  workspacePath,
  onOpenFile,
}: ResultLinks & {
  text: string;
  compact?: boolean;
  selectable?: boolean;
  /** A reply can offer remote images as links and open files verified for this run. */
  answer?: boolean;
  /** Full answer when this is just the head of a result card. */
  foldedAnswer?: string;
}) {
  const markdownStyles = useStyles(compact ? compactStyles : regularStyles);
  const prepared = useMemo(() => prepareMarkdown(text), [text]);
  const hidden = useMemo(() => answer && foldedAnswer ? hiddenLinks(foldedAnswer, text) : undefined, [answer, foldedAnswer, text]);
  const extraLinks = hidden ? foldedLinks(hidden, resultFiles, workspacePath) : [];
  const displayRules = useMemo(() => {
    const base = selectable ? selectableRules : rules;
    return answer ? { ...base, ...referenceRules({ resultFiles, workspacePath, onOpenFile }) } : base;
  }, [answer, selectable, resultFiles, workspacePath, onOpenFile]);
  return (
    <MarkdownBoundary text={text} fallbackStyle={markdownStyles.body} selectable={selectable}>
      <Markdown
        markdownit={answer ? answerParser : parser}
        rules={displayRules}
        style={markdownStyles}
        onLinkPress={isOpenableLink}
      >
        {prepared}
      </Markdown>
      {extraLinks.map(({ url, title, onPress }) => (
        <Text
          key={url}
          numberOfLines={2}
          ellipsizeMode="middle"
          accessibilityRole={onPress ? 'link' : undefined}
          onPress={onPress}
          style={[markdownStyles.body, onPress && markdownStyles.link]}
        >
          {title}
        </Text>
      ))}
    </MarkdownBoundary>
  );
}
