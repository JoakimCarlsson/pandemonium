import { useLocalSearchParams } from 'expo-router';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { FlatList, Pressable, RefreshControl, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ConnectionBar, Empty } from '../../components/controls.tsx';
import { useServer, useSnapshot } from '../../session/ServerProvider.tsx';
import { MONO, useTheme } from '../../theme.ts';
import type { Change, Responses } from '../../wire/types.ts';

/** One row of the screen: a commit, a file, or a line of an unfolded file's diff. */
type Row =
  | { key: string; kind: 'commit'; text: string }
  | { key: string; kind: 'file'; change: Change; open: boolean }
  | { key: string; kind: 'line'; text: string };

/** The rows of `found`, with the lines of the files unfolded in `diffs`. */
function rowsOf(found: Responses['inspected'], diffs: Record<string, string>): Row[] {
  const commits = (found.commits ?? []).map((text, index): Row => ({
    key: `commit ${index}`,
    kind: 'commit',
    text,
  }));
  const files = found.changes.flatMap((change): Row[] => {
    const diff = diffs[change.path];
    const file: Row = {
      key: `file ${change.path}`,
      kind: 'file',
      change,
      open: diff !== undefined,
    };
    const lines = diff === undefined ? [] : diff.replace(/\n$/, '').split('\n');
    return [
      file,
      ...lines.map((text, index): Row => ({
        key: `line ${change.path} ${index}`,
        kind: 'line',
        text,
      })),
    ];
  });
  return [...files, ...commits];
}

/**
 * What a session's agent changed: the files that differ from the last commit,
 * each unfolding to its diff, and the commits its branch has made.
 *
 * @returns The screen.
 */
export default function Changes() {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const session = Number(useLocalSearchParams<{ session: string }>().session);
  const { workbench } = useServer();
  const connected = useSnapshot(({ connection }) => connection.state === 'ready');
  const info = useSnapshot(({ sessions }) => sessions?.find((held) => held.session === session));
  const directory = info?.directory;
  const base = info?.base ?? null;
  const [found, setFound] = useState<Responses['inspected'] | null>(null);
  const [diffs, setDiffs] = useState<Record<string, string>>({});
  const [refreshing, setRefreshing] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const rows = useMemo(() => (found ? rowsOf(found, diffs) : []), [found, diffs]);

  /** Reads what changed. */
  const inspect = useCallback(async () => {
    if (!workbench || directory === undefined) {
      return;
    }
    try {
      setFound(await workbench.client.request({ request: 'inspect', directory, base }));
      setDiffs({});
      setProblem(null);
    } catch (error) {
      setProblem(error instanceof Error ? error.message : 'The changes could not be read');
    }
  }, [workbench, directory, base]);

  useEffect(() => {
    if (connected) {
      // eslint-disable-next-line react-hooks/set-state-in-effect
      inspect();
    }
  }, [connected, inspect]);

  /** Unfolds a file, asking for its diff when it was left out, or folds it. */
  const toggle = async (change: Change) => {
    const { path } = change;
    if (diffs[path] !== undefined) {
      setDiffs(({ [path]: _, ...others }) => others);
      return;
    }
    if (!workbench || directory === undefined) {
      return;
    }
    try {
      const diff = change.lazy
        ? (await workbench.client.request({ request: 'diffs', directory, paths: [path] })).files[0]
            ?.diff
        : change.diff;
      setDiffs((held) => ({ ...held, [path]: diff || ' No text to show' }));
    } catch (error) {
      setProblem(error instanceof Error ? error.message : 'The diff could not be read');
    }
  };

  /** Draws one row. */
  const draw = (row: Row) => {
    if (row.kind === 'line') {
      const mark = row.text[0];
      return (
        <Text
          selectable
          style={{
            color: mark === '@' ? theme.subtle : theme.text,
            backgroundColor:
              mark === '+' ? theme.added : mark === '-' ? theme.removed : theme.background,
            fontFamily: MONO,
            fontSize: 12,
            lineHeight: 18,
            paddingHorizontal: 12,
          }}
        >
          {row.text || ' '}
        </Text>
      );
    }
    if (row.kind === 'commit') {
      return (
        <Text style={{ color: theme.muted, fontSize: 14, paddingHorizontal: 16, paddingTop: 12 }}>
          Committed: {row.text}
        </Text>
      );
    }
    const { change, open } = row;
    return (
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        onPress={() => toggle(change)}
        style={({ pressed }) => ({
          flexDirection: 'row',
          alignItems: 'center',
          gap: 8,
          minHeight: 48,
          paddingHorizontal: 16,
          paddingVertical: 10,
          backgroundColor: pressed || open ? theme.surfaceActive : theme.background,
        })}
      >
        <Text ellipsizeMode="head" numberOfLines={1} style={{ color: theme.text, flex: 1 }}>
          {change.path}
        </Text>
        {change.conflicted ? <Text style={{ color: theme.warning }}>conflict</Text> : null}
        {change.added ? <Text style={{ color: theme.success }}>+{change.added}</Text> : null}
        {change.removed ? <Text style={{ color: theme.danger }}>−{change.removed}</Text> : null}
      </Pressable>
    );
  };

  /** Reads what changed again, on a pull. */
  const refresh = async () => {
    setRefreshing(true);
    await inspect();
    setRefreshing(false);
  };

  return (
    <View style={{ flex: 1 }}>
      <ConnectionBar />
      <FlatList
        data={rows}
        keyExtractor={(row) => row.key}
        renderItem={({ item }) => draw(item)}
        contentContainerStyle={{ flexGrow: 1, paddingBottom: insets.bottom }}
        refreshControl={
          <RefreshControl
            refreshing={refreshing}
            onRefresh={refresh}
            tintColor={theme.muted}
            colors={[theme.accent]}
          />
        }
        ListHeaderComponent={
          problem ? <Text style={{ color: theme.danger, padding: 16 }}>{problem}</Text> : undefined
        }
        ListEmptyComponent={found && !problem ? <Empty text="Nothing changed" /> : undefined}
      />
    </View>
  );
}
