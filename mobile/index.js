// The JS entry. React Native's own error handler is kept first, then background push and
// notification handling is registered before the app mounts (docs/mobile-remote.md "푸시 알림").
import './src/lib/push/default-error-handler';
import './src/lib/push/background';
import { AppRegistry } from 'react-native';
import { LIVE_ACTION_TASK, listenForLiveCardActions, runLiveCardAction } from './src/lib/push/live-actions';
import { WIDGET_REFRESH_TASK, runWidgetRefresh } from './src/lib/glance/refresh';
import 'expo-router/entry';

// MC-285: a live progress card's buttons run this even when the app is closed.
AppRegistry.registerHeadlessTask(LIVE_ACTION_TASK, () => runLiveCardAction);
// MC-475: the home widget's ↻ button asks the computers once and redraws the widget, even when the app is closed.
AppRegistry.registerHeadlessTask(WIDGET_REFRESH_TASK, () => runWidgetRefresh);
// MC-307: the iPhone's Live Activity buttons (iOS 17+) run in the app, woken in the background when it is closed.
listenForLiveCardActions();
