import { router, Stack, useLocalSearchParams } from 'expo-router';
import { useHeaderHeight } from 'expo-router/react-navigation';
import { useEffect, useState } from 'react';
import { KeyboardAvoidingView, ScrollView, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Button, Choices, ConnectionBar, Field } from '../components/controls.tsx';
import { COLUMN } from '../layout.ts';
import { agentName, nameOf } from '../session/listing.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';

/** The agents offered while no session tells which ones the reader uses. */
const USUAL = ['claude-code', 'codex'];

/** The settings of an agent worth knowing before it is started. */
const TOLD = ['model', 'mode'];

/** Where a session's agent works: in the project's folder, or in a worktree of its own. */
type Place = 'folder' | 'worktree';

/** The form that starts a session in `project`, or a chat when there is none. */
function Form({ project }: { project: string | null }) {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const headerHeight = useHeaderHeight();
  const { workbench } = useServer();
  const connected = useSnapshot(({ connection }) => connection.state === 'ready');
  const used = useSnapshot(({ agents }) => agents);
  const choices = useSnapshot((snapshot) => snapshot.choices);
  const agents = used.length > 0 ? used : USUAL;
  const [picked, setPicked] = useState<string | null>(null);
  const [place, setPlace] = useState<Place>('folder');
  const [branch, setBranch] = useState<string | null>(null);
  const [text, setText] = useState('');
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const agent = picked ?? agents[0] ?? '';
  const told = choices
    .filter(([id, setting]) => id === agent && TOLD.includes(setting))
    .map(([, setting, value]) => `${setting} ${value}`)
    .join(', ');

  useEffect(() => {
    if (!workbench || !connected || project === null) {
      return;
    }
    workbench.client.request({ request: 'branches', directory: project }).then(
      ({ names }) => setBranch(names[0] ?? null),
      () => setBranch(null),
    );
  }, [workbench, connected, project]);

  /** Starts the session and shows it. */
  const start = async () => {
    if (!workbench) {
      return;
    }
    setStarting(true);
    setProblem(null);
    try {
      const base = place === 'worktree' ? branch : null;
      const session = await workbench.start({ project, agent, base, text: text.trim() });
      router.replace(`/session/${session}`);
    } catch (error) {
      setProblem(error instanceof Error ? error.message : 'The session could not be started');
      setStarting(false);
    }
  };

  return (
    <KeyboardAvoidingView
      behavior="padding"
      keyboardVerticalOffset={headerHeight}
      style={{ flex: 1 }}
    >
      <Stack.Screen
        options={{ title: project === null ? 'New chat' : `New session in ${nameOf(project)}` }}
      />
      <ConnectionBar />
      <ScrollView
        keyboardShouldPersistTaps="handled"
        contentContainerStyle={{
          width: '100%',
          maxWidth: COLUMN,
          alignSelf: 'center',
          padding: 20,
          paddingBottom: 20 + insets.bottom,
          gap: 20,
        }}
      >
        <Field
          accessibilityLabel="Prompt"
          placeholder="What should the agent do?"
          autoFocus
          multiline
          value={text}
          onChangeText={setText}
          style={{ minHeight: 120, maxHeight: 280, textAlignVertical: 'top' }}
        />
        <View style={{ gap: 8 }}>
          <Choices
            label="Agent"
            options={agents.map((id) => ({ value: id, label: agentName(id) }))}
            chosen={agent}
            onChoose={setPicked}
          />
          {told ? (
            <Text style={{ color: theme.muted, fontSize: 14 }}>
              As chosen on the computer: {told}
            </Text>
          ) : null}
        </View>
        {branch ? (
          <View style={{ gap: 8 }}>
            <Choices<Place>
              label="Works in"
              options={[
                { value: 'folder', label: 'Project folder' },
                { value: 'worktree', label: 'Own worktree' },
              ]}
              chosen={place}
              onChoose={setPlace}
            />
            <Text style={{ color: theme.muted, fontSize: 14 }}>
              {place === 'folder' ? `On ${branch}` : `A separate copy, made from ${branch}`}
            </Text>
          </View>
        ) : null}
        {problem ? (
          <Text accessibilityLiveRegion="polite" style={{ color: theme.danger, fontSize: 14 }}>
            {problem}
          </Text>
        ) : null}
        <Button
          label={starting ? 'Starting…' : 'Start'}
          variant="primary"
          disabled={starting || !connected || !text.trim()}
          onPress={start}
        />
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

/**
 * The screen that starts a session in the project its address names, or a chat
 * when it names none.
 *
 * @returns The screen.
 */
export default function New() {
  const { project } = useLocalSearchParams<{ project?: string }>();
  return <Form key={project} project={project ?? null} />;
}
