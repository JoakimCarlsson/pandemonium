import { router, Stack, useLocalSearchParams } from 'expo-router';
import { useHeaderHeight } from 'expo-router/react-navigation';
import { useEffect, useMemo, useState } from 'react';
import {
  ActivityIndicator,
  FlatList,
  KeyboardAvoidingView,
  Pressable,
  Text,
  View,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Composer, SendButton } from '../../components/Composer.tsx';
import { ConnectionBar, RoundButton } from '../../components/controls.tsx';
import { ConversationRow, rowsOf } from '../../components/ConversationItem.tsx';
import { AskCard, InquiryCard, TrustCard } from '../../components/Questions.tsx';
import { COLUMN, useWide } from '../../layout.ts';
import { agentName } from '../../session/agents.ts';
import { EMPTY } from '../../session/conversation.ts';
import { projectOf } from '../../session/listing.ts';
import { SENDING } from '../../session/pictures.ts';
import { useServer, useSession, useSnapshot } from '../../session/ServerProvider.tsx';
import { sessionPlace, usePictures } from '../../session/usePictures.ts';
import { useTheme } from '../../theme.ts';
import type { Request } from '../../wire/types.ts';

/** How far the reader has to scroll back for the conversation to stay put while more is written. */
const AWAY = 80;

/**
 * One session: its conversation, what it waits for, and the box to write to its agent in.
 *
 * @returns The screen.
 */
