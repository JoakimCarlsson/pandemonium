import { readReach, type Server } from './address.ts';
import { VERSION, type Answers, type Request, type Response, type ServerMessage } from './types.ts';

/** Gives the WebSocket address one of a server's addresses is reached at. */
export type Dial = (url: string) => Promise<string>;

/** How the connection stands. */
export type Connection =
  | { state: 'connecting' }
  /** The app is let in, from another network than the server's own when `far`. */
  | { state: 'ready'; far: boolean }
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

/** One try at connecting, and its socket once there is one. */
interface Attempt {
  url: string;
  socket: WebSocket | null;
}

/**
 * How long the server has to let the app in, in milliseconds: at its only
 * address, at one of several on a network the phone may have left, and from
 * another network.
 */
const HANDSHAKE = { only: 6_000, near: 2_500, far: 15_000 };

/** How long a request waits for its answer, in milliseconds. */
const PATIENCE = 30_000;

/**
 * How long a connection has to prove it still works, in milliseconds: after the
 * app was away, and after the phone changed networks.
 */
const PROBE = { away: 4_000, moved: 1_500 };

/** The shortest and longest waits before dialling again, in milliseconds. */
const RETRY = { first: 500, longest: 15_000 };

/**
 * One connection to a server, dialled again whenever it drops.
 *
 * Requests are not sent again after a drop, since a prompt sent twice would be
 * two prompts: they fail, and the owner decides.
 */
export class Client {
  private server: Server;
  private readonly listener: Listener;
  private readonly dial: Dial;
  private attempt: Attempt | null = null;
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
   * @param dial - Gives the WebSocket address an address is reached at.
   */
  constructor(server: Server, listener: Listener, dial: Dial) {
    this.server = server;
    this.listener = listener;
    this.dial = dial;
  }

  /**
   * Dials the server at other addresses from the next time on, the one in use first when it is still among them.
   *
   * @param urls - The addresses, at least one.
   */
  move(urls: string[]): void {
    this.server = { ...this.server, urls };
    this.place = Math.max(0, urls.indexOf(this.attempt?.url ?? ''));
  }

  /** Dials the server now, unless it is connected or being dialled already. */
  start(): void {
    if (this.stopped || this.attempt) {
      return;
    }
    clearTimeout(this.retry);
    this.listener.connection({ state: 'connecting' });
    const { urls } = this.server;
    const url = urls[this.place % urls.length] ?? '';
    const attempt: Attempt = { url, socket: null };
    this.attempt = attempt;
    const patience = readReach(url) ? 'far' : urls.length > 1 ? 'near' : 'only';
    this.handshake = setTimeout(
      () => this.abandon(attempt, 'The server did not answer'),
      HANDSHAKE[patience],
    );
    this.dial(url).then(
      (address) => this.connect(attempt, address),
      (error) =>
        this.abandon(attempt, error instanceof Error ? error.message : 'There is no way there'),
    );
  }

  /** Opens the socket of `attempt` to the WebSocket at `address`, unless it was given up on. */
  private connect(attempt: Attempt, address: string): void {
    if (this.attempt !== attempt) {
      return;
    }
    let socket: WebSocket;
    try {
      socket = new WebSocket(address);
    } catch (error) {
      this.abandon(attempt, error instanceof Error ? error.message : 'The address is not valid');
      return;
    }
    attempt.socket = socket;
    socket.onopen = () => {
      socket.send(JSON.stringify({ type: 'hello', version: VERSION, token: this.server.token }));
    };
    socket.onmessage = ({ data }) => {
      if (this.attempt === attempt && typeof data === 'string') {
        this.heard(data);
      }
    };
    socket.onclose = () => this.abandon(attempt, 'The connection was closed');
    socket.onerror = () => this.abandon(attempt, 'The server could not be reached');
  }

  /** Closes the connection for good. */
  stop(): void {
    this.stopped = true;
    clearTimeout(this.retry);
    this.release('The connection was closed');
  }

  /**
   * Makes sure the connection works after the app was in the background or the
   * phone changed networks, where it may have dropped without saying so: dials
   * at once when it is down, and replaces it, by the next address, when it does
   * not answer soon.
   *
   * @param after - What happened.
   */
  wake(after: keyof typeof PROBE): void {
    if (!this.ready) {
      this.start();
      return;
    }
    const attempt = this.attempt;
    this.request({ request: 'sessions' }, PROBE[after]).catch(() => {
      if (attempt && this.attempt === attempt) {
        this.place += 1;
        this.abandon(attempt, 'The connection stopped answering');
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
    const socket = this.attempt?.socket;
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
        this.listener.connection({
          state: 'ready',
          far: readReach(this.attempt?.url ?? '') !== null,
        });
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

  /** Gives up on `attempt` for `reason` and dials again later, unless it was given up on already. */
  private abandon(attempt: Attempt, reason: string): void {
    if (this.attempt === attempt) {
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
    const socket = this.attempt?.socket;
    this.attempt = null;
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
