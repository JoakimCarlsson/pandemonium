import { router } from 'expo-router';
import { useEffect, useMemo, useState } from 'react';
import { ActivityIndicator, Pressable, SectionList, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ConnectionBar, Field } from '../components/controls.tsx';
import { SessionMenu } from '../components/SessionMenu.tsx';
import { feelHold } from '../haptics.ts';
import { COLUMN } from '../layout.ts';
import { agentName } from '../session/agents.ts';
import { ago, byDay, projectOf } from '../session/listing.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';
import type { ChatHit, SessionInfo } from '../wire/types.ts';

/** How long the reader has to stop typing before the server is asked, in milliseconds. */
const PAUSE = 200;

/** What a search came to. */
interface Found {
  query: string;
  hits: ChatHit[];
  problem: string | null;
}

/** One session, with the words a search found in its conversation, if any. */
function Row({
  info,
  preview,
  now,
  onHold,
}: {
  info: SessionInfo;
  preview: string | undefined;
  now: number;
  onHold: () => void;
}) {
  const theme = useTheme();
  const about = [projectOf(info), agentName(info.agent), info.closed ? 'Archived' : null];
  return (
    <Pressable
      accessibilityRole="button"
      onPress={() => router.push(`/session/${info.session}`)}
      onLongPress={() => {
        feelHold();
        onHold();
      }}
      style={({ pressed }) => ({
        minHeight: 56,
        justifyContent: 'center',
        gap: 2,
        paddingHorizontal: 20,
        paddingVertical: 8,
        backgroundColor: pressed ? theme.surfaceActive : 'transparent',
      })}
    >
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 10 }}>
        <Text numberOfLines={1} style={{ flex: 1, color: theme.text, fontSize: 16 }}>
          {info.title}
        </Text>
        <Text style={{ color: theme.subtle, fontSize: 13 }}>
          {ago(info.updated, Math.max(now, info.updated))}
        </Text>
      </View>
      {preview ? (
        <Text numberOfLines={2} style={{ color: theme.muted, fontSize: 14 }}>
          {preview}
        </Text>
      ) : null}
      <Text numberOfLines={1} style={{ color: theme.subtle, fontSize: 13 }}>
        {about.filter(Boolean).join(' · ')}
      </Text>
    </Pressable>
  );
}

/**
 * Every session the computer keeps, archived ones included, the latest changed
 * first, and a search through their titles and conversations.
 *
 * @returns The screen.
 */
export default function History() {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const { workbench } = useServer();
  const connected = useSnapshot(({ connection }) => connection.state === 'ready');
  const sessions = useSnapshot((snapshot) => snapshot.sessions);
  const closed = useSnapshot((snapshot) => snapshot.closed);
  const [now] = useState(() => Date.now());
  const [typed, setTyped] = useState('');
  const [found, setFound] = useState<Found | null>(null);
  const [held, setHeld] = useState<SessionInfo | null>(null);
  const query = typed.trim();

  useEffect(() => {
    if (!workbench || !connected || !query) {
      return;
    }
    let left = false;
    /** Shows what came of the search, unless another one took its place. */
    const show = (hits: ChatHit[], problem: string | null) => {
      if (!left) {
        setFound({ query, hits, problem });
      }
    };
    const timer = setTimeout(() => {
      workbench.client.request({ request: 'search_chats', query }).then(
        ({ hits }) => show(hits, null),
        (error: Error) => show([], error.message),
      );
    }, PAUSE);
    return () => {
      left = true;
      clearTimeout(timer);
    };
  }, [workbench, connected, query]);

  const all = useMemo(() => [...(sessions ?? []), ...closed], [sessions, closed]);
  const previews = useMemo(
    () =>
      new Map(
        (query ? (found?.hits ?? []) : [])
          .filter(({ field }) => field !== 'title')
          .map(({ session, preview }) => [session, preview]),
      ),
    [query, found],
  );
  const sections = useMemo(() => {
    if (!query) {
      return byDay(all, now);
    }
    const known = new Map(all.map((info) => [info.session, info]));
    const data = (found?.hits ?? []).flatMap(({ session }) => known.get(session) ?? []);
    return data.length > 0 ? [{ title: '', data }] : [];
  }, [all, now, query, found]);

  const waiting = sessions === null || (query !== '' && found?.query !== query);
  const nothing = query
    ? (found?.problem ?? `No conversation holds “${query}”.`)
    : 'There are no sessions yet.';
  return (
    <View style={{ flex: 1, width: '100%', maxWidth: COLUMN, alignSelf: 'center' }}>
      <ConnectionBar />
      <View style={{ paddingHorizontal: 20, paddingVertical: 8 }}>
        <Field
          accessibilityLabel="Search history"
          placeholder="Search titles and conversations"
          value={typed}
          onChangeText={setTyped}
          autoCapitalize="none"
          autoCorrect={false}
          returnKeyType="search"
          clearButtonMode="while-editing"
        />
      </View>
      <SectionList
        sections={sections}
        extraData={previews}
        keyExtractor={(info) => `${info.session}`}
        renderItem={({ item }) => (
          <Row
            info={item}
            preview={previews.get(item.session)}
            now={now}
            onHold={() => setHeld(item)}
          />
        )}
        renderSectionHeader={({ section: { title } }) =>
          title ? (
            <Text
              accessibilityRole="header"
              style={{
                color: theme.subtle,
                fontSize: 13,
                paddingHorizontal: 20,
                paddingTop: 16,
                paddingBottom: 6,
              }}
            >
              {title}
            </Text>
          ) : null
        }
        ListEmptyComponent={
          waiting ? (
            <ActivityIndicator
              accessibilityLabel="Searching"
              color={theme.muted}
              style={{ padding: 24 }}
            />
          ) : (
            <Text
              accessibilityLiveRegion="polite"
              style={{ color: theme.muted, fontSize: 15, padding: 24, textAlign: 'center' }}
            >
              {nothing}
            </Text>
          )
        }
        stickySectionHeadersEnabled={false}
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="on-drag"
        style={{ flex: 1 }}
        contentContainerStyle={{ paddingBottom: insets.bottom + 8 }}
      />
      {held ? <SessionMenu info={held} selected={false} onClose={() => setHeld(null)} /> : null}
    </View>
  );
}