export default function SessionScreen() {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const headerHeight = useHeaderHeight();
  const session = Number(useLocalSearchParams<{ session: string }>().session);
  const { workbench } = useServer();
  const connected = useSnapshot(({ connection }) => connection.state === 'ready');
  const wide = useWide();
  const info = useSession(session);
  const archived = info?.closed ? info.directory : null;
  const conversation = useSnapshot(({ conversations }) => conversations[session]);
  const { items, settings, working, asks, inquiries, trust, queued, container, earlier } =
    conversation ?? EMPTY;
  const rows = useMemo(() => rowsOf(items), [items]);
  const [away, setAway] = useState(false);
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [gone, setGone] = useState<string | null>(null);
  const readOnly = archived !== null && gone === archived;
  const pictures = usePictures(sessionPlace(session), setProblem);

  useEffect(() => {
    workbench?.open(session).catch(() => undefined);
  }, [workbench, session]);

  useEffect(() => {
    if (!workbench || !connected || archived === null) {
      return;
    }
    let left = false;
    /** Notes whether the folder the session worked in is gone. */
    const note = (missing: boolean) => {
      if (!left) {
        setGone(missing ? archived : null);
      }
    };
    workbench.client.request({ request: 'folders', path: archived }).then(
      () => note(false),
      () => note(true),
    );
    return () => {
      left = true;
    };
  }, [workbench, connected, archived]);

  /** Sends `request` and says why when it fails, or when no answer comes within `patience` milliseconds; tells whether it went through. */
  const send = async (request: Request, patience?: number): Promise<boolean> => {
    setSending(true);
    setProblem(null);
    try {
      await workbench?.client.request(request, patience);
      return true;
    } catch (error) {
      setProblem(error instanceof Error ? error.message : 'The request failed');
      return false;
    } finally {
      setSending(false);
    }
  };

  /** Hands the agent what was written. */
  const prompt = async () => {
    const text = draft.trim();
    const { held } = pictures;
    const attachments = held.map(({ attachment }) => attachment);
    const patience = held.length > 0 ? SENDING : undefined;
    if (await send({ request: 'prompt', session, text, attachments }, patience)) {
      setDraft((now) => (now.trim() === text ? '' : now));
      pictures.remove(held);
    }
  };

  /** Sends the answer to the question under `ticket` and takes the question away. */
  const answer = async (ticket: number, request: Request) => {
    if (await send(request)) {
      workbench?.settle(session, ticket);
    }
  };

  const ask = asks[0];
  const inquiry = inquiries[0];
  const busy = sending || !connected;
  const written = !!draft.trim() || pictures.held.length > 0;
  return (
    <KeyboardAvoidingView
      behavior="padding"
      keyboardVerticalOffset={headerHeight}
      style={{ flex: 1 }}
    >
      <Stack.Screen
        options={{
          headerTitle: () => (
            <View style={{ flexShrink: 1, paddingRight: 12 }}>
              <Text
                accessibilityRole="header"
                numberOfLines={1}
                style={{ color: theme.text, fontSize: 17, fontWeight: '600' }}
              >
                {info?.title}
              </Text>
              {info ? (
                <Text numberOfLines={1} style={{ color: theme.muted, fontSize: 13 }}>
                  {[projectOf(info), info.branch, agentName(info.agent)]
                    .filter(Boolean)
                    .join(' · ')}
                </Text>
              ) : null}
            </View>
          ),
          headerRight: () =>
            readOnly ? null : (
              <Pressable
                accessibilityRole="button"
                hitSlop={12}
                onPress={() => router.push(`/changes/${session}`)}
              >
                <Text style={{ color: theme.muted, fontSize: 15 }}>Changes</Text>
              </Pressable>
            ),
        }}
      />
      {wide ? null : <ConnectionBar />}
      <FlatList
        inverted
        data={rows}
        keyExtractor={(row) => row.key}
        renderItem={({ item }) => <ConversationRow row={item} />}
        keyboardShouldPersistTaps="handled"
        onScroll={({ nativeEvent }) => setAway(nativeEvent.contentOffset.y > AWAY)}
        maintainVisibleContentPosition={away ? { minIndexForVisible: 0 } : undefined}
        style={{ flex: 1, minHeight: 80 }}
        contentContainerStyle={{
          width: '100%',
          maxWidth: COLUMN,
          alignSelf: 'center',
          paddingHorizontal: 20,
          paddingVertical: 16,
          gap: 14,
        }}
        onEndReached={() => workbench?.earlier(session).catch(() => undefined)}
        onEndReachedThreshold={1}
        ListFooterComponent={
          earlier ? (
            <ActivityIndicator accessibilityLabel="Loading earlier messages" color={theme.muted} />
          ) : undefined
        }
        ListEmptyComponent={
          conversation ? undefined : (
            <ActivityIndicator accessibilityLabel="Opening the session" color={theme.muted} />
          )
        }
        ListHeaderComponent={
          working && !ask && !inquiry ? (
            <View
              accessibilityLabel="The agent is working"
              style={{ flexDirection: 'row', gap: 8, alignItems: 'center' }}
            >
              <ActivityIndicator size="small" color={theme.muted} />
              <Text style={{ color: theme.muted, fontSize: 14 }}>{container ?? 'Working'}</Text>
            </View>
          ) : undefined
        }
      />
      {ask ? (
        <AskCard
          key={`ask-${ask.ticket}`}
          ask={ask}
          busy={busy}
          onChoose={(option) =>
            answer(ask.ticket, { request: 'choose', session, ticket: ask.ticket, option })
          }
        />
      ) : inquiry ? (
        <InquiryCard
          key={`inquiry-${inquiry.ticket}`}
          inquiry={inquiry}
          busy={busy}
          onAnswer={(replies) =>
            answer(inquiry.ticket, {
              request: 'answer',
              session,
              ticket: inquiry.ticket,
              replies,
            })
          }
        />
      ) : trust ? (
        <TrustCard
          key={`trust-${trust.ticket}`}
          request={trust}
          busy={busy}
          onDecide={(verdict) => send({ request: 'trust', session, ticket: trust.ticket, verdict })}
        />
      ) : null}
      <View
        style={{
          width: '100%',
          maxWidth: COLUMN,
          alignSelf: 'center',
          paddingHorizontal: 12,
          paddingTop: 8,
          paddingBottom: 12 + insets.bottom,
          gap: 8,
        }}
      >
        {problem ? (
          <Text accessibilityLiveRegion="polite" style={{ color: theme.danger, fontSize: 13 }}>
            {problem}
          </Text>
        ) : null}
        {queued.map(({ id, text, files }) => (
          <View key={id} style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            <Text numberOfLines={1} style={{ color: theme.muted, fontSize: 14, flex: 1 }}>
              Next: {text || files.join(', ')}
            </Text>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel="Remove the waiting prompt"
              hitSlop={12}
              disabled={busy}
              onPress={() => send({ request: 'remove_queued', session, queued: id })}
            >
              <Text style={{ color: theme.muted, fontSize: 14 }}>Remove</Text>
            </Pressable>
          </View>
        ))}
        {readOnly ? (
          <Text style={{ color: theme.muted, fontSize: 14, textAlign: 'center', padding: 8 }}>
            This session is archived and its folder was removed, so it can only be read.
          </Text>
        ) : (
          <Composer
            value={draft}
            onChange={setDraft}
            pictures={pictures}
            placeholder={
              archived !== null
                ? 'Write to open this archived session again'
                : working
                  ? 'Write what comes next'
                  : 'Reply to the agent, or type / for commands'
            }
            agent={info?.agent ?? ''}
            settings={settings}
            login={info?.login ?? null}
            session={session}
            onProblem={setProblem}
          >
            {working && !written ? (
              <RoundButton
                icon="stop"
                label="Stop"
                ink={theme.danger}
                fill={theme.surfaceActive}
                disabled={busy}
                onPress={() => send({ request: 'cancel', session })}
              />
            ) : (
              <SendButton disabled={busy || pictures.reading || !written} onPress={prompt} />
            )}
          </Composer>
        )}
      </View>
    </KeyboardAvoidingView>
  );
}
