import { memo, useEffect, useState } from 'react';
import { useServices } from '../app/context';
import type { AgentActivity, AgentImageRef, LogEntry } from '../store/models';
import { durationLabel, entryTime, lines, providerLabel, toolStateKey } from './format';
import { CodeBlock, Markdown, Questionnaire } from './MarkdownView';
import { ProviderMark } from './ProviderMark';
import { Icon } from '../icons/Icon';
import { parseQuestionnaire } from './questionnaire';
import { requestSourceLabel } from './requestSource';
import { ReportCard } from './ReportSummary';
import { reportInput, type ReportSummary } from './reports';
import { NoticeChip } from './NoticeChip';
import { cachedOutput, outputKey, rememberOutput } from './activityOutput';
import { imageBase, logImageUrl } from '../pictures/logImages';
import { usePaneStoreSelector } from '../pane/shown';

export interface EntryProps {
  entry: LogEntry;
  reports?: ReportSummary;
  paneId: string;
  /** The pane's agent, for a reply that does not name its own. */
  provider: string;
  /** A shell pane: its replies are output, drawn as code. */
  shell: boolean;
  /** The tool call is live: the pane runs and the call is running or waiting (only ever true for such an entry). */
  live: boolean;
  /** The tool's output is unfolded. */
  expanded: boolean;
  onToggle: (id: string) => void;
}

/**
 * One log entry as AgentTranscript.Entry draws it in the main pane (cards). Memoized on its props, which for a settled entry
 * never change: only the entry that streams, or a tool whose state or fold changes, draws again.
 */
export const Entry = memo(function Entry(props: EntryProps) {
  const { entry } = props;
  if (entry.activity) return <ToolChip {...props} activity={entry.activity} />;
  if (entry.kind === 'user') {
    const input = reportInput(entry.text, entry.source, !!entry.images?.length);
    return <>
      {(!props.reports || !input.automatic) && <UserBubble entry={entry} paneId={props.paneId} input={input} />}
      {props.reports && <ReportCard reports={props.reports} open={props.expanded} onToggle={() => props.onToggle(entry.id)} />}
    </>;
  }
  if (entry.kind === 'assistant' && !props.shell) return <Reply entry={entry} paneId={props.paneId} provider={entry.provider ?? props.provider} />;
  if (entry.kind === 'output' || entry.kind === 'assistant') {
    return <div className="entry entry-output" data-entry-kind="output"><CodeBlock text={entry.text} /></div>;
  }
  if (entry.kind === 'image') return <Pictures entry={entry} paneId={props.paneId} />;
  return <StatusLine entry={entry} />;
});

function language(): string {
  return globalThis.document?.documentElement.lang || 'en';
}

/** The request: an ink bubble over the right 85%, where it was sent from (MC-523) and its time under the words. */
function UserBubble({ entry, paneId, input }: { entry: LogEntry; paneId: string; input: ReturnType<typeof reportInput> }) {
  const { t } = useServices();
  const time = entryTime(entry.timestamp, language());
  const from = requestSourceLabel(entry.source, t);
  // Mixed sends already have a report card. Only a reopened automatic row needs its own chips.
  const { notices, rest, automatic } = input;
  return (
    <div className="entry entry-user" data-entry-kind="user">
      <div className="user-bubble">
        {automatic && <div className="user-notices">{notices.map((notice, index) => <NoticeChip key={index} notice={notice} />)}</div>}
        {(notices.length === 0 || rest.length > 0) && <div className="user-text" data-text="">{rest}</div>}
        {!!entry.images?.length && <Pictures entry={entry} paneId={paneId} />}
        {(from || time) && (
          <div className="user-time">
            {from && <span className="user-from" title={t('transcript.source.sentFrom', { source: from })}>{from}</span>}{from && time ? '  ·  ' : ''}{time}
          </div>
        )}
      </div>
    </div>
  );
}

/**
 * A reply: one card with the agent's mark, name and time over the questions it asks or its Markdown (its shell blocks runnable).
 * MC-326: Codex's commentary on the way is drawn smaller and quieter than its answer.
 */
