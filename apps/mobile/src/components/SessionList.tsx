import Ionicons from '@expo/vector-icons/Ionicons';
import { router, type Href } from 'expo-router';
import { useMemo, useState, type ComponentProps } from 'react';
import {
  ActivityIndicator,
  Pressable,
  RefreshControl,
  SectionList,
  Text,
  View,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ago, grouped, type Group } from '../session/listing.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import { squareColour, useTheme } from '../theme.ts';
import type { SessionInfo, Standing } from '../wire/types.ts';
import { ConnectionBar } from './controls.tsx';

/** The least height of a row, in points. */
const ROW = 48;

/** The sign of how a session stands. */
function StandingSign({ standing }: { standing: Standing }) {
  const theme = useTheme();
  return (
    <View style={{ width: 20, alignItems: 'center' }}>
      {standing === 'working' ? (
        <ActivityIndicator accessibilityLabel="Working" size={14} color={theme.muted} />
      ) : standing === 'waiting' ? (
        <Ionicons
          accessibilityLabel="Needs input"
          name="chatbubble-outline"
          size={16}
          color={theme.warning}
        />
      ) : (
        <View
          accessibilityLabel="Idle"
          style={{
            width: 8,
            height: 8,
            borderRadius: 4,
            borderWidth: 1,
            borderColor: theme.subtle,
          }}
        />
      )}
    </View>
  );
}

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
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ selected }}
      onPress={onOpen}
      style={({ pressed }) => ({
        flexDirection: 'row',
        alignItems: 'center',
        gap: 10,
        minHeight: ROW,
        marginHorizontal: 8,
        paddingHorizontal: 10,
        borderRadius: 10,
        backgroundColor: selected || pressed ? theme.surfaceActive : 'transparent',
      })}
    >
      <StandingSign standing={info.standing ?? 'idle'} />
      <Text numberOfLines={1} style={{ flex: 1, color: theme.text, fontSize: 16 }}>
        {info.title}
      </Text>
      <Text style={{ color: theme.subtle, fontSize: 13 }}>{ago(info.updated, now)}</Text>
    </Pressable>
  );
}

/** A way to start something: a glyph and a label. */
function Entry({
  icon,
  label,
  hint = label,
  onPress,
}: {
  icon: ComponentProps<typeof Ionicons>['name'];
  label: string;
  hint?: string;
  onPress: () => void;
}) {
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={hint}
      onPress={onPress}
      style={({ pressed }) => ({
        flexDirection: 'row',
        alignItems: 'center',
        gap: 10,
        minHeight: ROW,
        marginHorizontal: 8,
        paddingHorizontal: 10,
        borderRadius: 10,
        backgroundColor: pressed ? theme.surfaceActive : 'transparent',
      })}
    >
      <View style={{ width: 20, alignItems: 'center' }}>
        <Ionicons name={icon} size={19} color={theme.muted} />
      </View>
      <Text style={{ color: theme.muted, fontSize: 16 }}>{label}</Text>
    </Pressable>
  );
}

/** The quiet words over a part of the list. */
function Heading({ words }: { words: string }) {
  const theme = useTheme();
  return (
    <Text
      accessibilityRole="header"
      style={{
        color: theme.subtle,
        fontSize: 13,
        paddingHorizontal: 18,
        paddingTop: 16,
        paddingBottom: 6,
      }}
    >
      {words}
    </Text>
  );
}

/** The name of a workspace beside its square, which has the colour it has on the desktop. */
function Workspace({ name, path }: { name: string; path: string }) {
  const theme = useTheme();
  return (
    <View
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        gap: 10,
        minHeight: ROW,
        paddingHorizontal: 18,
      }}
    >
      <View
        style={{
          width: 22,
          height: 22,
          borderRadius: 6,
          alignItems: 'center',
          justifyContent: 'center',
          backgroundColor: squareColour(path),
        }}
      >
        <Text style={{ color: '#ffffff', fontSize: 13, fontWeight: '600' }}>
          {name.charAt(0).toUpperCase()}
        </Text>
      </View>
      <Text
        accessibilityRole="header"
        numberOfLines={1}
        style={{ flex: 1, color: theme.text, fontSize: 16, fontWeight: '500' }}
      >
        {name}
      </Text>
    </View>
  );
}

/**
 * The ways to start work, the chats and the workspaces with their sessions,
 * under the name of the server's machine.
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
  const first = groups.find(({ project }) => project !== null);

  /** Asks for the sessions again. */
  const refresh = async () => {
    setRefreshing(true);
    await workbench?.refresh().catch(() => undefined);
    setNow(Date.now());
    setRefreshing(false);
  };

  /** What stands over the sessions of `group`. */
  const over = (group: Group) =>
    group.project === null ? (
      <Heading words={group.title} />
    ) : (
      <View>
        {group === first ? <Heading words="Workspaces" /> : null}
        <Workspace name={group.title} path={group.project} />
      </View>
    );

  /** What stands under the sessions of `group`. */
  const under = ({ project, title }: Group) =>
    project === null ? null : (
      <View style={{ paddingBottom: 10 }}>
        <Entry
          icon="add"
          label="New session"
          hint={`New session in ${title}`}
          onPress={() => go({ pathname: '/new', params: { project } })}
        />
      </View>
    );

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
            onOpen={() => go(`/session/${item.session}`)}
          />
        )}
        ListHeaderComponent={
          <View>
            <Entry icon="chatbubble-outline" label="New chat" onPress={() => go('/new')} />
            <Entry icon="add" label="New workspace" onPress={() => go('/add')} />
          </View>
        }
        renderSectionHeader={({ section }) => over(section)}
        renderSectionFooter={({ section }) => under(section)}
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
      />
    </View>
  );
}
