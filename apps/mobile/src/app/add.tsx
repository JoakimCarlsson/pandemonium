import Ionicons from '@expo/vector-icons/Ionicons';
import { router } from 'expo-router';
import { useEffect, useState } from 'react';
import { FlatList, Pressable, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Button, ConnectionBar } from '../components/controls.tsx';
import { COLUMN } from '../layout.ts';
import { inside, nameOf, parentOf } from '../session/listing.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';
import type { Responses } from '../wire/types.ts';

/** One folder to look into. */
function Row({ name, up = false, onOpen }: { name: string; up?: boolean; onOpen: () => void }) {
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole="button"
      onPress={onOpen}
      style={({ pressed }) => ({
        flexDirection: 'row',
        alignItems: 'center',
        gap: 14,
        minHeight: 48,
        paddingHorizontal: 20,
        backgroundColor: pressed ? theme.surfaceActive : 'transparent',
      })}
    >
      <Ionicons name={up ? 'arrow-up' : 'folder-outline'} size={20} color={theme.muted} />
      <Text numberOfLines={1} style={{ flex: 1, color: theme.text, fontSize: 16 }}>
        {name}
      </Text>
    </Pressable>
  );
}

/**
 * The screen that adds a workspace: the folders of the computer, from the home
 * folder on, to pick one from.
 *
 * @returns The screen.
 */
export default function Add() {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const { workbench } = useServer();
  const connected = useSnapshot(({ connection }) => connection.state === 'ready');
  const [path, setPath] = useState('~');
  const [folder, setFolder] = useState<Responses['folders'] | null>(null);
  const [adding, setAdding] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const parent = folder && parentOf(folder.path);

  useEffect(() => {
    if (!workbench || !connected) {
      return;
    }
    let left = false;
    workbench.client.request({ request: 'folders', path }).then(
      (found) => {
        if (!left) {
          setFolder(found);
          setProblem(null);
        }
      },
      (error: Error) => {
        if (!left) {
          setProblem(error.message);
        }
      },
    );
    return () => {
      left = true;
    };
  }, [workbench, connected, path]);

  /** Adds the folder shown and goes on to a session in it. */
  const add = async (project: string) => {
    setAdding(true);
    try {
      await workbench?.addProject(project);
      router.replace({ pathname: '/new', params: { project } });
    } catch (error) {
      setProblem(error instanceof Error ? error.message : 'The workspace could not be added');
      setAdding(false);
    }
  };

  return (
    <View style={{ flex: 1, width: '100%', maxWidth: COLUMN, alignSelf: 'center' }}>
      <ConnectionBar />
      <Text style={{ color: theme.muted, fontSize: 14, paddingHorizontal: 20, paddingVertical: 8 }}>
        {folder?.path}
      </Text>
      <FlatList
        key={folder?.path}
        data={folder?.names}
        keyExtractor={(name) => name}
        ListHeaderComponent={
          parent ? <Row name={nameOf(parent)} up onOpen={() => setPath(parent)} /> : undefined
        }
        renderItem={({ item }) => (
          <Row name={item} onOpen={() => folder && setPath(inside(folder.path, item))} />
        )}
        style={{ flex: 1 }}
      />
      <View style={{ padding: 20, paddingTop: 12, paddingBottom: 12 + insets.bottom, gap: 12 }}>
        {problem ? (
          <Text accessibilityLiveRegion="polite" style={{ color: theme.danger, fontSize: 14 }}>
            {problem}
          </Text>
        ) : null}
        <Button
          label={folder ? `Add ${nameOf(folder.path)}` : 'Add'}
          variant="primary"
          disabled={!folder || adding || !connected}
          onPress={() => folder && add(folder.path)}
        />
      </View>
    </View>
  );
}
