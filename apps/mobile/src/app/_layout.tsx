import { Stack } from 'expo-router';
import { StatusBar } from 'expo-status-bar';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ServerProvider } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';

/**
 * The frame every screen is shown in.
 *
 * @returns The stack of screens with the server in reach.
 */
export default function Layout() {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  return (
    <ServerProvider>
      <StatusBar style="auto" />
      <Stack
        screenOptions={{
          headerStyle: { backgroundColor: theme.background },
          headerTintColor: theme.text,
          headerShadowVisible: false,
          headerBackButtonDisplayMode: 'minimal',
          contentStyle: {
            backgroundColor: theme.background,
            paddingLeft: insets.left,
            paddingRight: insets.right,
          },
        }}
      >
        <Stack.Screen name="index" options={{ title: 'Sessions' }} />
        <Stack.Screen name="connect" options={{ title: 'Server' }} />
        <Stack.Screen name="session/[session]" options={{ title: '' }} />
        <Stack.Screen name="changes/[session]" options={{ title: 'Changes' }} />
      </Stack>
    </ServerProvider>
  );
}
