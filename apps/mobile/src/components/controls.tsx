import Ionicons from '@expo/vector-icons/Ionicons';
import { router } from 'expo-router';
import type { ComponentProps, ReactNode } from 'react';
import {
  KeyboardAvoidingView,
  Pressable,
  ScrollView,
  Text,
  TextInput,
  View,
  type TextInputProps,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { feelTap } from '../haptics.ts';
import { useSnapshot } from '../session/ServerProvider.tsx';
import { useTheme } from '../theme.ts';

/** How a button looks: the main action, an ordinary one, one that refuses or stops something, or one that stays in the background. */
type Variant = 'primary' | 'plain' | 'danger' | 'quiet';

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
  const { ink, fill } = {
    primary: { ink: theme.onAccent, fill: theme.accent },
    plain: { ink: theme.text, fill: theme.raised },
    danger: { ink: theme.danger, fill: theme.raised },
    quiet: { ink: theme.muted, fill: 'transparent' },
  }[variant];
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ disabled }}
      disabled={disabled}
      onPress={() => {
        feelTap();
        onPress();
      }}
      style={({ pressed }) => ({
        minHeight: 48,
        paddingHorizontal: 18,
        paddingVertical: 12,
        borderRadius: 12,
        backgroundColor: fill,
        alignItems: 'center',
        justifyContent: 'center',
        opacity: disabled ? 0.45 : pressed ? 0.7 : 1,
      })}
    >
      <Text style={{ color: ink, fontSize: 16, fontWeight: '600', textAlign: 'center' }}>
        {label}
      </Text>
    </Pressable>
  );
}

/**
 * A round button with an icon.
 *
 * @param props - The icon, what the button is called to a screen reader, what
 * pressing does, its colours and whether it can be pressed.
 * @returns The button.
 */
export function RoundButton({
  icon,
  label,
  onPress,
  ink,
  fill,
  disabled = false,
}: {
  icon: ComponentProps<typeof Ionicons>['name'];
  label: string;
  onPress: () => void;
  ink: string;
  fill: string;
  disabled?: boolean;
}) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ disabled }}
      disabled={disabled}
      hitSlop={6}
      onPress={() => {
        feelTap();
        onPress();
      }}
      style={({ pressed }) => ({
        width: 40,
        height: 40,
        borderRadius: 20,
        backgroundColor: fill,
        alignItems: 'center',
        justifyContent: 'center',
        opacity: disabled ? 0.35 : pressed ? 0.7 : 1,
      })}
    >
      <Ionicons name={icon} size={20} color={ink} />
    </Pressable>
  );
}

/**
 * One choice out of a few, each a pill of its own.
 *
 * @param props - What is chosen between, the choices with their labels and
 * icons, the one chosen and what choosing another does.
 * @returns The choices, on as many lines as they need.
 */
export function Choices<Value extends string>({
  label,
  options,
  chosen,
  onChoose,
}: {
  label: string;
  options: readonly {
    value: Value;
    label: string;
    icon?: ComponentProps<typeof Ionicons>['name'];
  }[];
  chosen: Value | null;
  onChoose: (value: Value) => void;
}) {
  const theme = useTheme();
  return (
    <View
      accessibilityRole="radiogroup"
      accessibilityLabel={label}
      style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}
    >
      {options.map((option) => {
        const checked = option.value === chosen;
        return (
          <Pressable
            key={option.value}
            accessibilityRole="radio"
            accessibilityState={{ checked }}
            onPress={() => {
              feelTap();
              onChoose(option.value);
            }}
            style={{
              flexDirection: 'row',
              alignItems: 'center',
              gap: 8,
              minHeight: 44,
              paddingHorizontal: 16,
              borderRadius: 22,
              borderWidth: 1,
              borderColor: checked ? theme.accent : theme.surfaceActive,
              backgroundColor: checked ? theme.raised : 'transparent',
            }}
          >
            {option.icon ? <Ionicons name={option.icon} size={17} color={theme.text} /> : null}
            <Text style={{ color: theme.text, fontSize: 15, fontWeight: '500' }}>
              {option.label}
            </Text>
          </Pressable>
        );
      })}
    </View>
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
          minHeight: 48,
          paddingHorizontal: 14,
          paddingVertical: 12,
          borderRadius: 12,
          backgroundColor: theme.raised,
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
 * A screen that says one thing and offers what to do about it, in a column in
 * its middle, scrolled when there is no room for it.
 *
 * @param props - What the column holds, one under another.
 * @returns The screen.
 */
export function Page({ children }: { children: ReactNode }) {
  const insets = useSafeAreaInsets();
  return (
    <KeyboardAvoidingView behavior="padding" style={{ flex: 1 }}>
      <ScrollView
        keyboardShouldPersistTaps="handled"
        contentContainerStyle={{
          flexGrow: 1,
          justifyContent: 'center',
          alignItems: 'center',
          padding: 24,
          paddingBottom: 24 + insets.bottom,
        }}
      >
        <View style={{ width: '100%', maxWidth: 400, gap: 12 }}>{children}</View>
      </ScrollView>
    </KeyboardAvoidingView>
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
      <Text
        style={{
          color: theme.muted,
          fontSize: 16,
          lineHeight: 23,
          maxWidth: 320,
          textAlign: 'center',
        }}
      >
        {text}
      </Text>
    </View>
  );
}

/**
 * A line saying the app is not connected, shown only while it is not. When the
 * server turned the phone away, pressing it leads to pairing again.
 *
 * @returns The line, or nothing.
 */
export function ConnectionBar() {
  const theme = useTheme();
  const connection = useSnapshot((snapshot) => snapshot.connection);
  if (connection.state === 'ready') {
    return null;
  }
  const denied = connection.state === 'denied';
  const text = {
    connecting: () => 'Connecting…',
    lost: (reason: string) => `${reason}. Trying again…`,
    denied: (reason: string) => `Turned away: ${reason}. Tap to pair again.`,
  }[connection.state](connection.state === 'connecting' ? '' : connection.reason);
  return (
    <Pressable
      accessibilityLiveRegion="polite"
      accessibilityRole={denied ? 'button' : 'text'}
      disabled={!denied}
      onPress={() => router.push('/connect')}
      style={{
        backgroundColor: theme.raised,
        marginHorizontal: 12,
        marginVertical: 4,
        paddingHorizontal: 12,
        paddingVertical: 10,
        borderRadius: 10,
      }}
    >
      <Text style={{ color: theme.text, fontSize: 14, lineHeight: 19 }}>{text}</Text>
    </Pressable>
  );
}
