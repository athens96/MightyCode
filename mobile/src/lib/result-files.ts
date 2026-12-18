import { MAX_RUN_RESULT_FILES, type MobileResultFile } from '@/api/types';

/**
 * The files a Mighty run's final result names (`MobileMightyRun.resultFiles`). The host
 * finds them with the very rule the desktop's 결과에 나온 파일 panel uses and sends only
 * real files inside the workspace. Only those entries can be passed to the preview.
 */

/** Rows the list shows before it asks to show the rest. */
export const RESULT_FILES_FOLDED = 5;
/** The longest path the file preview route takes, in UTF-8 bytes (docs/mobile-remote.md "파일"). */
export const MAX_RESULT_FILE_PATH_BYTES = 4096;
// Percent-decoding a destination can introduce control and direction marks after the
// answer has already passed through the normal display-text filter.
const unsafePath = /[\u0000-\u001f\u007f-\u009f\u2028-\u202e\u2066-\u2069]/;

function utf8Bytes(text: string): number {
  let bytes = 0;
  for (const char of text) {
    const code = char.codePointAt(0) ?? 0;
    bytes += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return bytes;
}

/**
 * A path the file preview route would take: relative, `/`-joined, with no empty, `.` or
 * `..` component, no NUL, no backslash, at most `MAX_RESULT_FILE_PATH_BYTES`.
 */
function previewablePath(path: string): boolean {
  if (path.length === 0 || unsafePath.test(path) || path.includes('\\') || utf8Bytes(path) > MAX_RESULT_FILE_PATH_BYTES) return false;
  return path.split('/').every((part) => part.length > 0 && part !== '.' && part !== '..');
}

/**
 * `resultFiles` as the host sent it: entries with a path the preview route takes, a line
 * only when it is a positive integer, each path once, at most `MAX_RUN_RESULT_FILES`.
 * Undefined for anything else or nothing left, so an older host and an empty list look alike.
 */
export function parseResultFiles(raw: unknown): MobileResultFile[] | undefined {
  if (!Array.isArray(raw)) return undefined;
  const seen = new Set<string>();
  const files: MobileResultFile[] = [];
  for (const item of raw) {
    if (files.length >= MAX_RUN_RESULT_FILES) break;
    if (item === null || typeof item !== 'object' || Array.isArray(item)) continue;
    const { path, line } = item as Record<string, unknown>;
    // The workspace resolver also refuses drive letters, alternate streams and schemes.
    if (typeof path !== 'string' || path.includes(':') || !previewablePath(path) || seen.has(path)) continue;
    seen.add(path);
    const file: MobileResultFile = { path };
    if (typeof line === 'number' && Number.isInteger(line) && line > 0) file.line = line;
    files.push(file);
  }
  return files.length > 0 ? files : undefined;
}

/**
 * The text of a local destination and, only on an exact match, the host's file.
 * A host path may be absolute in the answer but is always relative in resultFiles.
 * Without its workspace root we cannot tell two absolute paths with the same tail apart.
 */
export function resultReference(
  destination: string,
  files?: readonly MobileResultFile[],
  workspacePath?: string,
): { path: string; file?: MobileResultFile } | undefined {
  if (!destination || destination.length > MAX_RESULT_FILE_PATH_BYTES * 3 || destination.startsWith('#')) return undefined;
  // A sandbox reference belongs to another filesystem. Keep a name for the
  // reader without looking up a same-named file here or revealing its query.
  if (/^sandbox:\/(?!\/)/i.test(destination)) {
    const source = destination.split(/[?#]/, 1)[0]!;
    try {
      const name = decodeURIComponent(source.slice(source.lastIndexOf('/') + 1));
      return previewablePath(name) && !/[/:?#]/.test(name) ? { path: name } : undefined;
    } catch {
      return undefined;
    }
  }
  // Classify schemes before decoding. An invalid percent escape in a web image
  // must not turn its URL into a file label or leak an otherwise hidden source.
  const fileUrl = /^file:\/\/\/(?!\/)/i.test(destination);
  const drive = /^[a-z]:(?:[/\\]|%5c|%2f)/i.test(destination);
  const rootFileLine = /^[^/:]+\.\w{1,12}:[1-9]\d{0,5}$/.test(destination);
  if (!fileUrl && !drive && !rootFileLine && /^[a-z][a-z0-9.+-]*:/i.test(destination)) return undefined;
  let path: string;
  try {
    path = decodeURIComponent(fileUrl ? destination.slice('file://'.length) : destination).replace(/\\/g, '/');
  } catch {
    return { path: destination };
  }
  if (unsafePath.test(path)) return { path: destination };
  if (fileUrl) path = path.replace(/^\/([A-Za-z]:\/)/, '$1');
  if (path.startsWith('//')) return undefined;
  if (path.startsWith('/') || /^[A-Za-z]:\//.test(path)) {
    if (!workspacePath) return { path };
    const root = workspacePath.replace(/\\/g, '/').replace(/\/$/, '') + '/';
    const prefix = path.slice(0, root.length);
    const matches = /^[A-Za-z]:\//.test(root) ? prefix.toLowerCase() === root.toLowerCase() : prefix === root;
    if (!matches) return { path };
    path = path.slice(root.length);
  }
  path = path.replace(/^\.\//, '');
  if (!files?.length || !previewablePath(path)) return { path };
  // A literal filename ending in a line marker takes precedence, just as on the host.
  const file = files.find((entry) => entry.path === path);
  if (file) return { path, file };
  const withoutLine = path.replace(/(?::|#L)[1-9]\d{0,5}$/, '');
  return { path, file: withoutLine === path ? undefined : files.find((entry) => entry.path === withoutLine) };
}

/**
 * What a row shows: the file's name (with `:line` when the result gave one) and the folder
 * it is in, relative to the workspace (`""` at the root), which tells same names apart.
 */
export function resultFileParts(file: MobileResultFile): { name: string; line: string; folder: string } {
  const slash = file.path.lastIndexOf('/');
  return {
    name: file.path.slice(slash + 1),
    line: file.line !== undefined ? `:${file.line}` : '',
    folder: slash > 0 ? file.path.slice(0, slash) : '',
  };
}

/** The rows shown: the first `RESULT_FILES_FOLDED` until the rest are asked for, and how many are held back. */
export function shownResultFiles(files: readonly MobileResultFile[], all: boolean): { shown: readonly MobileResultFile[]; hidden: number } {
  if (all || files.length <= RESULT_FILES_FOLDED) return { shown: files, hidden: 0 };
  return { shown: files.slice(0, RESULT_FILES_FOLDED), hidden: files.length - RESULT_FILES_FOLDED };
}

/**
 * The workspace file preview a row opens: the same screen the files browser opens a file in. `origin` is the pane
 * (`session`) and the Mighty run (`run`, the `MobileMightyRun` the list belongs to) whose originals its 변경사항 compare with.
 */
export function resultFileRoute(
  hostId: string,
  workspaceId: string,
  file: MobileResultFile,
  origin?: { session: string; run: string; folder?: string },
) {
  if (!origin) return { pathname: '/host/[hostId]/workspace/[workspaceId]/file' as const, params: { hostId, workspaceId, path: file.path } };
  // MC-429: the folder mark the list came with, so the host opens nothing if the pane has moved to another folder since.
  const folder = origin.folder ? { folder: origin.folder } : {};
  return {
    pathname: '/host/[hostId]/workspace/[workspaceId]/file' as const,
    params: { hostId, workspaceId, path: file.path, session: origin.session, run: origin.run, ...folder },
  };
}