function Reply({ entry, paneId, provider }: { entry: LogEntry; paneId: string; provider: string }) {
  const time = entryTime(entry.timestamp, language());
  const questions = parseQuestionnaire(entry.text);
  const commentary = entry.phase === 'commentary';
  return (
    <div className={'entry entry-assistant' + (commentary ? ' entry-commentary' : '')} data-entry-kind="assistant" data-phase={entry.phase}>
      <div className={'reply-card' + (commentary ? ' commentary' : '')}>
        <div className="reply-head">
          <ProviderMark provider={provider} size={13} />
          <span>{providerLabel(provider) + (time ? '  ·  ' + time : '')}</span>
        </div>
        {questions ? <Questionnaire questions={questions} /> : <Markdown text={entry.text} paneId={paneId} entryId={entry.id} answer={!commentary} />}
      </div>
    </div>
  );
}

/**
 * A tool call (AgentTranscript.ToolChip): its state square, name, summary in mono, duration, the state word while live or
 * failed, and the link that folds its output in and out.
 */
function ToolChip({ entry, paneId, activity, live, expanded, onToggle }: EntryProps & { activity: AgentActivity }) {
  const { t } = useServices();
  const name = activity.toolName?.trim() ?? '';
  const detail = activity.summary.length === 0 ? (name.length === 0 ? t('transcript.tool.fallback') : '') : activity.summary;
  const duration = durationLabel(activity, t);
  const failed = activity.state === 'error';
  const state = live || failed ? t(toolStateKey(activity.state)) : null;
  const square = activity.state === 'completed' ? 'done' : failed ? 'err' : live && activity.state === 'waiting' ? 'wait' : live && activity.state === 'running' ? 'run' : 'stop';
  // MC-330: a cut output is a preview of a longer one the host sends when the block is unfolded.
  const cut = activity.outputCut === true;
  const output = cut || activity.output?.trim() ? activity.output ?? '' : null;
  return (
    <div className="entry entry-tool" data-entry-kind="tool" data-tool-state={activity.state}>
      <div className={'tool-chip' + (failed ? ' failed' : '')}>
        <span className={'tool-square ' + square} aria-hidden="true">
          {square === 'done' ? <Icon name="check" size={11} weight={4} /> : square === 'err' ? <Icon name="x" size={11} weight={4} />
            : square === 'stop' ? <Icon name="minus" size={11} weight={4} /> : <span className="tool-square-dot" />}
        </span>
        {name && <span className="tool-name">{name}</span>}
        {detail && <span className="tool-detail" data-text="">{detail}</span>}
        {duration && <span className="tool-meta">{'· ' + duration}</span>}
        {state && <span className={'tool-meta tool-state ' + (failed ? 'failed' : activity.state === 'waiting' ? 'waiting' : 'running')}>{'· ' + state}</span>}
        {output && (
          <button type="button" className="tool-disclosure" title={t('tooltip.entry.toolDetail')} aria-expanded={expanded} onClick={() => onToggle(entry.id)}>
            {t(expanded ? 'transcript.tool.hideDetail' : 'transcript.tool.showDetail')}
          </button>
        )}
        {live && <ToolProgress paneId={paneId} activityId={activity.id} />}
      </div>
      {output !== null && expanded && (cut ? <WholeOutput paneId={paneId} entryId={entry.id} preview={output} bytes={activity.outputBytes} /> : <CodeBlock text={output} />)}
    </div>
  );
}

/** MC-528: what a running call's MCP server last said of its progress: one plain line, cut to the card. */
function ToolProgress({ paneId, activityId }: { paneId: string; activityId: string }) {
  const text = usePaneStoreSelector((state) => state.snapshot?.sessions.find((pane) => pane.id === paneId)?.toolProgress?.[activityId]);
  return text ? <span className="tool-progress" dir="auto" title={text}>{text}</span> : null;
}

/**
 * MC-330: an unfolded output the host sent as a preview: the whole one asked for (`activityOutput`) and drawn once it came; till
 * then the preview with a line saying it comes, or that it did not with a retry.
 */
