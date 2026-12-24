import { marked, type Token, type Tokens } from 'marked';
import { memo, useMemo, type ReactNode } from 'react';
import { Linking, ScrollView, Text, View } from 'react-native';

import { MONO, useTheme, type Theme } from '../theme.ts';

/** The size of running text. */
const SIZE = 15;

/** The characters marked writes as entities in plain text. */
const ENTITIES: Record<string, string> = {
  '&amp;': '&',
  '&lt;': '<',
  '&gt;': '>',
  '&quot;': '"',
  '&#39;': "'",
};

/** `text` with the entities marked put in taken back out. */
function plain(text: string): string {
  return text.replace(/&(?:amp|lt|gt|quot|#39);/g, (entity) => ENTITIES[entity] ?? entity);
}

/** Opens `address` when it is a web or mail address, and does nothing for any other. */
function follow(address: string): void {
  if (/^(https?|mailto):/i.test(address)) {
    Linking.openURL(address).catch(() => undefined);
  }
}

/** Draws the tokens of a line of text. */
function inline(tokens: Token[] | undefined, theme: Theme): ReactNode {
  return tokens?.map((token, index) => {
    switch (token.type) {
      case 'strong':
        return (
          <Text key={index} style={{ fontWeight: '700' }}>
            {inline(token.tokens, theme)}
          </Text>
        );
      case 'em':
        return (
          <Text key={index} style={{ fontStyle: 'italic' }}>
            {inline(token.tokens, theme)}
          </Text>
        );
      case 'del':
        return (
          <Text key={index} style={{ textDecorationLine: 'line-through' }}>
            {inline(token.tokens, theme)}
          </Text>
        );
      case 'codespan':
        return (
          <Text
            key={index}
            style={{ fontFamily: MONO, fontSize: SIZE - 2, backgroundColor: theme.surfaceActive }}
          >
            {plain(token.text)}
          </Text>
        );
      case 'link':
        return (
          <Text
            key={index}
            accessibilityRole="link"
            onPress={() => follow(token.href)}
            style={{ textDecorationLine: 'underline' }}
          >
            {inline(token.tokens, theme)}
          </Text>
        );
      case 'br':
        return '\n';
      default:
        return 'tokens' in token && token.tokens ? (
          <Text key={index}>{inline(token.tokens, theme)}</Text>
        ) : (
          plain('text' in token ? String(token.text) : token.raw)
        );
    }
  });
}

/**
 * Code in a box that scrolls sideways.
 *
 * @param props - The code.
 * @returns The box.
 */
export function Code({ text }: { text: string }) {
  const theme = useTheme();
  return (
    <ScrollView
      horizontal
      style={{ backgroundColor: theme.surface, borderRadius: 8, flexGrow: 0 }}
      contentContainerStyle={{ padding: 12 }}
    >
      <Text selectable style={{ color: theme.text, fontFamily: MONO, fontSize: 13 }}>
        {text}
      </Text>
    </ScrollView>
  );
}

/** Draws one block of a document. */
function Block({ token }: { token: Token }): ReactNode {
  const theme = useTheme();
  const body = { color: theme.text, fontSize: SIZE, lineHeight: 22 };
  switch (token.type) {
    case 'space':
    case 'def':
      return null;
    case 'heading':
      return (
        <Text
          selectable
          accessibilityRole="header"
          style={{
            color: theme.text,
            fontSize: Math.max(SIZE, 21 - token.depth * 2),
            fontWeight: '700',
          }}
        >
          {inline(token.tokens, theme)}
        </Text>
      );
    case 'code':
      return <Code text={token.text} />;
    case 'hr':
      return <View style={{ height: 1, backgroundColor: theme.border }} />;
    case 'blockquote':
      return (
        <View style={{ borderLeftWidth: 3, borderLeftColor: theme.border, paddingLeft: 12 }}>
          <Blocks tokens={token.tokens ?? []} />
        </View>
      );
    case 'list': {
      const list = token as Tokens.List;
      return (
        <View style={{ gap: 4 }}>
          {list.items.map((item, index) => (
            <View key={index} style={{ flexDirection: 'row', gap: 8 }}>
              <Text style={{ ...body, color: theme.muted }}>
                {item.task
                  ? item.checked
                    ? '☑'
                    : '☐'
                  : list.ordered
                    ? `${Number(list.start || 1) + index}.`
                    : '•'}
              </Text>
              <View style={{ flex: 1 }}>
                <Blocks tokens={item.tokens.filter((part) => part.type !== 'checkbox')} />
              </View>
            </View>
          ))}
        </View>
      );
    }
    case 'table': {
      const table = token as Tokens.Table;
      return (
        <ScrollView horizontal style={{ flexGrow: 0 }}>
          <View style={{ flexDirection: 'row' }}>
            {table.header.map((head, column) => (
              <View key={column} style={{ maxWidth: 260 }}>
                {[head, ...table.rows.map((row) => row[column])].map((cell, row) => (
                  <Text
                    key={row}
                    numberOfLines={1}
                    style={{
                      ...body,
                      padding: 8,
                      borderBottomWidth: 1,
                      borderColor: theme.border,
                      fontWeight: row === 0 ? '700' : '400',
                    }}
                  >
                    {inline(cell?.tokens, theme)}
                  </Text>
                ))}
              </View>
            ))}
          </View>
        </ScrollView>
      );
    }
    default:
      return (
        <Text selectable style={body}>
          {'tokens' in token && token.tokens ? inline(token.tokens, theme) : plain(token.raw)}
        </Text>
      );
  }
}

/** Draws a block again only when its source changed, so that text streaming in redraws its last block alone. */
export const MarkdownBlock = memo(Block, (before, after) => before.token.raw === after.token.raw);

/** Draws blocks under each other. */
function Blocks({ tokens }: { tokens: Token[] }) {
  return (
    <View style={{ gap: 10 }}>
      {tokens.map((token, index) => (
        <MarkdownBlock key={index} token={token} />
      ))}
    </View>
  );
}

/**
 * Takes markdown apart into its blocks, for a list that draws each by itself.
 *
 * @param text - The source.
 * @returns The blocks that show something, in order.
 */
export function blocksOf(text: string): Token[] {
  return marked.lexer(text).filter((token) => token.type !== 'space' && token.type !== 'def');
}

/**
 * Markdown as an agent writes it.
 *
 * @param props - The source.
 * @returns The document.
 */
export function Markdown({ text }: { text: string }) {
  const tokens = useMemo(() => blocksOf(text), [text]);
  return <Blocks tokens={tokens} />;
}
