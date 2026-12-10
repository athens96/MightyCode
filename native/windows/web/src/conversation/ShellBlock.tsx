import { memo, useCallback } from 'react';
import { shallowEqual, useServices } from '../app/context';
import { usePaneStoreSelector } from '../pane/shown';
import { Icon } from '../icons/Icon';
import type { ShellBlockRun } from '../store/models';
import { EditorCode } from './EditorCode';
import { shellBlockBusy } from './shellBlocks';

export interface ShellBlockProps {
  text: string;
  language: string | null;
  paneId: string;
  runKey: string;
  command: string;
}

/**
 * A reply's shell block with its Run link on the language line (spec: run-shell-blocks): the click runs `command` in the agent's
 * terminal pane (MainWindow.ShellBlockRuns.cs), the pane's `shellRuns` record brings its state, and its output stands
 * under the code in the code style. The block itself is the reply's editor code (EditorCode.tsx), Run on its bar. Reads only the pane's records, so a streamed line elsewhere draws nothing here.
 */
export const ShellBlock = memo(function ShellBlock({ text, language, paneId, runKey, command }: ShellBlockProps) {
  const { record, busy, remote } = usePaneStoreSelector(
    (state) => {
      const snapshot = state.snapshot;
      const pane = snapshot?.sessions.find((item) => item.id === paneId);
      const runs = pane?.shellRuns;
      const rec = runs?.find((run) => run.key === runKey && run.command === command);
      // A remote workspace's pane runs on its host: nothing here runs in its folder.
      const isRemote = snapshot?.workspaces.some((item) => item.id === pane?.workspaceId && item.remote != null) ?? false;
      return { record: rec, busy: shellBlockBusy(runs, runKey, command), remote: isRemote };
    },
    (a, b) => a.busy === b.busy && a.remote === b.remote && shallowEqual(a.record, b.record),
  );
  return (
    <>
      <EditorCode
        text={text}
        language={language}
        shellBlock={runKey}
        action={!remote && <ShellBlockAction paneId={paneId} runKey={runKey} command={command} record={record} busy={busy} />}
      />
      {record && record.output.length > 0 && (
        <div className="code-block shell-block-output" data-code-block="" data-shell-output={runKey}>
          <pre data-text="" data-code="">{record.output.replace(/[\r\n]+$/, '')}</pre>
        </div>
      )}
    </>
  );
});

/** The language line's trailing side: Run, or the state (the tool row's squares) with Stop or Run again. */
const ShellBlockAction = memo(function ShellBlockAction({ paneId, runKey, command, record, busy }: { paneId: string; runKey: string; command: string; record: ShellBlockRun | undefined; busy: boolean }) {
  const { bridge, t } = useServices();
  const run = useCallback(() => void bridge.call('shellBlockRun', { paneId, key: runKey, command }).catch(() => {}), [bridge, paneId, runKey, command]);
  const stop = useCallback(() => void bridge.call('shellBlockStop', { paneId, key: runKey }).catch(() => {}), [bridge, paneId, runKey]);
  const again = (label: string) => (
    <button type="button" className="shell-block-link" disabled={busy} title={busy ? t('run.shellBlock.busy') : t('run.shellBlock.help')} onClick={run}>{label}</button>
  );
  if (!record) {
    return (
      <span className="shell-block-action" data-shell-state="idle">
        <button type="button" className="shell-block-link" disabled={busy} title={busy ? t('run.shellBlock.busy') : t('run.shellBlock.help')} onClick={run}>
          <Icon name="play" size={10} weight={2.5} />
          {t('run.shellBlock.run')}
        </button>
      </span>
    );
  }
  const square = record.state === 'running' ? 'run' : record.state === 'completed' ? 'done' : record.state === 'failed' ? 'err' : 'stop';
  const word = record.state === 'running' ? t('run.shellBlock.running') : record.state === 'completed' ? t('run.shellBlock.done')
    : record.state === 'failed' ? t('run.shellBlock.failed', { code: record.exitCode == null ? '–' : String(record.exitCode) })
      : record.state === 'stopped' ? t('run.shellBlock.stopped') : t('run.shellBlock.interrupted');
  return (
    <span className="shell-block-action" data-shell-state={record.state}>
      <span className={'tool-square ' + square} aria-hidden="true">
        {square === 'done' ? <Icon name="check" size={11} weight={4} /> : square === 'err' ? <Icon name="x" size={11} weight={4} />
          : square === 'stop' ? <Icon name="minus" size={11} weight={4} /> : <span className="tool-square-dot" />}
      </span>
      <span className={'shell-block-state' + (square === 'err' ? ' failed' : square === 'run' ? ' running' : '')} role="status" aria-live="polite">{word}</span>
      {record.state === 'running'
        ? <button type="button" className="shell-block-link" title={t('tooltip.shellBlock.stop')} onClick={stop}>{t('run.shellBlock.stop')}</button>
        : again(t('run.shellBlock.again'))}
    </span>
  );
});
