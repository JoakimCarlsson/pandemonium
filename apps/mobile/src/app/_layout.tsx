import { router, Stack, usePathname, type Href } from 'expo-router';
import { StatusBar } from 'expo-status-bar';
import { View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { SessionList } from '../components/SessionList.tsx';
import { ShareSheet } from '../components/ShareSheet.tsx';
import { PANE, useWide } from '../layout.ts';
import { ServerProvider, useServer } from '../session/ServerProvider.tsx';
import { SharedProvider } from '../session/SharedProvider.tsx';
import { useTheme } from '../theme.ts';

/** Shows `href` in place of what is shown beside the list, so that going back always leads to the list. */
function show(href: Href) {
  if (router.canDismiss()) {
    router.dismissAll();
  }
  router.push(href);
}

/** The screens, with the sessions beside them where there is room. */
function Panes() {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const wide = useWide();
  const path = usePathname();
  const { server } = useServer();
  const open = /^\/(?:session|changes)\/(\d+)/.exec(path);
  const beside =
    wide && !!server && (open !== null || ['/', '/new', '/add', '/history'].includes(path));
  return (
    <View
      style={{
        flex: 1,
        flexDirection: 'row',
        backgroundColor: theme.background,
        paddingLeft: insets.left,
        paddingRight: insets.right,
      }}
    >
      {beside ? (
        <View
          style={{
            width: PANE,
            backgroundColor: theme.surface,
            borderRightWidth: 1,
            borderRightColor: theme.border,
          }}
        >
          <SessionList selected={open ? Number(open[1]) : null} go={show} />
        </View>
      ) : null}
      <View style={{ flex: 1 }}>
        <Stack
          screenOptions={{
            headerStyle: { backgroundColor: theme.background },
            headerTintColor: theme.text,
            headerTitleStyle: { fontSize: 17, fontWeight: '600' },
            headerShadowVisible: false,
            headerBackButtonDisplayMode: 'minimal',
            animation: beside ? 'none' : 'default',
            contentStyle: { backgroundColor: theme.background },
          }}
        >
          <Stack.Screen name="index" options={{ headerShown: false }} />
          <Stack.Screen name="connect" options={{ title: '' }} />
          <Stack.Screen name="scan" options={{ title: 'Scan code' }} />
          <Stack.Screen name="pair" options={{ title: '' }} />
          <Stack.Screen name="new" options={{ title: 'New session' }} />
          <Stack.Screen name="add" options={{ title: 'New workspace' }} />
          <Stack.Screen name="history" options={{ title: 'History' }} />
          <Stack.Screen
            name="session/[session]"
            options={{ title: '', headerBackVisible: !beside }}
          />
          <Stack.Screen name="changes/[session]" options={{ title: 'Changes' }} />
        </Stack>
      </View>
      {server ? (
        <ShareSheet
          go={(href) => {
            if (href !== path) {
              show(href);
            }
          }}
        />
      ) : null}
    </View>
  );
}

/**
 * The frame every screen is shown in.
 *
 * @returns The screens with the server in reach.
 */
export default function Layout() {
  return (
    <ServerProvider>
      <StatusBar style="auto" />
      <SharedProvider>
        <Panes />
      </SharedProvider>
    </ServerProvider>
  );
}
