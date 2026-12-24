import type { Server } from './address.ts';
import { VERSION, type Answers, type Request, type Response, type ServerMessage } from './types.ts';

/** How the connection stands. */
export type Connection =
  | { state: 'connecting' }
  | { state: 'ready' }
  /** The connection dropped or could not be made, and is dialled again. */
  | { state: 'lost'; reason: string }
  /** The server turned the app away, and is not dialled again. */
  | { state: 'denied'; reason: string };

/** What the client tells its owner. */
export interface Listener {
  /** The connection stands differently. */
  connection(connection: Connection): void;
  /** A message other than an answer arrived. */
  message(message: ServerMessage): void;
}

/** A request waiting for its answer. */
interface Waiting {
  resolve(response: Response): void;
  reject(error: Error): void;
  timer: ReturnType<typeof setTimeout>;
}

/** How long the server has to let the app in, in milliseconds. */
const HANDSHAKE = 6_000;

/** How long a request waits for its answer, in milliseconds. */
const PATIENCE = 30_000;

/** How long a connection has to prove it still works after the app was away, in milliseconds. */
const PROBE = 4_000;

/** The shortest and longest waits before dialling again, in milliseconds. */
const RETRY = { first: 500, longest: 15_000 };

/**
 * One connection to a server, dialled again whenever it drops.
 *
 * Requests are not sent again after a drop, since a prompt sent twice would be
 * two prompts: they fail, and the owner decides.
 */
export class Client {
  private readonly server: Server;
  private readonly listener: Listener;
  private socket: WebSocket | null = null;
  private ready = false;
  private stopped = false;
  private attempts = 0;
  /** Which of the server's addresses is dialled, counted on from the first. */
  private place = 0;
  private nextId = 1;
  private retry: ReturnType<typeof setTimeout> | undefined;
  private handshake: ReturnType<typeof setTimeout> | undefined;
  private readonly waiting = new Map<number, Waiting>();

  /**
   * @param server - The server to connect to.
   * @param listener - What is told of the connection and of messages.
   */
  constructor(server: Server, listener: Listener) {
    this.server = server;
    this.listener = listener;
  }

  /** Dials the server now, unless it is connected or being dialled already. */
  start(): void {
    if (this.stopped || this.socket) {
      return;
    }
    clearTimeout(this.retry);
    this.listener.connection({ state: 'connecting' });
    let socket: WebSocket;
    try {
      socket = new WebSocket(this.server.urls[this.place % this.server.urls.length] ?? '');
    } catch (error) {
      this.dropped(error instanceof Error ? error.message : 'The address is not valid');
      return;
    }
    this.socket = socket;
    this.handshake = setTimeout(() => this.abandon(socket, 'The server did not answer'), HANDSHAKE);
    socket.onopen = () => {
      socket.send(JSON.stringify({ type: 'hello', version: VERSION, token: this.server.token }));
    };
    socket.onmessage = ({ data }) => {
      if (this.socket === socket && typeof data === 'string') {
        this.heard(data);
      }
    };
    socket.onclose = () => this.abandon(socket, 'The connection was closed');
    socket.onerror = () => this.abandon(socket, 'The server could not be reached');
  }

  /** Closes the connection for good. */
  stop(): void {
    this.stopped = true;
    clearTimeout(this.retry);
    this.release('The connection was closed');
  }

  /**
   * Makes sure the connection works after the app was in the background, where
   * a phone may have dropped it without saying so: dials at once when it is
   * down, and replaces it when it does not answer soon.
   */
  wake(): void {
    if (!this.ready) {
      this.start();
      return;
    }
    const socket = this.socket;
    this.request({ request: 'sessions' }, PROBE).catch(() => {
      if (socket) {
        this.abandon(socket, 'The connection stopped answering');
      }
    });
  }

  /**
   * Asks the server something.
   *
   * @param request - What to ask.
   * @param patience - How long to wait for the answer, in milliseconds.
   * @returns The answer.
   * @throws When there is no connection, it drops, no answer comes in time or
   * the server says the request failed.
   */
  request<Asked extends Request>(
    request: Asked,
    patience = PATIENCE,
  ): Promise<Extract<Response, { response: Answers[Asked['request']] }>> {
    const socket = this.socket;
    if (!this.ready || !socket) {
      return Promise.reject(new Error('Not connected'));
    }
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.waiting.delete(id);
        reject(new Error('The server did not answer in time'));
      }, patience);
      this.waiting.set(id, {
        resolve: (response) =>
          resolve(response as Extract<Response, { response: Answers[Asked['request']] }>),
        reject,
        timer,
      });
      socket.send(JSON.stringify({ type: 'request', id, request }));
    });
  }

  /** Takes in the message `text`. */
  private heard(text: string): void {
    let message: ServerMessage;
    try {
      message = JSON.parse(text) as ServerMessage;
    } catch {
      return;
    }
    switch (message.type) {
      case 'ready':
        clearTimeout(this.handshake);
        this.ready = true;
        this.attempts = 0;
        this.listener.connection({ state: 'ready' });
        break;
      case 'denied':
        this.stopped = true;
        this.release(message.reason);
        this.listener.connection({ state: 'denied', reason: message.reason });
        break;
      case 'response':
        this.answered(message.id, message.response);
        break;
      default:
        this.listener.message(message);
    }
  }

  /** Hands `response` to the request `id` waits for it under. */
  private answered(id: number, response: Response): void {
    const waiting = this.waiting.get(id);
    if (!waiting) {
      return;
    }
    this.waiting.delete(id);
    clearTimeout(waiting.timer);
    if (response.response === 'failed') {
      waiting.reject(new Error(response.message));
    } else {
      waiting.resolve(response);
    }
  }

  /** Gives up on `socket` for `reason` and dials again later, unless it was given up on already. */
  private abandon(socket: WebSocket, reason: string): void {
    if (this.socket === socket) {
      if (!this.ready) {
        this.place += 1;
      }
      this.release(reason);
      this.dropped(reason);
    }
  }

  /** Lets go of the socket and fails every waiting request with `reason`. */
  private release(reason: string): void {
    clearTimeout(this.handshake);
    const socket = this.socket;
    this.socket = null;
    this.ready = false;
    if (socket) {
      socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
      socket.close();
    }
    const waiting = [...this.waiting.values()];
    this.waiting.clear();
    for (const { reject, timer } of waiting) {
      clearTimeout(timer);
      reject(new Error(reason));
    }
  }

  /** Says the connection was lost for `reason` and dials again after a wait that doubles each time. */
  private dropped(reason: string): void {
    if (this.stopped) {
      return;
    }
    this.listener.connection({ state: 'lost', reason });
    const rounds = Math.floor(this.attempts / this.server.urls.length);
    const wait = Math.min(RETRY.first * 2 ** rounds, RETRY.longest);
    this.attempts += 1;
    clearTimeout(this.retry);
    this.retry = setTimeout(() => this.start(), wait);
  }
}
