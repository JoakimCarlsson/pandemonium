import { Pressable, Text, TextInput, View, type TextInputProps } from 'react-native';

import { useSnapshot } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';

/** How a button looks: the main action, an ordinary one, or one that refuses or stops something. */
type Variant = 'primary' | 'plain' | 'danger';

/**
 * A button with a label.
 *
 * @param props - The label, what pressing does, how it looks and whether it can be pressed.
 * @returns The button.
 */
export function Button({
  label,
  onPress,
  variant = 'plain',
  disabled = false,
}: {
  label: string;
  onPress: () => void;
  variant?: Variant;
  disabled?: boolean;
}) {
  const theme = useTheme();
  const ink = { primary: theme.onAccent, plain: theme.text, danger: theme.danger }[variant];
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ disabled }}
      disabled={disabled}
      onPress={onPress}
      style={({ pressed }) => ({
        minHeight: 44,
        paddingHorizontal: 16,
        paddingVertical: 10,
        borderRadius: 8,
        borderWidth: 1,
        borderColor: variant === 'primary' ? theme.accent : theme.border,
        backgroundColor: variant === 'primary' ? theme.accent : theme.surface,
        alignItems: 'center',
        justifyContent: 'center',
        opacity: disabled ? 0.5 : pressed ? 0.7 : 1,
      })}
    >
      <Text style={{ color: ink, fontSize: 15, fontWeight: '600', textAlign: 'center' }}>
        {label}
      </Text>
    </Pressable>
  );
}

/**
 * A field to type in, in the app's colours.
 *
 * @param props - The properties of the field.
 * @returns The field.
 */
export function Field({ style, ...props }: TextInputProps) {
  const theme = useTheme();
  return (
    <TextInput
      placeholderTextColor={theme.subtle}
      style={[
        {
          minHeight: 44,
          paddingHorizontal: 12,
          paddingVertical: 10,
          borderRadius: 8,
          borderWidth: 1,
          borderColor: theme.border,
          backgroundColor: theme.surface,
          color: theme.text,
          fontSize: 16,
        },
        style,
      ]}
      {...props}
    />
  );
}

/**
 * Text for a screen that has nothing to show, or that something went wrong on.
 *
 * @param props - What to say.
 * @returns The text in the middle of the room it is given.
 */
export function Empty({ text }: { text: string }) {
  const theme = useTheme();
  return (
    <View style={{ flex: 1, alignItems: 'center', justifyContent: 'center', padding: 32 }}>
      <Text style={{ color: theme.muted, fontSize: 15, textAlign: 'center' }}>{text}</Text>
    </View>
  );
}

/**
 * A line saying the app is not connected, shown only while it is not.
 *
 * @returns The line, or nothing.
 */
export function ConnectionBar() {
  const theme = useTheme();
  const connection = useSnapshot((snapshot) => snapshot.connection);
  if (connection.state === 'ready') {
    return null;
  }
  const text = {
    connecting: () => 'Connecting…',
    lost: (reason: string) => `${reason}. Trying again…`,
    denied: (reason: string) => `The server refused: ${reason}`,
  }[connection.state](connection.state === 'connecting' ? '' : connection.reason);
  return (
    <View
      accessibilityLiveRegion="polite"
      style={{ backgroundColor: theme.surfaceActive, paddingHorizontal: 16, paddingVertical: 8 }}
    >
      <Text style={{ color: theme.text, fontSize: 13 }}>{text}</Text>
    </View>
  );
}
