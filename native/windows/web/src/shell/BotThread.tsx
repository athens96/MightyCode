import { useEffect, useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';

interface Thread {
  members: string[];
  messages: { handle?: string; text: string }[];
  status: 'running' | 'paused' | 'done' | 'stopped';
  next?: string;
  error?: string;
}

export function BotThread({ pane, handle }: { pane: string; handle: string }) {
  const { bridge, t } = useServices();
  const bots = useStoreSelector(state => state.shell?.bots);
  const [members, setMembers] = useState([handle]);
  // undefined needs the initial read; null is a loaded pane without a thread.
  const [room, setRoom] = useState<Thread | null>();
  const [task, setTask] = useState('');
  const [busy, setBusy] = useState(true);
  const [failed, setFailed] = useState(false);
  const initial = room === undefined;
  const running = room?.status === 'running';
  useEffect(() => {
    if (!initial && !running) return;
    let cancelled = false;
    let timer: number | undefined;
    async function refresh() {
      try {
        const result = await bridge.call<Thread | null>('botThread', { paneId: pane });
        if (cancelled) return;
        setRoom(result);
        if (result) setMembers(result.members);
        if (running && result?.status === 'running') timer = window.setTimeout(refresh, 1500);
      } catch {
        if (!cancelled) setFailed(true);
      } finally {
        if (!cancelled) setBusy(false);
      }
    }
    if (initial) void refresh();
    else timer = window.setTimeout(refresh, 1500);
    return () => { cancelled = true; window.clearTimeout(timer); };
  }, [bridge, pane, initial, running]);

  async function send(action: 'start' | 'reset') {
    setBusy(true);
    setFailed(false);
    try {
      const result = await bridge.call<Thread | null>('botThread', { paneId: pane, action, members, task });
      setRoom(result);
      setTask('');
      if (!result) setMembers([handle]);
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  }
  return <details className="report-card bot-thread">
    <summary>{t('botThread.title')} {running && '…'}</summary>
    <p className="bot-home-line">{t('botThread.help')}</p>
    <div className="report-actions">
      {room ? members.map(name => '@' + name).join(' · ') : bots?.map(bot =>
        <label key={bot.id} className="bot-home-switch">
          <input type="checkbox" checked={members.includes(bot.handle)}
            disabled={busy || bot.id === pane || (!members.includes(bot.handle) && (members.length >= 4 || bot.asleep))}
            onChange={e => setMembers(e.target.checked ? [...members, bot.handle] : members.filter(n => n !== bot.handle))} />
          @{bot.handle}
        </label>)}
    </div>
    {room?.messages.map((message, i) => <p key={i} className="bot-home-line">
      <b>{message.handle ? '@' + message.handle : t('botThread.you')}</b><br />{message.text}
    </p>)}
    <div role="status" className="bot-home-line">
      {failed ? t('botThread.unavailable') : room?.error || (room && t('botThread.' + room.status))}
      {room?.next && ' @' + room.next}
    </div>
    <textarea maxLength={4000} rows={3} placeholder={t('botThread.task')} aria-label={t('botThread.task')}
      value={task} onChange={event => setTask(event.target.value)} />
    <div className="report-actions">
      <button className="btn primary" disabled={busy || running || !task.trim() || members.length < 2}
        onClick={() => void send('start')}>{t('botThread.send')}</button>
      {room && !running && <button className="btn" disabled={busy} onClick={() => void send('reset')}>{t('botThread.reset')}</button>}
    </div>
  </details>;
}
