import Ionicons from '@expo/vector-icons/Ionicons';
import { useState, type ComponentProps, type ReactNode } from 'react';
import { Keyboard, Pressable, ScrollView, Text, View } from 'react-native';

import { accountsOf, FUSION, modelName, valueName, type Account } from '../session/agents.ts';
import { useServer, useSnapshot } from '../session/ServerProvider.tsx';
import type { Pictures } from '../session/usePictures.ts';
import { allowanceKey } from '../session/workbench.ts';
import { useTheme } from '../theme.ts';
import type { Setting } from '../wire/types.ts';
import { Choices, Field, RoundButton } from './controls.tsx';
import { AddPicture, PictureRow } from './Pictures.tsx';
import { Sheet } from './Sheet.tsx';

/**
 * A button that says how something stands and opens what changes it.
 *
 * @param props - What it is about, for a screen reader, what it says, its icon and what pressing does.
 * @returns The button.
 */
export function Chip({
  label,
  words,
  icon,
  onPress,
}: {
  label: string;
  words: string;
  icon?: ComponentProps<typeof Ionicons>['name'];
  onPress: () => void;
}) {
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${label}: ${words}`}
      hitSlop={{ top: 4, bottom: 4 }}
      onPress={() => {
        Keyboard.dismiss();
        onPress();
      }}
      style={({ pressed }) => ({
        flexDirection: 'row',
        alignItems: 'center',
        gap: 6,
        height: 40,
        paddingHorizontal: 10,
        borderRadius: 10,
        backgroundColor: pressed ? theme.surfaceActive : 'transparent',
      })}
    >
      {icon ? <Ionicons name={icon} size={16} color={theme.muted} /> : null}
      <Text numberOfLines={1} style={{ color: theme.muted, fontSize: 14, maxWidth: 180 }}>
        {words}
      </Text>
    </Pressable>
  );
}

/** A line under the models: what it sets, over the values it can have. */
function Level({
  name,
  setting,
  values = setting.picks,
  onSet,
}: {
  name: string;
  setting: Setting;
  values?: Setting['picks'];
  onSet: (id: string, value: string) => void;
}) {
  const theme = useTheme();
  return (
    <View style={{ gap: 8 }}>
      <Text style={{ color: theme.muted, fontSize: 14 }}>{name}</Text>
      <Choices
        label={name}
        options={values.map((pick) => ({ value: pick.value, label: pick.name }))}
        chosen={setting.current}
        onChoose={(value) => onSet(setting.id, value)}
      />
    </View>
  );
}

/** The sheet of the models, with how hard the agent thinks, or how thorough fusion is, under them. */
function Models({
  settings,
  onSet,
  onClose,
}: {
  settings: readonly Setting[];
  onSet: (id: string, value: string) => void;
  onClose: () => void;
}) {
  const model = settings.find(({ category }) => category === 'model');
  const effort = settings.find(({ category }) => category === 'thought_level');
  const persona = settings.find(({ id }) => id === 'agent');
  const fusion = settings.find(({ id }) => id === FUSION);
  const fused = !!fusion && fusion.current !== 'off';
  const rows = (model?.picks ?? []).map((pick) => ({
    key: pick.value,
    name: pick.name,
    description: pick.description,
    checked: !fused && pick.value === model?.current,
    onPick: () => {
      onSet(model?.id ?? 'model', pick.value);
      onClose();
    },
  }));
  if (fusion) {
    rows.unshift({
      key: FUSION,
      name: 'Fusion',
      description: 'Picks the models for each message',
      checked: fused,
      onPick: () => onSet(FUSION, fused ? fusion.current : 'standard'),
    });
  }
  const levels = [
    fused ? (
      <Level
        key="fusion"
        name="Fusion level"
        setting={fusion}
        values={fusion.picks.filter(({ value }) => value !== 'off')}
        onSet={onSet}
      />
    ) : effort ? (
      <Level key="effort" name="Effort" setting={effort} onSet={onSet} />
    ) : null,
    persona ? <Level key="agent" name="Agent" setting={persona} onSet={onSet} /> : null,
  ].filter(Boolean);
  return (
    <Sheet
      title="Select a model"
      rows={rows}
      footer={levels.length > 0 ? levels : undefined}
      onClose={onClose}
    />
  );
}

/** The sheet of the accounts of `agent`, with how much of its allowance each has used. */
function AccountSheet({
  agent,
  accounts,
  login,
  onPick,
  onClose,
}: {
  agent: string;
  accounts: readonly Account[];
  login: string | null;
  onPick: (login: string | null) => void;
  onClose: () => void;
}) {
  const allowances = useSnapshot((snapshot) => snapshot.allowances);
  return (
    <Sheet
      title="Account"
      rows={accounts.map((account) => ({
        key: account.login ?? 'own',
        name: account.name,
        description: allowances[allowanceKey(agent, account.login)],
        checked: account.login === login,
        onPick: () => {
          onPick(account.login);
          onClose();
        },
      }))}
      onClose={onClose}
    />
  );
}

/**
 * The box a prompt is written in, with the pictures that go with it over the
 * words, the model, the mode and the account the agent answers with under them,
 * and the button that sends it.
 *
 * @param props - What is written and what writing does, the pictures, the words
 * shown while it is empty, the agent with its settings and login, the session it
 * is at work in or `null` for a new one, what a failed change says, how tall the
 * box is at least, whether it takes the keyboard at once, and the buttons at its end.
 * @returns The box.
 */
export function Composer({
  value,
  onChange,
  pictures,
  placeholder,
  agent,
  settings,
  login,
  session,
  onProblem,
  lines = 40,
  autoFocus = false,
  children,
}: {
  value: string;
  onChange: (value: string) => void;
  pictures: Pictures;
  placeholder: string;
  agent: string;
  settings: readonly Setting[];
  login: string | null;
  session: number | null;
  onProblem: (problem: string | null) => void;
  lines?: number;
  autoFocus?: boolean;
  children: ReactNode;
}) {
  const theme = useTheme();
  const { workbench } = useServer();
  const [open, setOpen] = useState<'model' | 'mode' | 'account' | null>(null);
  const known = useSnapshot((snapshot) => snapshot.accounts);
  const own = useSnapshot((snapshot) => snapshot.own[agent] ?? null);
  const accounts = accountsOf(agent, known, own);
  const model = modelName(settings);
  const mode = settings.find(({ category }) => category === 'mode');
  const close = () => setOpen(null);

  /** Runs `change` and says why when it fails. */
  const attempt = (change: Promise<void> | undefined) => {
    onProblem(null);
    change?.catch((error: Error) => onProblem(error.message));
  };

  /** Gives the setting `id` the value `chosen`. */
  const set = (id: string, chosen: string) =>
    attempt(workbench?.choose(agent, id, chosen, session));

  return (
    <View
      style={{
        backgroundColor: theme.surface,
        borderWidth: 1,
        borderColor: theme.surfaceActive,
        borderRadius: 18,
        padding: 6,
      }}
    >
      <PictureRow pictures={pictures} />
      <Field
        accessibilityLabel="Prompt"
        placeholder={placeholder}
        autoFocus={autoFocus}
        multiline
        value={value}
        onChangeText={onChange}
        style={{
          minHeight: lines,
          maxHeight: 180,
          paddingHorizontal: 10,
          paddingVertical: 9,
          textAlignVertical: 'top',
          backgroundColor: 'transparent',
        }}
      />
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
        <AddPicture pictures={pictures} />
        <ScrollView
          horizontal
          showsHorizontalScrollIndicator={false}
          keyboardShouldPersistTaps="handled"
          style={{ flex: 1 }}
        >
          {model ? <Chip label="Model" words={model} onPress={() => setOpen('model')} /> : null}
          {mode ? (
            <Chip
              label="Mode"
              icon="flash-outline"
              words={valueName(mode)}
              onPress={() => setOpen('mode')}
            />
          ) : null}
          {accounts.length > 0 ? (
            <Chip
              label="Account"
              icon="person-circle-outline"
              words={accounts.find((account) => account.login === login)?.name ?? 'Account'}
              onPress={() => {
                setOpen('account');
                workbench?.askAllowances(agent).catch(() => undefined);
              }}
            />
          ) : null}
        </ScrollView>
        {children}
      </View>
      {open === 'model' ? <Models settings={settings} onSet={set} onClose={close} /> : null}
      {open === 'mode' && mode ? (
        <Sheet
          title="Modes"
          rows={mode.picks.map((pick) => ({
            key: pick.value,
            name: pick.name,
            description: pick.description,
            checked: pick.value === mode.current,
            onPick: () => {
              set(mode.id, pick.value);
              close();
            },
          }))}
          onClose={close}
        />
      ) : null}
      {open === 'account' ? (
        <AccountSheet
          agent={agent}
          accounts={accounts}
          login={login}
          onPick={(chosen) => attempt(workbench?.chooseAccount(agent, chosen, session))}
          onClose={close}
        />
      ) : null}
    </View>
  );
}

/**
 * The button that sends what is written.
 *
 * @param props - What pressing does and whether it can be pressed.
 * @returns The button.
 */
export function SendButton({ onPress, disabled }: { onPress: () => void; disabled: boolean }) {
  const theme = useTheme();
  return (
    <RoundButton
      icon="arrow-up"
      label="Send"
      ink={theme.onAccent}
      fill={theme.accent}
      disabled={disabled}
      onPress={onPress}
    />
  );
}
