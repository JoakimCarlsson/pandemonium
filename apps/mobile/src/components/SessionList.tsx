import Ionicons from '@expo/vector-icons/Ionicons';
import { router, type Href } from 'expo-router';
import { useMemo, useState } from 'react';
import { Pressable, RefreshControl, SectionList, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ago, agentName, grouped, projectOf, type Group } from '../session/listing.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';
import type { SessionInfo } from '../wire/types.ts';
import { Button, ConnectionBar } from './controls.tsx';

/** One session of the list. */
function Row({
  info,
  now,
  under,
  selected,
  onOpen,
}: {
  info: SessionInfo;
  now: number;
  under: string;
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
            {under}
          </Text>
          <Text style={{ color: theme.muted, fontSize: 13 }}>{ago(info.updated, now)}</Text>
        </View>
      </View>
    </Pressable>
  );
}

/** The name of a group, with the button that starts a session in it. */
function Heading({ group, go }: { group: Group; go: (href: Href) => void }) {
  const theme = useTheme();
  const { title, start } = group;
  return (
    <View
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        minHeight: 48,
        marginTop: 6,
        paddingLeft: 20,
        paddingRight: 8,
      }}
    >
      <Text
        accessibilityRole="header"
        numberOfLines={1}
        style={{ flex: 1, color: theme.text, fontSize: 15, fontWeight: '700' }}
      >
        {title}
      </Text>
      {start === undefined ? null : (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={start === null ? 'New chat' : `New session in ${title}`}
          onPress={() => go({ pathname: '/new', params: start === null ? {} : { project: start } })}
          style={({ pressed }) => ({
            width: 48,
            height: 48,
            alignItems: 'center',
            justifyContent: 'center',
            opacity: pressed ? 0.5 : 1,
          })}
        >
          <Ionicons name="add" size={24} color={theme.text} />
        </Pressable>
      )}
    </View>
  );
}

/**
 * The projects of the server with their sessions, those waiting for the reader
 * first, under the name of its machine.
 *
 * @param props - The session shown beside the list, when one is, and what
 * leads to another screen.
 * @returns The list, filling the room it is given.
 */
export function SessionList({
  selected = null,
  go,
}: {
  selected?: number | null;
  go: (href: Href) => void;
}) {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const { server, workbench } = useServer();
  const sessions = useSnapshot((snapshot) => snapshot.sessions);
  const projects = useSnapshot((snapshot) => snapshot.projects);
  const [refreshing, setRefreshing] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const groups = useMemo(() => (sessions ? grouped(sessions, projects) : []), [sessions, projects]);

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
        renderItem={({ item, section }) => (
          <Row
            info={item}
            under={section.start === undefined ? projectOf(item) : agentName(item.agent)}
            now={Math.max(now, item.updated)}
            selected={item.session === selected}
            onOpen={() => go(`/session/${item.session}`)}
          />
        )}
        renderSectionHeader={({ section }) => <Heading group={section} go={go} />}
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
        ListFooterComponent={
          sessions ? (
            <View style={{ alignItems: 'flex-start', paddingHorizontal: 2, paddingTop: 12 }}>
              <Button label="Add a project" variant="quiet" onPress={() => go('/add')} />
            </View>
          ) : undefined
        }
      />
    </View>
  );
}
