# Your own relay

A relay lets the phone app reach your computer from other networks, such as
mobile data. It tells the two of each other, and they then connect straight to
each other when their networks allow it. When they do not, the relay carries
what is sent. It cannot read it. One relay serves any number of computers and
phones.

This folder runs the relay of [iroh](https://github.com/n0-computer/iroh) with
a password, so that only you can use it.

## What you need

- A server that is always on and has a public address. The smallest one a
  hosting company offers is enough.
- Docker with Compose on that server.
- A name that points at it, such as `relay.example.com`: an `A` record with the
  server's address, and an `AAAA` record if it has an IPv6 address. Turn off any
  proxying your DNS provider offers for the name.
- These ports open in the server's firewall, and used by nothing else:

| Port         | For                                                  |
| ------------ | ---------------------------------------------------- |
| 443 over TCP | Phones, computers and the certificate                |
| 80 over TCP  | Telling whether a network asks for a sign-in first   |
| 7842 over UDP | Setting up straight connections                     |

## Start it

Copy this folder to the server, and in it:

```sh
cp .env.example .env
openssl rand -hex 24          # a password to put in .env
nano .env                     # the name, the password and your email address
docker compose up -d --build
```

The certificate comes from Let's Encrypt on the first start and is renewed by
itself. `https://relay.example.com/` shows a short page once the relay runs;
`docker compose logs` says why when it does not.

## Use it

On the computer, open Pandemonium's Settings, then Phones, and press **Set Up**
beside **From other networks**. Enter the name and the password. The row says
**On** once the computer is connected to the relay.

Phones that are connected at that moment learn of the relay at once, and other
paired phones the next time they connect on the computer's own network. Nothing
has to be paired again.

To change the password, change it in `.env`, run `docker compose up -d` and
enter it in Settings. Phones then have to connect on the computer's own network
once before they work from other networks again.

## Behind a proxy

On a platform or behind a proxy that has the certificate and passes on plain
HTTP and WebSockets, set `PORT` to the port to answer on, with `RELAY_DOMAIN`
and `RELAY_PASSWORD`. `/healthz` answers when the relay runs. The relay cannot
help set up straight connections this way, since those need port 7842 over UDP,
so expect it to carry most of what is sent.

## Update it

Take the newer version of this folder, then run `docker compose up -d --build`.
