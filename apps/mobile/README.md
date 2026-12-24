# Pandemonium for phones

A small client of `pandemonium-server` for when you are away from the desktop.
It lists the sessions with those waiting for you first, shows a conversation as
it is written, answers questions and permission requests, sends prompts, stops a
turn and shows what an agent changed.

It is an [Expo](https://docs.expo.dev) app in TypeScript, for Android and iOS.
It speaks the protocol in [docs/protocol.md](../../docs/protocol.md) and runs no
agent itself.

## Connecting

The app needs the address of a server and the token it was started with. Start
the server with a token you choose, before opening the window on that machine:

```sh
pandemonium-server --token TOKEN
```

It listens on `127.0.0.1:6868`. Let your phone reach it over a network you
trust. With Tailscale on both machines:

```sh
tailscale serve --bg --tcp 6868 tcp://127.0.0.1:6868
```

Then enter the machine's name and the token in the app. A plain address is not
encrypted by the app or the server, so never use one over an open network. An
`https://` or `wss://` address is encrypted. The token can run commands on that
machine through its agents; the app keeps it in the phone's keychain.

## Building

You need Node 22.18 or newer, and the Android SDK or Xcode. The app has native
code of its own, so it runs as a development build and not in Expo Go.

```sh
npm ci
npm run android   # build, install and start the app; `npm run ios` on a Mac
npm start         # only the bundler, for a build installed before
npm run fmt
npm run lint      # formatting, eslint and types
npm test
```

`android/` and `ios/` are generated from `app.json` and are not kept in git.

An Android emulator reaches a server on the machine it runs on at
`10.0.2.2:6868`.

## Layout

- `src/wire`: the protocol's types, reading an address, and the connection,
  which is dialled again when it drops. Nothing here knows of React.
- `src/session`: the sessions and conversations made from the server's events.
  `conversation.ts` takes in events, `workbench.ts` holds a server's sessions
  and asks for missed events after a reconnect.
- `src/components` and `src/app`: what is drawn, and the screens by their route.

`src/wire/types.ts` is written by hand and holds only what the app uses. Change
it with `pm-protocol`.

## Not built yet

Pairing with a code instead of a typed token, tokens for each device,
notifications while the app is closed, starting sessions, and merging.
