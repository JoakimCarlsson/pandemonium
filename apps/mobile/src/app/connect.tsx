import { router } from 'expo-router';
import { useState } from 'react';
import { ScrollView, Text } from 'react-native';

import { Button, Field } from '../components/controls.tsx';
import { useServer } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';
import { readAddress } from '../wire/address.ts';

/**
 * The screen that says which server the app connects to.
 *
 * @returns The screen.
 */
export default function Connect() {
  const theme = useTheme();
  const { server, choose } = useServer();
  const [address, setAddress] = useState(server?.url ?? '');
  const [token, setToken] = useState(server?.token ?? '');
  const [problem, setProblem] = useState<string | null>(null);

  /** Keeps `chosen`, or forgets the server, and shows its sessions. */
  const keep = (chosen: Parameters<typeof choose>[0]) =>
    choose(chosen).then(
      () => router.replace('/'),
      () => setProblem('The phone could not keep the server'),
    );

  /** Reads what was typed and connects to it. */
  const connect = () => {
    const url = readAddress(address);
    if (url) {
      keep({ url, token: token.trim() });
    } else {
      setProblem('This is not an address. Try desk:6868 or 100.64.0.2:6868.');
    }
  };

  const label = { color: theme.muted, fontSize: 14 };
  return (
    <ScrollView
      keyboardShouldPersistTaps="handled"
      contentContainerStyle={{ padding: 16, gap: 12, maxWidth: 560 }}
    >
      <Text style={label}>
        The machine that runs your agents, and the token its server was started with. Use a network
        you trust, such as Tailscale: a plain address is not encrypted.
      </Text>
      <Field
        accessibilityLabel="Address"
        placeholder="desk:6868"
        autoCapitalize="none"
        autoCorrect={false}
        keyboardType="url"
        value={address}
        onChangeText={setAddress}
      />
      <Field
        accessibilityLabel="Token"
        placeholder="Token"
        autoCapitalize="none"
        autoCorrect={false}
        secureTextEntry
        value={token}
        onChangeText={setToken}
        onSubmitEditing={connect}
      />
      {problem ? (
        <Text accessibilityLiveRegion="polite" style={{ color: theme.danger, fontSize: 14 }}>
          {problem}
        </Text>
      ) : null}
      <Button
        label="Connect"
        variant="primary"
        disabled={!address.trim() || !token.trim()}
        onPress={connect}
      />
      {server ? (
        <Button label="Forget this server" variant="danger" onPress={() => keep(null)} />
      ) : null}
    </ScrollView>
  );
}
