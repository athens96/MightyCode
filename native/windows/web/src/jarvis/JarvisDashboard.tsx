import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import { isDictating, isReadingAloud, isReadingAloudIn, speakAnswer, stopReadAloud, subscribeReadAloud } from '../composer/readAloud';
import { resolveVoiceLanguage } from '../composer/voiceModel';
import { Icon } from '../icons/Icon';
import { useChoosePane } from '../shell/choosePane';
import { openBotHome } from '../shell/BotHome';
import { Banners } from '../shell/Chrome';
import { openNotices } from '../shell/ReportBox';
import { BetaBadge } from '../shell/parts';
import { Questions } from './Questions';
import { JarvisAssistant } from './Assistant';
import { Core, type Phase } from './Core';
import type { useJarvisWindow } from './fullscreen';
import { Clock, Instruments, Schedule } from './Instruments';
import { ModeSwitch } from './ModeSwitch';
import { briefing, briefingOwner } from './briefing';
import { useSystem } from './system';
import { workList } from './work';
import { WorkPanel } from './WorkPanel';
import './jarvis.css';

type Props = { blocked?: boolean; onCode: () => boolean; fullscreen: ReturnType<typeof useJarvisWindow> };

export default function JarvisDashboard({ blocked, onCode, fullscreen }: Props) {
  const { t, store } = useServices();
  const choose = useChoosePane();
  const region = useRef<HTMLElement>(null);
  const [phase, setPhase] = useState<Phase>('idle');
  const system = useSystem();
  const [task, setTask] = useState<{ pane?: string } | null>(null);
  const delegate = useCallback((pane?: string) => setTask({ pane }), []);
  const reading = useSyncExternalStore(subscribeReadAloud, () => isReadingAloudIn(briefingOwner), () => false);
  const otherSpeech = useSyncExternalStore(subscribeReadAloud, isReadingAloud, () => false) && !reading && phase !== 'speaking';
  const dictating = useSyncExternalStore(subscribeReadAloud, isDictating, () => false);
  const [speechError, setSpeechError] = useState(false);
  const [navigationFailed, setNavigationFailed] = useState(false);
  const { unread, panes, approvals } = useStoreSelector(state => {
    const shell = state.shell;
    return {
      unread: (shell?.botReportsUnread ?? 0) + (shell?.noticesUnread ?? 0) + (shell?.automationApprovals ?? 0),
      panes: shell?.panes,
      approvals: shell?.automationApprovals ?? 0,
    };
  }, shallowEqual);
  useEffect(() => { region.current?.focus({ preventScroll: true }); }, []);
  // Share one classification for the feed, headline and spoken briefing. The host refreshes
  // pane info at run boundaries, so timestamps don't need to subscribe to every text delta.
  const work = useMemo(() => workList(panes ?? [], store.getState().snapshot?.sessions ?? [], approvals), [panes, store, approvals]);
  const { working: running, attention: waiting } = work.counts;
  const openPane = useCallback((id: string) => {
    if (!store.getState().snapshot?.sessions.some(s => s.id === id)) {
      setNavigationFailed(true);
      return;
    }
    // Use the sidebar's immediate selection. A delayed session load must never close a later dashboard.
    if (onCode()) choose(id);
  }, [choose, store, onCode]);
  const notices = useCallback(() => { if (onCode()) openNotices(); }, [onCode]);
  const showBot = useCallback((id: string) => { if (onCode()) openBotHome(id); }, [onCode]);
  const expand = t(fullscreen.enabled ? 'jarvis.shrink' : 'jarvis.expand');
  useEffect(() => () => stopReadAloud(briefingOwner), []);
  const read = () => {
    if (reading || otherSpeech) return stopReadAloud();
    const text = briefing(t, new Date(), running, waiting, system.sample);
    setSpeechError(!speakAnswer(text, resolveVoiceLanguage(undefined, document.documentElement.lang), briefingOwner));
  };
  const caption = reading ? t('jarvis.briefing.speaking') : otherSpeech ? t('voice.readAloud.speaking') : phase !== 'idle' ? t('jarvis.phase.' + phase)
    : waiting ? t('jarvis.summary.waiting', { count: waiting })
    : running ? t('jarvis.summary.working', { count: running }) : t('jarvis.phase.idle');

  return <section ref={region} tabIndex={-1} className="jarvis" aria-label={t('jarvis.mode.assistant')} data-testid="jarvis-dashboard">
    <Banners />
    <header className="j-header">
      <div className="j-brand">
        <svg viewBox="0 0 32 32" width="30" height="30" fill="none" stroke="currentColor" aria-hidden="true">
          <circle cx="16" cy="16" r="14" strokeWidth="1.5" strokeDasharray="19 3" />
          <circle cx="16" cy="16" r="9.5" strokeWidth="2" strokeDasharray="12 3" transform="rotate(15 16 16)" />
          <path d="M16 10L18 14L22 16L18 18L16 22L14 18L10 16L14 14Z" fill="currentColor" stroke="none" />
        </svg>
        <strong>JARVIS</strong><BetaBadge /><span>Mighty Code</span>
      </div>
      <ModeSwitch jarvis />
      <div className="j-actions">
        <Clock />
        <button className="j-icon" type="button" aria-label={t('notice.title')} title={t('notice.title')} onClick={notices}>
          <Icon name="bell" size={18} />{unread > 0 && <span className="j-unread">{unread}</span>}
        </button>
        {fullscreen.supported && <button className="j-icon" type="button" title={expand} aria-label={expand} onClick={fullscreen.toggle}
          disabled={fullscreen.pending}><Icon name={fullscreen.enabled ? 'minimize-2' : 'maximize-2'} size={17} /></button>}
      </div>
    </header>
    {fullscreen.failed && <p role="alert" className="j-failure">{t('jarvis.fullscreen.error')}</p>}
    {navigationFailed && <button type="button" className="j-failure" onClick={() => setNavigationFailed(false)}>
      {t('jarvis.open.error')} <Icon name="x" />
    </button>}
    <div className="j-grid">
      <div className="j-left"><Instruments system={system} /><Schedule onBot={showBot} /></div>
      {!task ? <Questions blocked={blocked} sample={system.sample} running={running} waiting={waiting} delegate={delegate} /> :
      <div className="j-center">
        <button type="button" className="j-small-action j-return" disabled={dictating} data-testid="jarvis-questions"
          onClick={() => { stopReadAloud(briefingOwner); setTask(null); }}>
          <Icon name="message-square" />{t('jarvis.ask.back')}
        </button>
        <div className="j-stage"><Core phase={reading || otherSpeech ? 'speaking' : phase} /></div>
        <h1 role="status">{caption}</h1>
        {'speechSynthesis' in window && (
          <div className="j-brief">
            <button type="button" onClick={read} disabled={dictating || phase === 'listening'} aria-pressed={reading || otherSpeech}>
              <Icon name={reading || otherSpeech ? 'square' : 'play'} size={12} fill />
              {t(reading || otherSpeech ? 'voice.readAloud.stop' : 'jarvis.briefing.listen')}
            </button>
            {speechError && <span role="alert">{t('jarvis.briefing.error')}</span>}
          </div>
        )}
        <JarvisAssistant initialPane={task.pane} onOpenPane={openPane} onActivity={setPhase} onOpenCode={onCode} />
      </div>}
      <WorkPanel work={work} open={openPane} notices={notices} />
    </div>
  </section>;
}
