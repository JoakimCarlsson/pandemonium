import { useState, type ReactNode } from 'react';
import { Pressable, ScrollView, Text, useWindowDimensions, View } from 'react-native';

import { feelTap } from '../haptics.ts';
import { COLUMN } from '../layout.ts';
import { MONO, useTheme } from '../theme.ts';
import type { Inquiry, Permission, Reply, TrustRequest, Verdict } from '../wire/types.ts';
import { Button, Field } from './controls.tsx';
import { Markdown } from './Markdown.tsx';

/** A card above the prompt box that something waits in. What it says and its actions scroll when there is no room for them. */
function Card({
  title,
  children,
  actions,
}: {
  title: string;
  children?: ReactNode;
  actions: ReactNode;
}) {
  const theme = useTheme();
  const { height } = useWindowDimensions();
  return (
    <View
      accessibilityLiveRegion="polite"
      style={{
        width: '100%',
        maxWidth: COLUMN - 24,
        alignSelf: 'center',
        flexShrink: 1,
      }}
    >
      <View
        style={{
          marginHorizontal: 12,
          borderRadius: 16,
          borderWidth: 1,
          borderColor: theme.warning,
          backgroundColor: theme.surface,
          padding: 16,
          gap: 12,
          flexShrink: 1,
        }}
      >
        <Text style={{ color: theme.text, fontSize: 16, fontWeight: '600' }}>{title}</Text>
        {children ? (
          <ScrollView
            keyboardShouldPersistTaps="handled"
            style={{ maxHeight: height * 0.35, flexGrow: 0, flexShrink: 1 }}
            contentContainerStyle={{ gap: 12 }}
          >
            {children}
          </ScrollView>
        ) : null}
        <ScrollView
          keyboardShouldPersistTaps="handled"
          style={{ flexGrow: 0, flexShrink: 1, minHeight: 44 }}
        >
          {actions}
        </ScrollView>
      </View>
    </View>
  );
}

/** How the button of each verdict looks. */
const VARIANTS = { Allow: 'primary', Always: 'plain', Reject: 'danger' } as const;

/**
 * Something the agent asks leave for: a command, an edit or a plan.
 *
 * @param props - The question, whether an answer is on its way, and what to do with the choice made.
 * @returns The card.
 */
export function AskCard({
  ask,
  busy,
  onChoose,
}: {
  ask: Permission;
  busy: boolean;
  onChoose: (option: string) => void;
}) {
  const theme = useTheme();
  return (
    <Card
      title={ask.command && ask.title.includes(ask.command) ? 'Run this command?' : ask.title}
      actions={
        <View style={{ gap: 8 }}>
          {ask.choices.map((choice) => (
            <Button
              key={choice.id}
              label={choice.name}
              variant={VARIANTS[choice.verdict]}
              disabled={busy}
              onPress={() => onChoose(choice.id)}
            />
          ))}
        </View>
      }
    >
      {ask.plan ? <Markdown text={ask.plan} /> : null}
      {ask.command ? (
        <Text selectable style={{ color: theme.text, fontFamily: MONO, fontSize: 13 }}>
          {ask.command}
        </Text>
      ) : null}
    </Card>
  );
}

/** A reply that answers nothing. */
const SKIPPED: Reply = { picks: [], other: '' };

/**
 * A form of questions, shown one at a time.
 *
 * @param props - The form, whether an answer is on its way, and what to do with the replies.
 * @returns The card.
 */
export function InquiryCard({
  inquiry,
  busy,
  onAnswer,
}: {
  inquiry: Inquiry;
  busy: boolean;
  onAnswer: (replies: Reply[]) => void;
}) {
  const theme = useTheme();
  const { questions } = inquiry;
  const [at, setAt] = useState(0);
  const [replies, setReplies] = useState<Reply[]>(() => questions.map(() => SKIPPED));
  const question = questions[at];
  const reply = replies[at] ?? SKIPPED;
  const last = at === questions.length - 1;

  /** Changes the reply to the question shown. */
  const change = (changed: Partial<Reply>) =>
    setReplies(replies.map((held, index) => (index === at ? { ...held, ...changed } : held)));

  /** Picks the alternative `label`, or lets go of it when it is picked. */
  const pick = (label: string) => {
    const others = question?.multiple ? reply.picks.filter((held) => held !== label) : [];
    change({ picks: reply.picks.includes(label) ? others : [...others, label] });
  };

  const answered = reply.picks.length > 0 || reply.other.trim() !== '';
  return (
    <Card
      title={question?.text ?? 'The agent asks something'}
      actions={
        <View style={{ flexDirection: 'row', gap: 8, justifyContent: 'flex-end' }}>
          {at > 0 ? <Button label="Back" disabled={busy} onPress={() => setAt(at - 1)} /> : null}
          <Button
            label={last ? (answered ? 'Answer' : 'Skip') : answered ? 'Next' : 'Skip'}
            variant={answered ? 'primary' : 'plain'}
            disabled={busy}
            onPress={() => (last ? onAnswer(replies) : setAt(at + 1))}
          />
        </View>
      }
    >
      {questions.length > 1 ? (
        <Text style={{ color: theme.muted, fontSize: 13 }}>
          Question {at + 1} of {questions.length}
        </Text>
      ) : null}
      {question?.alternatives.map(({ label, description }) => {
        const picked = reply.picks.includes(label);
        return (
          <Pressable
            key={label}
            accessibilityRole={question.multiple ? 'checkbox' : 'radio'}
            accessibilityState={{ checked: picked }}
            onPress={() => {
              feelTap();
              pick(label);
            }}
            style={{
              borderRadius: 12,
              borderWidth: 1,
              borderColor: picked ? theme.accent : 'transparent',
              backgroundColor: picked ? theme.surfaceActive : theme.raised,
              padding: 12,
              gap: 2,
            }}
          >
            <Text style={{ color: theme.text, fontSize: 15, fontWeight: '600' }}>{label}</Text>
            {description ? (
              <Text style={{ color: theme.muted, fontSize: 13 }}>{description}</Text>
            ) : null}
          </Pressable>
        );
      })}
      <Field
        key={at}
        accessibilityLabel="Another answer"
        placeholder="Another answer"
        value={reply.other}
        onChangeText={(other) => change({ other })}
      />
    </Card>
  );
}

/**
 * Asks whether the agent may use what the project folder brings.
 *
 * @param props - The request, whether an answer is on its way, and what to do with the verdict.
 * @returns The card.
 */
export function TrustCard({
  request,
  busy,
  onDecide,
}: {
  request: TrustRequest;
  busy: boolean;
  onDecide: (verdict: Verdict) => void;
}) {
  const theme = useTheme();
  return (
    <Card
      title={
        request.standing === 'Changed'
          ? 'The hooks of this project changed. Trust them?'
          : 'Trust what this project brings?'
      }
      actions={
        <View style={{ gap: 8 }}>
          <Button
            label="Trust the project"
            variant="primary"
            disabled={busy}
            onPress={() => onDecide('Always')}
          />
          <Button label="Only this session" disabled={busy} onPress={() => onDecide('Allow')} />
          <Button
            label="Do not trust"
            variant="danger"
            disabled={busy}
            onPress={() => onDecide('Reject')}
          />
        </View>
      }
    >
      <Text style={{ color: theme.muted, fontSize: 13 }}>{request.root}</Text>
      {request.skipped.map(({ kind, name, path }) => (
        <Text key={`${kind} ${name} ${path}`} style={{ color: theme.text, fontSize: 14 }}>
          {kind}: {name}
        </Text>
      ))}
    </Card>
  );
}
