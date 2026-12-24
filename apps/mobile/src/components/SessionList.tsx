import Ionicons from '@expo/vector-icons/Ionicons';
import { router } from 'expo-router';
import { useMemo, useState } from 'react';
import { Pressable, RefreshControl, SectionList, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ago, grouped, projectOf } from '../session/listing.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';
import type { SessionInfo } from '../wire/types.ts';
import { ConnectionBar, Empty } from './controls.tsx';

/** One session of the list. */
function Row({
  info,
  now,
  selected,
  onOpen,
}: {
  info: SessionInfo;
  now: number;
  selected: boolean;
  onOpen: () => void;
}) {
  const theme = useTheme();
  const standing = info.standing ?? 'idle';
  const colour = { waiting: theme.warning, working: theme.success, idle: 'transparent' }[standing];
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ selected }}
      onPress={onOpen}
      style={({ pressed }) => ({
        flexDirection: 'row',
        gap: 7,
        marginHorizontal: 6,
        paddingLeft: 3,
        paddingRight: 14,
        paddingVertical: 12,
        borderRadius: 10,
        backgroundColor: selected || pressed ? theme.surfaceActive : 'transparent',
      })}
    >
      <View style={{ width: 4, borderRadius: 2, backgroundColor: colour }} />
      <View style={{ flex: 1, gap: 3 }}>
        <Text
          numberOfLines={2}
          style={{
            color: theme.text,
            fontSize: 16,
            lineHeight: 21,
            fontWeight: standing === 'idle' ? '400' : '600',
          }}
        >
          {info.title}
        </Text>
        <View style={{ flexDirection: 'row', gap: 12 }}>
          <Text numberOfLines={1} style={{ flex: 1, color: theme.muted, fontSize: 13 }}>
            {projectOf(info)}
          </Text>
          <Text style={{ color: theme.muted, fontSize: 13 }}>{ago(info.updated, now)}</Text>
        </View>
      </View>
    </Pressable>
  );
}

/**
 * The sessions of the server, those waiting for the reader first, under the
 * name of its machine.
 *
 * @param props - The session shown beside the list, when one is, and what
 * opening one does.
 * @returns The list, filling the room it is given.
 */
export function SessionList({
  selected = null,
  onOpen,
}: {
  selected?: number | null;
  onOpen: (session: number) => void;
}) {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const { server, workbench } = useServer();
  const sessions = useSnapshot((snapshot) => snapshot.sessions);
  const [refreshing, setRefreshing] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const groups = useMemo(() => grouped(sessions ?? []), [sessions]);

  /** Asks for the sessions again. */
  const refresh = async () => {
    setRefreshing(true);
    await workbench?.refresh().catch(() => undefined);
    setNow(Date.now());
    setRefreshing(false);
  };

  return (
    <View style={{ flex: 1, paddingTop: insets.top }}>
      <View
        style={{
          flexDirection: 'row',
          alignItems: 'center',
          paddingLeft: 20,
          paddingRight: 8,
          paddingVertical: 8,
        }}
      >
        <Text
          accessibilityRole="header"
          numberOfLines={1}
          style={{ flex: 1, color: theme.text, fontSize: 21, fontWeight: '700' }}
        >
          {server?.name}
        </Text>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Computer"
          onPress={() => router.push('/connect')}
          style={{ width: 48, height: 48, alignItems: 'center', justifyContent: 'center' }}
        >
          <Ionicons name="settings-outline" size={22} color={theme.muted} />
        </Pressable>
      </View>
      <ConnectionBar />
      <SectionList
        sections={groups}
        extraData={selected}
        keyExtractor={(info) => `${info.session}`}
        renderItem={({ item }) => (
          <Row
            info={item}
            now={Math.max(now, item.updated)}
            selected={item.session === selected}
            onOpen={() => onOpen(item.session)}
          />
        )}
        renderSectionHeader={({ section }) => (
          <Text
            accessibilityRole="header"
            style={{
              color: theme.muted,
              fontSize: 13,
              fontWeight: '600',
              paddingHorizontal: 20,
              paddingTop: 18,
              paddingBottom: 6,
            }}
          >
            {section.title}
          </Text>
        )}
        stickySectionHeadersEnabled={false}
        contentContainerStyle={{ flexGrow: 1, paddingBottom: insets.bottom + 8 }}
        refreshControl={
          <RefreshControl
            refreshing={refreshing}
            onRefresh={refresh}
            tintColor={theme.muted}
            colors={[theme.accent]}
          />
        }
        ListEmptyComponent={
          sessions ? (
            <Empty text="No sessions yet. Start one on your computer and it shows up here." />
          ) : undefined
        }
      />
    </View>
  );
}
