import { Redirect, router, Stack } from 'expo-router';
import { useMemo, useState } from 'react';
import { Pressable, RefreshControl, SectionList, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ConnectionBar, Empty } from '../components/controls.tsx';
import { ago, grouped, projectOf } from '../session/listing.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';
import type { SessionInfo } from '../wire/types.ts';

/** One session of the list. */
function Row({ info, now }: { info: SessionInfo; now: number }) {
  const theme = useTheme();
  const colour = { waiting: theme.warning, working: theme.success, idle: theme.subtle }[
    info.standing ?? 'idle'
  ];
  return (
    <Pressable
      accessibilityRole="button"
      onPress={() => router.push(`/session/${info.session}`)}
      style={({ pressed }) => ({
        flexDirection: 'row',
        alignItems: 'center',
        gap: 12,
        paddingHorizontal: 16,
        paddingVertical: 12,
        backgroundColor: pressed ? theme.surfaceActive : theme.background,
      })}
    >
      <View style={{ width: 8, height: 8, borderRadius: 4, backgroundColor: colour }} />
      <View style={{ flex: 1, gap: 2 }}>
        <Text numberOfLines={2} style={{ color: theme.text, fontSize: 16 }}>
          {info.title}
        </Text>
        <Text numberOfLines={1} style={{ color: theme.muted, fontSize: 13 }}>
          {projectOf(info)} · {info.agent}
        </Text>
      </View>
      <Text style={{ color: theme.subtle, fontSize: 13 }}>{ago(info.updated, now)}</Text>
    </Pressable>
  );
}

/**
 * The first screen: the sessions of the server, those waiting for the reader first.
 *
 * @returns The screen, or the one that asks for a server when none is set.
 */
export default function Sessions() {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const { server, workbench } = useServer();
  const sessions = useSnapshot((snapshot) => snapshot.sessions);
  const [refreshing, setRefreshing] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const groups = useMemo(() => grouped(sessions ?? []), [sessions]);

  if (server === undefined) {
    return null;
  }
  if (server === null) {
    return <Redirect href="/connect" />;
  }

  /** Asks for the sessions again. */
  const refresh = async () => {
    setRefreshing(true);
    await workbench?.refresh().catch(() => undefined);
    setNow(Date.now());
    setRefreshing(false);
  };

  return (
    <>
      <Stack.Screen
        options={{
          headerRight: () => (
            <Pressable
              accessibilityRole="button"
              hitSlop={12}
              onPress={() => router.push('/connect')}
            >
              <Text style={{ color: theme.muted, fontSize: 15 }}>Server</Text>
            </Pressable>
          ),
        }}
      />
      <ConnectionBar />
      <SectionList
        sections={groups}
        keyExtractor={(info) => `${info.session}`}
        renderItem={({ item }) => <Row info={item} now={Math.max(now, item.updated)} />}
        renderSectionHeader={({ section }) => (
          <Text
            accessibilityRole="header"
            style={{
              color: theme.muted,
              backgroundColor: theme.background,
              fontSize: 13,
              fontWeight: '600',
              paddingHorizontal: 16,
              paddingTop: 16,
              paddingBottom: 4,
            }}
          >
            {section.title}
          </Text>
        )}
        stickySectionHeadersEnabled={false}
        contentContainerStyle={{ flexGrow: 1, paddingBottom: insets.bottom }}
        refreshControl={
          <RefreshControl
            refreshing={refreshing}
            onRefresh={refresh}
            tintColor={theme.muted}
            colors={[theme.accent]}
          />
        }
        ListEmptyComponent={
          sessions ? <Empty text="No sessions yet. Start one on the desktop." /> : undefined
        }
      />
    </>
  );
}