function WholeOutput({ paneId, entryId, preview, bytes }: { paneId: string; entryId: string; preview: string; bytes?: number }) {
  const { bridge, t } = useServices();
  const key = outputKey(paneId, entryId, bytes);
  const [whole, setWhole] = useState<{ key: string; text: string } | null>(() => {
    const text = cachedOutput(key);
    return text === undefined ? null : { key, text };
  });
  const [failed, setFailed] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (whole?.key === key) return;
    const text = cachedOutput(key);
    if (text !== undefined) {
      setWhole({ key, text });
      return;
    }
    let live = true;
    setFailed(null);
    bridge.call<string | null>('activityOutput', { paneId, entryId })
      .then((value) => {
        if (!live) return;
        if (typeof value !== 'string') { setFailed(key); return; }
        rememberOutput(key, value);
        setWhole({ key, text: value });
      }, () => { if (live) setFailed(key); });
    return () => {
      live = false;
    };
  }, [attempt, bridge, entryId, key, paneId, whole?.key]);
  // An output that grew keeps the one already drawn until the longer one came.
  if (whole) return <CodeBlock text={whole.text} />;
  return (
    <>
      {preview.trim() && <CodeBlock text={preview} />}
      {failed === key ? (
        <div className="tool-output-note failed" role="status">
          <span className="tool-output-dot" aria-hidden="true" />
          <span>{t('transcript.tool.outputFailed')}</span>
          <button type="button" className="tool-disclosure" onClick={() => setAttempt((n) => n + 1)}>{t('transcript.tool.outputRetry')}</button>
        </div>
      ) : (
        <div className="tool-output-note" role="status">
          <span className="tool-output-dot" aria-hidden="true" />
          <span>{t('transcript.tool.outputLoading')}</span>
        </div>
      )}
    </>
  );
}

/** A status line: a circled mark and the words, in errText for an error. */
function StatusLine({ entry }: { entry: LogEntry }) {
  const error = entry.kind === 'error';
  return (
    <div className={'entry entry-status' + (error ? ' error' : '')} data-entry-kind={entry.kind}>
      <span className="status-icon" aria-hidden="true" />
      <div className="status-text" data-text="">{entry.text}</div>
    </div>
  );
}

/** The pictures an entry shows, then their source in small grey type. */
export function Pictures({ entry, paneId }: { entry: LogEntry; paneId: string }) {
  return (
    <div className="entry entry-image" data-entry-kind="image">
      <div className="thumbnails">
        {(entry.images ?? []).map((image, index) => <Thumbnail key={image.hash + index} image={image} paneId={paneId} />)}
      </div>
      {entry.kind === 'image' && lines(entry.text).map((line, index) => <div key={index} className="image-caption" data-text="">{line}</div>)}
    </div>
  );
}

/**
 * A thumbnail at most 480 × 640, never larger than the picture, drawn from the host's `mightyimage` address (MC-330: the page holds
 * the address, not the picture); `images.loading` until the address is known, `images.missing` if the picture does not load.
 * A click, Enter or Space opens it in the picture viewer (MainWindow.TranscriptImages.cs OpenTranscriptImage).
 */
function Thumbnail({ image, paneId }: { image: AgentImageRef; paneId: string }) {
  const { bridge, store, t } = useServices();
  const [root, setRoot] = useState<string | null | undefined>(undefined);
  const [broken, setBroken] = useState(false);
  useEffect(() => {
    let live = true;
    void imageBase(bridge).then((value) => {
      if (live) setRoot(value);
    });
    return () => {
      live = false;
    };
  }, [bridge]);
  if (root === undefined) return <div className="image-note">{t('images.loading')}</div>;
  if (root === null || broken || !image.hash) return <div className="image-note">{t('images.missing')}</div>;
  const url = logImageUrl(root, paneId, image.hash);
  const scale = Math.min(1, 480 / Math.max(1, image.width), 640 / Math.max(1, image.height));
  const size = image.width > 0 && image.height > 0 ? { width: Math.round(image.width * scale), height: Math.round(image.height * scale) } : undefined;
  const open = () => store.dispatch({ kind: 'picture', picture: { url, alt: image.source, source: { paneId, hash: image.hash } } });
  return (
    <button type="button" className="thumbnail-button" data-testid="thumbnail" title={t('tooltip.entry.openImage', { source: image.source })} aria-label={t('images.entry.one', { source: image.source })} onClick={open}>
      <img className="thumbnail" src={url} alt={image.source} style={size} draggable={false} loading="lazy" decoding="async" onError={() => setBroken(true)} />
    </button>
  );
}
