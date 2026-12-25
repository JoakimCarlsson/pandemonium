import type { Token } from 'marked';
import { memo, useState } from 'react';
import { ActivityIndicator, Pressable, Text, View } from 'react-native';

import type { Item, ToolUse } from '../session/conversation.ts';
import { MONO, useTheme } from '../theme.ts';
import { blocksOf, Code, MarkdownBlock } from './Markdown.tsx';

/** One row of the conversation's list: a block of a reply, or anything else whole. */
export type Row = { key: string } & ({ block: Token } | { item: Exclude<Item, { kind: 'said' }> });

/** The rows of the items seen before, which are the same for as long as the item is. */
const held = new WeakMap<Item, Row[]>();

/**
 * Lays a conversation out in rows, each block of a reply in one of its own, so
 * that a long reply is drawn as far as it is in view and only its last block
 * is drawn again while it streams in.
 *
 * @param items - The conversation.
 * @returns The rows, the newest first.
 */
export function rowsOf(items: readonly Item[]): Row[] {
  return items
    .flatMap((item) => {
      let rows = held.get(item);
      if (!rows) {
        rows =
          item.kind === 'said'
            ? blocksOf(item.text).map((block, index) => ({ key: `${item.key}.${index}`, block }))
            : [{ key: item.key, item }];
        held.set(item, rows);
      }
      return rows;
    })
    .reverse();
}

/** The most characters of a tool's output or edit that are drawn. */
const SHOWN = 4000;

/** `text` cut to its first {@link SHOWN} characters, saying so when it was. */
function cut(text: string): string {
  return text.length > SHOWN ? `${text.slice(0, SHOWN)}\n… cut, open it on the desktop` : text;
}

/** A tool the agent used, as one line that unfolds to what it printed or changed. */
function ToolRow({ tool }: { tool: ToolUse }) {
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  const detail = tool.diff ? tool.diff.new : tool.output;
  return (
    <View style={{ gap: 8 }}>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open, busy: tool.state === 'Running' }}
        disabled={!detail}
        onPress={() => setOpen(!open)}
        style={{ flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 32 }}
      >
        <View style={{ width: 16, alignItems: 'center' }}>
          {tool.state === 'Running' ? (
            <ActivityIndicator size={12} color={theme.muted} />
          ) : (
            <Text
              accessibilityLabel={tool.state === 'Failed' ? 'Failed' : 'Done'}
              style={{ color: tool.state === 'Failed' ? theme.danger : theme.success }}
            >
              {tool.state === 'Failed' ? '✕' : '✓'}
            </Text>
          )}
        </View>
        <Text style={{ color: theme.muted, fontSize: 14, flexShrink: 0, maxWidth: '55%' }}>
          {tool.title}
          {tool.nested > 0 ? ` · ${tool.nested} ${tool.nested === 1 ? 'step' : 'steps'}` : ''}
        </Text>
        {tool.target && tool.target !== tool.title ? (
          <Text
            numberOfLines={1}
            ellipsizeMode="middle"
            style={{ color: theme.subtle, fontFamily: MONO, fontSize: 12, flex: 1 }}
          >
            {tool.target}
          </Text>
        ) : null}
      </Pressable>
      {open && detail ? <Code text={cut(detail)} /> : null}
    </View>
  );
}

/** What the agent thought, folded to its first line until it is pressed. */
function Thought({ text }: { text: string }) {
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ expanded: open }}
      onPress={() => setOpen(!open)}
    >
      <Text
        numberOfLines={open ? undefined : 1}
        style={{ color: theme.subtle, fontSize: 14, fontStyle: 'italic' }}
      >
        {text.trim()}
      </Text>
    </Pressable>
  );
}

/** Draws one thing of a conversation. */
function Drawn({ item }: { item: Exclude<Item, { kind: 'said' }> }) {
  const theme = useTheme();
  switch (item.kind) {
    case 'prompt':
      return (
        <View
          style={{
            alignSelf: 'flex-end',
            maxWidth: '88%',
            backgroundColor: theme.surfaceActive,
            borderRadius: 12,
            paddingHorizontal: 14,
            paddingVertical: 10,
            gap: 4,
          }}
        >
          {item.text ? (
            <Text selectable style={{ color: theme.text, fontSize: 15, lineHeight: 21 }}>
              {item.text}
            </Text>
          ) : null}
          {item.files.length > 0 ? (
            <Text style={{ color: theme.muted, fontSize: 13 }}>{item.files.join(', ')}</Text>
          ) : null}
        </View>
      );
    case 'thought':
      return <Thought text={item.text} />;
    case 'tool':
      return <ToolRow tool={item.tool} />;
    case 'plan':
      return (
        <View style={{ backgroundColor: theme.surface, borderRadius: 8, padding: 12, gap: 6 }}>
          {item.steps.map((step, index) => (
            <Text
              key={index}
              accessibilityLabel={`${step.text}, ${step.progress}`}
              style={{ color: step.progress === 'Doing' ? theme.text : theme.muted, fontSize: 14 }}
            >
              {{ Pending: '○', Doing: '◐', Done: '●' }[step.progress]} {step.text}
            </Text>
          ))}
        </View>
      );
    case 'note':
      return (
        <Text
          selectable
          style={{ color: item.failed ? theme.danger : theme.muted, fontSize: 14, lineHeight: 20 }}
        >
          {item.text}
        </Text>
      );
  }
}

/** One row of a conversation, drawn again only when it changed. */
export const ConversationRow = memo(({ row }: { row: Row }) =>
  'block' in row ? <MarkdownBlock token={row.block} /> : <Drawn item={row.item} />,
);
ConversationRow.displayName = 'ConversationRow';
