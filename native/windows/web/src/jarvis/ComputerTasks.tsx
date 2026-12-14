import { useServices } from '../app/context';
import { applications, scenarios, type ComputerTask } from './computerTask';

interface Props {
  task?: ComputerTask;
  mac: boolean;
  available: boolean;
  disabled: boolean;
  invalid: boolean;
  choose(task?: ComputerTask): void;
}

export function ComputerTasks({ task, mac, available, disabled, invalid, choose }: Props) {
  const { t } = useServices();
  const scenario = task?.scenario;
  return <div className="j-computer">
    <div className="j-computer-actions" role="group" aria-label={t('jarvis.computer.title')}>
      {scenarios.map((kind) => <button key={kind} type="button" aria-pressed={scenario === kind}
        disabled={!available || disabled} data-testid={'jarvis-task-' + kind}
        onClick={() => choose(scenario === kind ? undefined : { scenario: kind, subject: '' })}>
        {t('jarvis.computer.' + kind)}
      </button>)}
    </div>
    {!available ? <span className="j-computer-note">{t('jarvis.computer.unavailable')}</span> :
      task && <>
        {task.scenario === 'app' ? <select className="j-computer-subject" value={task.subject}
          aria-label={t('jarvis.computer.target.app')} disabled={disabled}
          onChange={(e) => choose({ ...task, subject: e.currentTarget.value })}>
          <option value="">{t('jarvis.computer.target.app')}</option>
          {applications(mac).map((id) => <option key={id} value={id}>{t('jarvis.computer.app.' + id)}</option>)}
        </select> : <input key={task.scenario} className="j-computer-subject" type={task.scenario === 'web' ? 'url' : 'text'}
          autoComplete="off" spellCheck={false} placeholder={t('jarvis.computer.target.' + task.scenario)}
          aria-label={t('jarvis.computer.target.' + task.scenario)} maxLength={task.scenario === 'web' ? 2048 : 100}
          aria-invalid={invalid} value={task.subject} disabled={disabled}
          onChange={(e) => choose({ ...task, subject: e.currentTarget.value })} />}
        <span className="j-computer-note" data-warn={invalid} role="status">
          {t(invalid ? 'jarvis.computer.invalid.' + task.scenario : 'jarvis.computer.note.' + task.scenario)}
        </span>
      </>}
  </div>;
}
