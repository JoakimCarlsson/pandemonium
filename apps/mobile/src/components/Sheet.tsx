import Ionicons from '@expo/vector-icons/Ionicons';
import { useState, type ComponentProps, type ReactNode } from 'react';
import { FlatList, KeyboardAvoidingView, Modal, Pressable, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { feelTap } from '../haptics.ts';
import { useTheme } from '../theme.ts';
import { Field } from './controls.tsx';

/** How many rows a sheet has before a box to search them is shown. */
const SEARCH_AFTER = 12;

/** One thing to pick in a sheet. */
export interface Row {
  key: string;
  name: string;
  description?: string;
  icon?: ComponentProps<typeof Ionicons>['name'];
  /** Whether picking it loses something. */
  danger?: boolean;
  checked?: boolean;
  onPick: () => void;
}

/**
 * A sheet that comes up from the bottom of the screen with rows to pick from.
 *
 * @param props - What is picked, what is said about it, the rows, what stands
 * under them and what closes the sheet.
 * @returns The sheet.
 */
export function Sheet({
  title,
  detail,
  rows,
  footer,
  onClose,
}: {
  title: string;
  detail?: string;
  rows: readonly Row[];
  footer?: ReactNode;
  onClose: () => void;
}) {
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const [typed, setTyped] = useState('');
  const words = typed.toLowerCase().split(/\s+/).filter(Boolean);
  const shown = rows.filter(({ key, name, description }) => {
    const said = `${key} ${name} ${description ?? ''}`.toLowerCase();
    return words.every((word) => said.includes(word));
  });
  return (
    <Modal
      transparent
      statusBarTranslucent
      navigationBarTranslucent
      animationType="fade"
      onRequestClose={onClose}
    >
      <KeyboardAvoidingView behavior="padding" style={{ flex: 1, justifyContent: 'flex-end' }}>
        <Pressable
          accessibilityLabel="Close"
          onPress={onClose}
          style={{ position: 'absolute', inset: 0, backgroundColor: '#00000099' }}
        />
        <View
          accessibilityViewIsModal
          style={{
            width: '100%',
            maxWidth: 560,
            maxHeight: '75%',
            alignSelf: 'center',
            backgroundColor: theme.surface,
            borderTopLeftRadius: 20,
            borderTopRightRadius: 20,
            paddingTop: 18,
            paddingBottom: 12 + insets.bottom,
          }}
        >
          <Text
            accessibilityRole="header"
            style={{ color: theme.muted, fontSize: 14, paddingHorizontal: 20, paddingBottom: 8 }}
          >
            {title}
          </Text>
          {detail ? (
            <Text
              accessibilityLiveRegion="polite"
              style={{
                color: theme.text,
                fontSize: 15,
                lineHeight: 21,
                paddingHorizontal: 20,
                paddingBottom: 10,
              }}
            >
              {detail}
            </Text>
          ) : null}
          {rows.length > SEARCH_AFTER ? (
            <Field
              accessibilityLabel="Search"
              placeholder="Search"
              autoCapitalize="none"
              autoCorrect={false}
              value={typed}
              onChangeText={setTyped}
              style={{ marginHorizontal: 16, marginBottom: 8 }}
            />
          ) : null}
          <FlatList
            data={shown}
            keyExtractor={({ key }) => key}
            keyboardShouldPersistTaps="handled"
            style={{ flexGrow: 0, flexShrink: 1 }}
            renderItem={({ item }) => (
              <Pressable
                accessibilityRole="button"
                accessibilityState={{ selected: item.checked }}
                onPress={() => {
                  feelTap();
                  item.onPick();
                }}
                style={({ pressed }) => ({
                  flexDirection: 'row',
                  alignItems: 'center',
                  gap: 12,
                  minHeight: 52,
                  paddingHorizontal: 20,
                  paddingVertical: 8,
                  backgroundColor: pressed ? theme.surfaceActive : 'transparent',
                })}
              >
                {item.icon ? (
                  <Ionicons
                    name={item.icon}
                    size={20}
                    color={item.danger ? theme.danger : theme.muted}
                  />
                ) : null}
                <View style={{ flex: 1, gap: 2 }}>
                  <Text style={{ color: item.danger ? theme.danger : theme.text, fontSize: 16 }}>
                    {item.name}
                  </Text>
                  {item.description ? (
                    <Text style={{ color: theme.muted, fontSize: 13, lineHeight: 18 }}>
                      {item.description}
                    </Text>
                  ) : null}
                </View>
                {item.checked ? <Ionicons name="checkmark" size={20} color={theme.text} /> : null}
              </Pressable>
            )}
            ListEmptyComponent={
              rows.length > 0 ? (
                <Text style={{ color: theme.muted, fontSize: 15, padding: 20 }}>
                  Nothing matches
                </Text>
              ) : undefined
            }
          />
          {footer ? (
            <View
              style={{
                gap: 14,
                paddingHorizontal: 20,
                paddingTop: 14,
                borderTopWidth: 1,
                borderTopColor: theme.border,
              }}
            >
              {footer}
            </View>
          ) : null}
        </View>
      </KeyboardAvoidingView>
    </Modal>
  );
}
