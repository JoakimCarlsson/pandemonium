import { router, Stack, useLocalSearchParams } from 'expo-router';
import { useHeaderHeight } from 'expo-router/react-navigation';
import { useEffect, useMemo, useState, type ComponentProps } from 'react';
import { ActivityIndicator, KeyboardAvoidingView, ScrollView, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Chip, Composer, SendButton } from '../components/Composer.tsx';
import { Choices, ConnectionBar } from '../components/controls.tsx';
import { Sheet, type Row } from '../components/Sheet.tsx';
import { COLUMN } from '../layout.ts';
import { agentName, chosenSettings, loginOf } from '../session/agents.ts';
import { nameOf } from '../session/listing.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import { newPlace, usePictures } from '../session/usePictures.ts';
import { useTheme } from '../theme.ts';

/** The icons of the agents that have one of their own. */
const ICONS: Record<string, NonNullable<ComponentProps<typeof Chip>['icon']>> = {
  'claude-code': 'sparkles-outline',
  openrouter: 'globe-outline',
};

/** Where a session's agent works. */
interface Place {
  /** The branch its own worktree is made from, or `null` to work in the workspace's folder. */
  base: string | null;
  /** Whether it runs in the dev container. */
  container: boolean;
}

/** The form that starts a session in the workspace `project`, or a chat when there is none. */
function Form({ project }: { project: string | null }) {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const headerHeight = useHeaderHeight();
  const { workbench } = useServer();
  const connected = useSnapshot(({ connection }) => connection.state === 'ready');
  const agents = useSnapshot((snapshot) => snapshot.agents);
  const choices = useSnapshot((snapshot) => snapshot.choices);
  const accounts = useSnapshot((snapshot) => snapshot.accounts);
  const offers = useSnapshot((snapshot) => snapshot.offers);
  const usual = useSnapshot((snapshot) => snapshot.mode);
  const [picked, setPicked] = useState<string | null>(null);
  const [branches, setBranches] = useState<string[]>([]);
  const [containable, setContainable] = useState(false);
  const [place, setPlace] = useState<Place>({ base: null, container: false });
  const [placing, setPlacing] = useState(false);
  const [text, setText] = useState('');
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const pictures = usePictures(newPlace(project), setProblem);
  const agent = picked ?? agents[0] ?? '';
  const offered = offers[agent];
  const login = loginOf(agent, accounts);
  const settings = useMemo(
    () => chosenSettings(offered ?? [], agent, choices, usual),
    [offered, agent, choices, usual],
  );

  useEffect(() => {
    if (workbench && connected && agent && !offered) {
      workbench.discover(agent).catch((error: Error) => setProblem(error.message));
    }
  }, [workbench, connected, agent, login, offered]);

  useEffect(() => {
    if (!workbench || !connected || project === null) {
      return;
    }
    workbench.client.request({ request: 'branches', directory: project }).then(
      ({ names }) => setBranches(names),
      () => setBranches([]),
    );
    workbench.client.request({ request: 'dev_container', directory: project }).then(
      ({ configured }) => setContainable(configured),
      () => setContainable(false),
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
      const session = await workbench.start({
        project,
        agent,
        ...place,
        text: text.trim(),
        attachments: pictures.held.map(({ attachment }) => attachment),
      });
      router.replace(`/session/${session}`);
    } catch (error) {
      setProblem(error instanceof Error ? error.message : 'The session could not be started');
      setStarting(false);
    }
  };

  const [current] = branches;
  const where =
    place.base === null
      ? 'Local'
      : place.base === current
        ? 'Worktree'
        : `Worktree from ${place.base}`;
  const places: Row[] = [];
  if (current !== undefined) {
    places.push(
      {
        key: 'worktree',
        name: 'Worktree',
        description: 'A worktree of its own on a detached head',
        checked: place.base !== null,
        onPick: () => setPlace({ ...place, base: place.base ?? current }),
      },
      {
        key: 'local',
        name: 'Local',
        description: 'Work directly in the main checkout',
        checked: place.base === null,
        onPick: () => setPlace({ ...place, base: null }),
      },
    );
  }
  if (containable) {
    places.push({
      key: 'container',
      name: 'Dev container',
      description: 'Not a security boundary',
      checked: place.container,
      onPick: () => setPlace({ ...place, container: !place.container }),
    });
  }
  if (place.base !== null) {
    places.push(
      ...branches.map((branch) => ({
        key: `branch:${branch}`,
        name: branch,
        description: 'Branch from',
        checked: branch === place.base,
        onPick: () => {
          setPlace({ ...place, base: branch });
          setPlacing(false);
        },
      })),
    );
  }

  return (
    <KeyboardAvoidingView
      behavior="padding"
      keyboardVerticalOffset={headerHeight}
      style={{ flex: 1 }}
    >
      <Stack.Screen options={{ title: project === null ? 'New chat' : 'New session' }} />
      <ConnectionBar />
      <ScrollView
        keyboardShouldPersistTaps="handled"
        contentContainerStyle={{
          flexGrow: 1,
          justifyContent: 'center',
          width: '100%',
          maxWidth: COLUMN,
          alignSelf: 'center',
          padding: 16,
          paddingBottom: 16 + insets.bottom,
          gap: 20,
        }}
      >
        <Text
          accessibilityRole="header"
          style={{ color: theme.text, fontSize: 25, fontWeight: '600', textAlign: 'center' }}
        >
          {project === null
            ? 'What would you like to talk about?'
            : `What should we build in ${nameOf(project)}?`}
        </Text>
        <View style={{ alignItems: 'center' }}>
          <Choices
            label="Agent"
            options={agents.map((id) => ({
              value: id,
              label: agentName(id),
              icon: ICONS[id] ?? 'terminal-outline',
            }))}
            chosen={agent}
            onChoose={(id) => {
              setPicked(id);
              setProblem(null);
            }}
          />
        </View>
        <View style={{ gap: 4 }}>
          {places.length > 0 ? (
            <View style={{ flexDirection: 'row' }}>
              <Chip
                label="Run in"
                icon="git-branch-outline"
                words={place.container ? `${where} in a dev container` : where}
                onPress={() => setPlacing(true)}
              />
            </View>
          ) : null}
          <Composer
            value={text}
            onChange={setText}
            pictures={pictures}
            placeholder="Describe a task, ask a question, or type / for commands"
            agent={agent}
            settings={settings}
            login={login}
            session={null}
            onProblem={setProblem}
            lines={88}
          >
            {starting || (connected && agent && !offered && !problem) ? (
              <ActivityIndicator
                accessibilityLabel={starting ? 'Starting' : 'Reading what the agent offers'}
                color={theme.muted}
              />
            ) : null}
            <SendButton
              disabled={
                starting ||
                !connected ||
                !agent ||
                pictures.reading ||
                !(text.trim() || pictures.held.length > 0)
              }
              onPress={start}
            />
          </Composer>
        </View>
        {problem ? (
          <Text accessibilityLiveRegion="polite" style={{ color: theme.danger, fontSize: 14 }}>
            {problem}
          </Text>
        ) : null}
      </ScrollView>
      {placing ? <Sheet title="Run in" rows={places} onClose={() => setPlacing(false)} /> : null}
    </KeyboardAvoidingView>
  );
}

/**
 * The screen that starts a session in the workspace its address names, or a
 * chat when it names none.
 *
 * @returns The screen.
 */
export default function New() {
  const { project } = useLocalSearchParams<{ project?: string }>();
  return <Form key={project} project={project ?? null} />;
}
