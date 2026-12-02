import type { ColorValue } from 'react-native';
import Svg, { Path, Rect } from 'react-native-svg';

/**
 * The few line glyphs concept D draws: the tab marks (a bot's head for 봇), the composer's plus, send,
 * queue (lines with a plus) and stop, the next-action arrow, and the remote
 * screen's full-screen expand and collapse, the session view switch, the slashed bell of a
 * workspace whose notifications are off, and a popup's ✕, a picked row's check and a
 * settings row's chevron.
 * 24×24 strokes, round caps, coloured by the caller.
 * Decorative: whatever carries them holds the accessible label.
 */
export type IconName =
  | 'dashboard'
  | 'sessions'
  | 'alerts'
  | 'alertsOff'
  | 'hosts'
  | 'bots'
  | 'loops'
  | 'plus'
  | 'send'
  | 'queue'
  | 'stop'
  | 'arrow'
  | 'chevronDown'
  | 'chevronRight'
  | 'close'
  | 'check'
  | 'terminal'
  | 'log'
  | 'flow'
  | 'expand'
  | 'collapse'
  | 'branch'
  | 'mic';

export function Icon({
  name,
  color,
  size = 24,
  strokeWidth = 2,
}: {
  name: IconName;
  color: ColorValue;
  size?: number;
  strokeWidth?: number;
}) {
  const stroke = {
    fill: 'none',
    stroke: color,
    strokeLinecap: 'round' as const,
    strokeLinejoin: 'round' as const,
    strokeWidth,
  };
  return (
    <Svg
      accessibilityElementsHidden
      height={size}
      importantForAccessibility="no-hide-descendants"
      viewBox="0 0 24 24"
      width={size}
    >
      {name === 'dashboard' ? (
        <>
          <Rect {...stroke} height={9} rx={2} width={7} x={3} y={3} />
          <Rect {...stroke} height={5} rx={2} width={7} x={14} y={3} />
          <Rect {...stroke} height={9} rx={2} width={7} x={14} y={12} />
          <Rect {...stroke} height={5} rx={2} width={7} x={3} y={16} />
        </>
      ) : name === 'sessions' ? (
        <>
          <Rect {...stroke} height={14} rx={3} width={18} x={3} y={5} />
          <Path {...stroke} d="M7 10l3 2-3 2M12 15h5" />
        </>
      ) : name === 'alerts' ? (
        <Path {...stroke} d="M6 16V11a6 6 0 0 1 12 0v5l2 2H4zM10 21h4" />
      ) : name === 'alertsOff' ? (
        <Path {...stroke} d="M6 16V11a6 6 0 0 1 12 0v5l2 2H4zM10 21h4M3 3l18 18" />
      ) : name === 'hosts' ? (
        <>
          <Rect {...stroke} height={12} rx={2} width={18} x={3} y={6} />
          <Path {...stroke} d="M8 21h8M12 18v3" />
        </>
      ) : name === 'bots' ? (
        <>
          <Rect {...stroke} height={11} rx={3} width={16} x={4} y={8} />
          <Path {...stroke} d="M12 8V4.5M9 13h.01M15 13h.01M9.5 16.5h5M2 12.5v2M22 12.5v2" />
        </>
      ) : name === 'loops' ? (
        <>
          <Path {...stroke} d="M21 12a9 9 0 0 1-15.4 6.4L3 16" />
          <Path {...stroke} d="M3 12a9 9 0 0 1 15.4-6.4L21 8" />
          <Path {...stroke} d="M17 8h4V4M7 16H3v4" />
        </>
      ) : name === 'plus' ? (
        <Path {...stroke} d="M12 5v14M5 12h14" />
      ) : name === 'send' ? (
        <Path {...stroke} d="M12 19V5M6 11l6-6 6 6" />
      ) : name === 'queue' ? (
        <Path {...stroke} d="M6 3v7M2.5 6.5h7M13 6.5h8M3 13.5h18M3 19.5h13" />
      ) : name === 'stop' ? (
        <Rect fill={color} height={12} rx={2.5} width={12} x={6} y={6} />
      ) : name === 'arrow' ? (
        <Path {...stroke} d="M5 12h14M13 6l6 6-6 6" />
      ) : name === 'chevronDown' ? (
        <Path {...stroke} d="M6 9l6 6 6-6" />
      ) : name === 'chevronRight' ? (
        <Path {...stroke} d="M9 6l6 6-6 6" />
      ) : name === 'close' ? (
        <Path {...stroke} d="M6 6l12 12M18 6L6 18" />
      ) : name === 'check' ? (
        <Path {...stroke} d="M5 12l5 5L19 7" />
      ) : name === 'terminal' ? (
        <Path {...stroke} d="M5 7l5 5-5 5M12 18h7" />
      ) : name === 'log' ? (
        <>
          <Rect {...stroke} height={18} rx={2} width={14} x={5} y={3} />
          <Path {...stroke} d="M9 8h6M9 12h6M9 16h4" />
        </>
      ) : name === 'flow' ? (
        <>
          <Path {...stroke} d="M12 8v4M6 16v-4h12v4" />
          <Rect {...stroke} height={5} rx={1.5} width={6} x={9} y={3} />
          <Rect {...stroke} height={5} rx={1.5} width={6} x={3} y={16} />
          <Rect {...stroke} height={5} rx={1.5} width={6} x={15} y={16} />
        </>
      ) : name === 'expand' ? (
        <Path {...stroke} d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" />
      ) : name === 'collapse' ? (
        <Path {...stroke} d="M9 4v5H4M20 9h-5V4M15 20v-5h5M4 15h5v5" />
      ) : name === 'branch' ? (
        <Path
          {...stroke}
          d="M6 3v12M15 6a3 3 0 1 0 6 0a3 3 0 1 0-6 0M3 18a3 3 0 1 0 6 0a3 3 0 1 0-6 0M18 9a9 9 0 0 1-9 9"
        />
      ) : name === 'mic' ? (
        <>
          <Rect {...stroke} height={11} rx={3} width={6} x={9} y={2.5} />
          <Path {...stroke} d="M5.5 10.5a6.5 6.5 0 0 0 13 0M12 17v4M8.5 21h7" />
        </>
      ) : (
        <>
          <Path {...stroke} d="M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z" />
          <Path {...stroke} d="M3 12h18M12 3c2.5 2.7 3.6 5.7 3.6 9s-1.1 6.3-3.6 9c-2.5-2.7-3.6-5.7-3.6-9s1.1-6.3 3.6-9z" />
        </>
      )}
    </Svg>
  );
}
