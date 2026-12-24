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

import { ConnectionBar, Field, RoundButton } from '../../components/controls.tsx';
import { ConversationRow, rowsOf } from '../../components/ConversationItem.tsx';
import { AskCard, InquiryCard, TrustCard } from '../../components/Questions.tsx';
import { COLUMN, useWide } from '../../layout.ts';
import { EMPTY } from '../../session/conversation.ts';
import { projectOf } from '../../session/listing.ts';
import { useServer, useSnapshot } from '../../session/ServerProvider.tsx';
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
  const info = useSnapshot(({ sessions }) => sessions?.find((held) => held.session === session));
  const conversation = useSnapshot(({ conversations }) => conversations[session]);
  const { items, working, asks, inquiries, trust, queued, container } = conversation ?? EMPTY;
  const rows = useMemo(() => rowsOf(items), [items]);
  const [away, setAway] = useState(false);
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    workbench?.open(session).catch(() => undefined);
  }, [workbench, session]);

  /** Sends `request` and says why when it fails; tells whether it went through. */
  const send = async (request: Request): Promise<boolean> => {
    setSending(true);
    setProblem(null);
    try {
      await workbench?.client.request(request);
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
    if (await send({ request: 'prompt', session, text, attachments: [] })) {
      setDraft((held) => (held.trim() === text ? '' : held));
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
                  {projectOf(info)}
                </Text>
              ) : null}
            </View>
          ),
          headerRight: () => (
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
        {queued.map(({ id, text }) => (
          <View key={id} style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            <Text numberOfLines={1} style={{ color: theme.muted, fontSize: 14, flex: 1 }}>
              Next: {text}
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
        <View
          style={{
            flexDirection: 'row',
            alignItems: 'flex-end',
            backgroundColor: theme.raised,
            borderRadius: 24,
            padding: 4,
          }}
        >
          <Field
            accessibilityLabel="Prompt"
            placeholder={working ? 'Write what comes next' : 'Write to the agent'}
            multiline
            value={draft}
            onChangeText={setDraft}
            style={{
              flex: 1,
              minHeight: 40,
              maxHeight: 140,
              paddingVertical: 9,
              backgroundColor: 'transparent',
            }}
          />
          {working && !draft.trim() ? (
            <RoundButton
              icon="stop"
              label="Stop"
              ink={theme.danger}
              fill={theme.surfaceActive}
              disabled={busy}
              onPress={() => send({ request: 'cancel', session })}
            />
          ) : (
            <RoundButton
              icon="arrow-up"
              label="Send"
              ink={theme.onAccent}
              fill={theme.accent}
              disabled={busy || !draft.trim()}
              onPress={prompt}
            />
          )}
        </View>
      </View>
    </KeyboardAvoidingView>
  );
}
