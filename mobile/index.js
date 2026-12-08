// The JS entry. React Native's own error handler is kept first, then background push and
// notification handling is registered before the app mounts (docs/mobile-remote.md "푸시 알림").
import './src/lib/push/default-error-handler';
import './src/lib/push/background';
import { AppRegistry } from 'react-native';
import { LIVE_ACTION_TASK, runLiveCardAction } from './src/lib/push/live-actions';
import 'expo-router/entry';

// MC-285: a live progress card's buttons run this even when the app is closed.
AppRegistry.registerHeadlessTask(LIVE_ACTION_TASK, () => runLiveCardAction);
