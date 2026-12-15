import { memo, useCallback, useEffect, useRef, useState } from 'react';
import { useServices } from '../app/context';
import {
  shouldShowMacPermissionBar,
  type ComputerUseActivity,
  type ComputerUsePermissions,
} from './computerUse';

/**
 * MC-170: Pane header status dot + 1-line live computer-use activity indicator.
 * Uses a circular status dot + text pill (never a colored left-border stripe).
 */
export const ComputerUseHeaderBadge = memo(function ComputerUseHeaderBadge({ activity }: { activity: ComputerUseActivity | null }) {
  const { t } = useServices();
  if (!activity) return null;
  const roleLabel = t(activity.role === 'screen' ? 'computerUse.role.screen' : 'computerUse.role.browser');
  const summary = activity.tool === 'mighty_computer' ? t('jarvis.computer.app')
    : activity.tool === 'mighty_web_test' ? t('computer.webTest.title')
    : activity.tool === 'mighty_browser_shared_tab' ? t('browserExtension.title')
    : activity.tool === 'mighty_browser_research' ? t('jarvis.computer.web') : activity.summary;
  const liveText = activity.waiting
    ? t('computerUse.pane.waitingLine', { role: roleLabel, summary })
    : t('computerUse.pane.activeLine', { role: roleLabel, summary });
  return (
    <span
      className={'computer-use-pill' + (activity.waiting ? ' is-waiting' : '')}
      role="status"
      aria-live="polite"
      data-testid="pane-computer-use"
      title={liveText}
    >
      <span className={'computer-use-dot' + (activity.waiting ? ' is-waiting' : '')} aria-hidden="true" />
      <span className="computer-use-text">{liveText}</span>
    </span>
  );
});

/**
 * MC-170: Non-intrusive macOS permission guidance strip shown only while screen-hand activity runs
 * and Accessibility or Screen Recording permission has not been granted yet.
 * Never opens macOS TCC prompts automatically; System Settings opens only on explicit user click.
 */
export const ComputerUsePermissionBar = memo(function ComputerUsePermissionBar({
  activity,
  remote,
  mirror,
}: {
  activity: ComputerUseActivity | null;
  remote: boolean;
  mirror: boolean;
}) {
  const { bridge, t } = useServices();
  const [perms, setPerms] = useState<ComputerUsePermissions | null>(null);
  const [checking, setChecking] = useState(false);
  const mountedRef = useRef(true);
  const requestSeqRef = useRef(0);

  const activeScreen = !remote && !mirror && activity?.role === 'screen';

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      requestSeqRef.current += 1;
    };
  }, []);

  const checkPermissions = useCallback(
    (fresh: boolean) => {
      const seq = ++requestSeqRef.current;
      setChecking(true);
      void bridge
        .call<ComputerUsePermissions>('computerUsePermissions', { fresh })
        .then(
          (result) => {
            if (mountedRef.current && seq === requestSeqRef.current && result) {
              setPerms(result);
            }
          },
          () => {},
        )
        .finally(() => {
          if (mountedRef.current && seq === requestSeqRef.current) {
            setChecking(false);
          }
        });
      return () => {
        if (seq === requestSeqRef.current) {
          requestSeqRef.current += 1;
        }
      };
    },
    [bridge],
  );

  useEffect(() => {
    if (!activeScreen) {
      setPerms(null);
      setChecking(false);
      return undefined;
    }
    return checkPermissions(false);
  }, [activeScreen, checkPermissions]);

  // Re-check passively when the user returns to the window from macOS System Settings.
  useEffect(() => {
    if (!activeScreen || !perms || !perms.applicable || perms.granted) return undefined;
    const onFocus = () => {
      checkPermissions(true);
    };
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [activeScreen, perms, checkPermissions]);

  if (!shouldShowMacPermissionBar(activity, perms, remote, mirror) || !perms) return null;

  const missingLabels: string[] = [];
  if (!perms.accessibility) missingLabels.push(t('computerUse.permission.accessibility'));
  if (!perms.screenRecording) missingLabels.push(t('computerUse.permission.screenRecording'));

  return (
    <div
      className="computer-use-perm-bar"
      role="status"
      aria-live="polite"
      aria-busy={checking || undefined}
      data-testid="pane-computer-use-permissions"
    >
      <span className="computer-use-dot is-waiting" aria-hidden="true" />
      <span className="computer-use-perm-message">
        {t('computerUse.pane.macPermissionsMissing', { permissions: missingLabels.join(', ') })}
      </span>
      <span className="computer-use-perm-actions">
        {!perms.accessibility && (
          <button
            type="button"
            className="computer-use-perm-button"
            onClick={() => void bridge.call('openComputerUseSettings', { target: 'accessibility' }).catch(() => {})}
          >
            {t('computerUse.button.openAccessibility')}
          </button>
        )}
        {!perms.screenRecording && (
          <button
            type="button"
            className="computer-use-perm-button"
            onClick={() => void bridge.call('openComputerUseSettings', { target: 'screenRecording' }).catch(() => {})}
          >
            {t('computerUse.button.openScreenRecording')}
          </button>
        )}
        <button
          type="button"
          className="computer-use-perm-button"
          disabled={checking}
          onClick={() => checkPermissions(true)}
        >
          {t('setup.button.recheck')}
        </button>
      </span>
    </div>
  );
});
