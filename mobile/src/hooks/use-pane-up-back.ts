import { useEffect } from 'react';
import { useNavigation } from 'expo-router';
import { CommonActions, useRoute, type ParamListBase } from 'expo-router/react-navigation';
import type { NativeStackNavigationProp } from 'expo-router/build/react-navigation/native-stack';
import { paneUpRoutes } from '@/lib/pane-back';

/**
 * MC-484: makes back from this pane go up to the agent list (`paneUpRoutes`). The screens in
 * between are dropped each time the pane has finished appearing (native-stack's
 * `transitionEnd`, which also fires when it appears without an animation), so nothing
 * below it moves while the push animates.
 */
export function usePaneUpBack(): void {
  const navigation = useNavigation<NativeStackNavigationProp<ParamListBase>>();
  const { key } = useRoute();

  useEffect(() => {
    const prune = () => {
      if (!navigation.isFocused()) return;
      const state = navigation.getState();
      const routes = paneUpRoutes(state.routes, key);
      if (!routes) return;
      navigation.dispatch({
        ...CommonActions.reset({ ...state, routes, index: routes.length - 1 }),
        target: state.key,
      });
    };
    return navigation.addListener('transitionEnd', (event) => {
      if (!event.data.closing) prune();
    });
  }, [key, navigation]);
}
