/**
 * The router: what a program does with what its view says (specification §9.2). The view
 * calls, subscribes and cancels; the router finds the handler by name, runs it, and writes
 * the program's `response`, `push` and `progress` back through the function it was given.
 * `serve` writes them to the host; a test, or a harness that drives the handlers of an app
 * without a terminal, writes them where it likes. There is one dispatch: `serve` uses this one.
 *
 * Three methods are the router's own: `pencere.log`, with which a page's `print` and `warn` reach the
 * program (§9.2), and `pencere.kept` and `pencere.keep`, with which a page leaves a value of its own
 * for when it starts again and asks for it. The router answers them, hands a line of the log to the
 * `log` handler if there is one, and never asks the app's `calls` for any of them. Every name that
 * begins with `pencere.` is reserved for the protocol, so an app's calls and topics may not use one.
 *
 * ```ts
 * const sent: unknown[] = [];
 * const router = createRouter({ calls: { list: () => ({ items: [] }) } }, (payload) => {
 *   sent.push(JSON.parse(payload));
 *   return true;
 * });
 * router.handle({ call: { id: 1, method: "list" } });
 * // later: sent is [{ response: { id: 1, result: { items: [] } } }]
 * ```
 */

import { toWire, unescapedLength } from "./json.js";
import {
  MAX_VIEW_MESSAGE,
  failurePayload,
  parseViewRequest,
  progressPayload,
  pushPayload,
  responsePayload,
} from "./messages.js";
import type { ViewRequest } from "./messages.js";
import { openOutside } from "./opening.js";
import { readStatus, readTitle } from "./status.js";
import type { Status } from "./status.js";
import { TAKE_TOPIC, takeKind } from "./take.js";
import type { Take, TakeKind } from "./take.js";

/** An error a handler ends a call or a subscription with: the view gets `code`, and `message` if there is one (§9.2). */
export class ViewError extends Error {
  /** A short name the view can act on. */
  readonly code: string;
  /** The words for the person, if the error was made with some. */
  readonly detail: string | undefined;

  constructor(code: string, message?: string) {
    super(message ?? code);
    this.name = "ViewError";
    this.code = code;
    this.detail = message;
  }
}

/** What a handler of a call is given besides the call's parameters. */
export interface CallContext {
  /** The method the view called. */
  readonly method: string;
  /**
   * Aborted when the view gives the call up with a `cancel` (§9.2) or when the view is over.
   * A handler that stops its work then need not answer: the answer would be ignored.
   */
  readonly signal: AbortSignal;
  /** Tells the view how far the call has got (§9.2). Ignored once the call is cancelled or answered. */
  progress(done: number, total?: number, note?: string): void;
}

/**
 * Answers a call of the view: returns the result (`undefined` and `null` answer `{}`, since a
 * result is never `null`) or throws a {@link ViewError}, or any error, which is
 * `{ code: "internal" }`. A returned `ViewError` is an error response too.
 */
export type CallHandler = (params: unknown, call: CallContext) => unknown;

/** What a handler of a topic is given to feed a subscription with. */
export interface Subscription {
  /** The topic the view subscribed to. */
  readonly topic: string;
  /** Aborted when the view cancels the subscription or is over. */
  readonly signal: AbortSignal;
  /**
   * Pushes a value to the view. `false` when it was not sent: the subscription is over, or the
   * message would be over 1 MiB (§9.3). `undefined` is pushed as `null`.
   */
  push(value: unknown): boolean;
}

/**
 * Feeds a subscription of the view. May return a function (or a promise of one) that runs when
 * the subscription ends — the view cancels it, or the view is over — to stop whatever feeds it.
 * Throwing ends the subscription with an error response.
 */
export type TopicHandler = (
  params: unknown,
  subscription: Subscription,
) => void | (() => void) | Promise<void | (() => void)>;

/**
 * A line a page printed with `print` or `warn`, as the program is given it. The view is untrusted
 * and the text is meant for a terminal or a file: every control character in it but the tab and
 * the line feed is written out as `\xNN` (two lowercase hex digits; ESC is `\x1b`), so that the
 * line cannot act on a terminal it is written to. It may span several lines.
 */
export interface LogLine {
  /** `warn` for a line of `warn`; `info` for any other. */
  readonly level: "info" | "warn";
  /** What the page printed, its arguments already joined by the page. */
  readonly text: string;
}

/** The prefix of the names the protocol keeps for itself (§9.2): the app's calls and topics do not begin with it. */
export const RESERVED_PREFIX = "pencere.";

/** The method a page's `print` and `warn` call (§9.2); the router answers it, never the app. */
export const LOG_METHOD = "pencere.log";

/** The method with which a page asks for the value it left, and for whether it is shown again after it failed (§9.2). */
export const KEPT_METHOD = "pencere.kept";

/** The method with which a page leaves a value to be given back when it starts again (§9.2). */
export const KEEP_METHOD = "pencere.keep";

/** The method with which a page names what its view shows, for the program to tell its terminal (§9.2). */
export const TITLE_METHOD = "pencere.title";

/** The method with which a page says what is being done, for the program to tell its terminal (§9.2). */
export const STATUS_METHOD = "pencere.status";

/** The method with which a page asks for a file to be opened in this machine's own application for it (§9.2). */
export const OPEN_METHOD = "pencere.open";

/** The greatest `id` a view can give a request (§9.2). */
const WIDEST_ID = Number.MAX_SAFE_INTEGER;

/** What a router is given to answer with. */
export interface RouterHandlers {
  /** The calls the view may make, by method. A method that is not here is answered `not-found`. */
  calls?: Readonly<Record<string, CallHandler>>;
  /** The subscriptions the view may make, by topic. A topic that is not here is answered `not-found`. */
  topics?: Readonly<Record<string, TopicHandler>>;
  /**
   * Takes a line the view printed (`print` and `warn` of a Lua page): see {@link LogLine}. It is
   * called from where the view's messages are read and has to return quickly. If there is none, the
   * line is dropped; the view is answered either way.
   */
  log?: (line: LogLine) => void;
  /**
   * Takes what the view shows as the page named it (`pencere.title`, §9.2): `undefined` asks the
   * program's name back. If there is none, the call is answered `not-found`.
   */
  onTitle?: (title: string | undefined) => void;
  /**
   * Takes what the page said is being done (`pencere.status`, §9.2): `undefined` takes back what
   * it said. If there is none, the call is answered `not-found`.
   */
  onStatus?: (status: Status | undefined) => void;
  /**
   * The kinds of thing the program takes while it runs (§10.9). With any, the router serves the
   * topic {@link TAKE_TOPIC} to the view and pushes what {@link Router.take} is given to it.
   */
  takes?: readonly TakeKind[];
}

/**
 * Writes a message of the program toward the view: the payload of a `msg`, as JSON text (§4.5).
 * `false` when it was not written (the view is gone); a message over 1 MiB is not offered.
 */
export type Send = (payload: string) => boolean;

/** The program's side of one view's requests. */
export interface Router {
  /**
   * Takes a message of the view: a `call`, a `subscribe` or a `cancel`, as the object the view
   * posted or as JSON text. The view is untrusted: anything else, or anything malformed, is ignored
   * (§9.2). `true` when it was one of the three.
   */
  handle(message: string | object): boolean;
  /**
   * The terminal hands the program `take` (§10.9): pushed at once to each subscription of the view
   * to {@link TAKE_TOPIC}, and kept, up to eight, for the first one when there is none. `false` when
   * it is of a kind the program did not say it takes.
   */
  take(take: Take): boolean;
  /**
   * The view that is shown next is the one the program shows again after the page failed (§9.8):
   * each of its `pencere.kept` says so, and the views after it do not.
   */
  afterFailure(): void;
  /**
   * The view is over: every call is cancelled, and every subscription is stopped and its cleanup run.
   * What the page left stays, and the next view has to ask for it again.
   */
  end(): void;
}

/** How many `take`s wait for the view's first subscription to {@link TAKE_TOPIC}. */
const MOST_WAITING_TAKES = 8;

/** A subscription of the view that runs. */
interface Subscribed {
  readonly controller: AbortController;
  /** What the topic's handler returned to stop whatever feeds it. */
  cleanup: (() => void) | undefined;
}

/** A handler by name, among the handlers the program gave; a name like `constructor` is no handler. */
function handlerOf<T>(
  handlers: Readonly<Record<string, T>> | undefined,
  name: string,
): T | undefined {
  return handlers !== undefined && Object.hasOwn(handlers, name) ? handlers[name] : undefined;
}

/** What an error that ended a call or a subscription tells the view. */
function failureOf(id: number, error: unknown): string {
  if (error instanceof ViewError) return failurePayload(id, error.code, error.detail);
  return failurePayload(id, "internal", error instanceof Error ? error.message : undefined);
}

/** Stops whatever feeds a subscription: what a handler returned. Its failure is not the view's. */
function stop(cleanup: () => void): void {
  try {
    cleanup();
  } catch {
    // The subscription is over either way.
  }
}

/** A control character (C0, DEL, C1) that is not the tab or the line feed. */
const CONTROL = /[^\P{Cc}\t\n]/gu;

/**
 * The text of a line the view printed, made safe to write to a terminal: each control character
 * except the tab and the line feed becomes `\xNN`, two lowercase hex digits of its code. Anything
 * else, such as `é` or an emoji, stays as it is.
 */
export function visibleControls(text: string): string {
  return text.replace(CONTROL, (c) => `\\x${c.charCodeAt(0).toString(16).padStart(2, "0")}`);
}

/**
 * The line a `pencere.log` call carries, or `undefined` for params that are not one: the view is
 * untrusted, so a `text` that is not a string is no line, and a `level` that is not `warn` is `info`.
 */
function logLineOf(params: unknown): LogLine | undefined {
  if (typeof params !== "object" || params === null || Array.isArray(params)) return undefined;
  const { text, level } = params as Record<string, unknown>;
  if (typeof text !== "string") return undefined;
  return { level: level === "warn" ? "warn" : "info", text: visibleControls(text) };
}

/**
 * Whether the keys of `table` are free of the reserved prefix.
 * @throws {TypeError} naming the first key that begins with `pencere.`.
 */
function checkTable(option: "calls" | "topics", table: unknown): void {
  if (typeof table !== "object" || table === null) return;
  for (const key of Object.getOwnPropertyNames(table))
    if (key.startsWith(RESERVED_PREFIX))
      throw new TypeError(
        `${option}["${key}"]: names that begin with "${RESERVED_PREFIX}" are reserved for the protocol; ` +
          `a program cannot give a call or a topic such a name`,
      );
}

/**
 * Refuses handlers that take a name the protocol reserves: a key of `calls` or `topics` that begins
 * with `pencere.` (§9.2), `pencere.log` included. `serve` and {@link createRouter} both ask this
 * before anything else, so that the mistake is the program's own, found when it starts and not when
 * a page calls.
 * @throws {TypeError} naming the key.
 */
export function checkReserved(handlers: Pick<RouterHandlers, "calls" | "topics">): void {
  checkTable("calls", handlers.calls);
  checkTable("topics", handlers.topics);
}

/**
 * The router of a program whose handlers are `handlers`, answering through `send`.
 * @throws {TypeError} for a call or a topic whose name begins with `pencere.`, which the protocol reserves.
 */
export function createRouter(handlers: RouterHandlers, send: Send): Router {
  checkReserved(handlers);
  const calls = new Map<number, AbortController>();
  const subs = new Map<number, Subscribed>();
  /** The subscriptions of the view to {@link TAKE_TOPIC}, by the view's number for them. */
  const takers = new Set<number>();
  /** What was handed to the program that no subscription to {@link TAKE_TOPIC} has had yet. */
  const waiting: Take[] = [];
  const takes = new Set<TakeKind>(handlers.takes ?? []);
  /** What the page left (§9.2): `null` until it leaves something, and it lasts as long as the router. */
  let kept: unknown = null;
  /** Whether the view shown now has asked for it: until it has, it cannot leave a value. */
  let asked = false;
  /** Whether the view shown now is the one shown again after the page failed. */
  let shownAgain = false;

  /** Writes a message toward the view; `false` when it was not (the view is gone, or it is over a message's limit). */
  const tell = (payload: string): boolean => {
    if (unescapedLength(payload) > MAX_VIEW_MESSAGE) return false;
    try {
      return send(payload);
    } catch {
      return false;
    }
  };

  /** The response that ends a call with `result`. */
  const answer = (id: number, result: unknown): void => {
    let payload: string;
    try {
      payload = responsePayload(id, result);
    } catch {
      payload = failurePayload(id, "internal", "the result cannot be written as JSON");
    }
    if (unescapedLength(payload) > MAX_VIEW_MESSAGE)
      payload = failurePayload(id, "message-too-long", "the result is over the limit of a message");
    tell(payload);
  };

  const stopSubscribed = (subscribed: Subscribed): void => {
    subscribed.controller.abort();
    const { cleanup } = subscribed;
    subscribed.cleanup = undefined;
    if (cleanup !== undefined) stop(cleanup);
  };

  /**
   * A line the page printed (§9.2): given to the program's `log`, if it has one, and answered `{}` at
   * once either way, so that a page whose program does not listen goes on printing. What `log` does
   * or fails at is not the view's business.
   */
  const log = (id: number, params: unknown): void => {
    const line = logLineOf(params);
    if (line !== undefined && handlers.log !== undefined) {
      try {
        handlers.log(line);
      } catch {
        // The line is lost; the conversation with the view goes on.
      }
    }
    answer(id, {});
  };

  /** What the page left, and `failed` for the view shown again after the page failed (§9.2). The view has asked from now on. */
  const keptAnswer = (id: number): void => {
    asked = true;
    answer(id, shownAgain ? { failed: true, value: kept } : { value: kept });
  };

  /** A value the page leaves (§9.2): left when the view has asked for what was left and the answer can carry it. */
  const keep = (id: number, params: unknown): void => {
    if (
      typeof params !== "object" ||
      params === null ||
      Array.isArray(params) ||
      !Object.hasOwn(params, "value")
    ) {
      tell(failurePayload(id, "bad-params", "there is no `value` to keep"));
      return;
    }
    if (!asked) {
      tell(
        failurePayload(
          id,
          "not-read",
          "this view has not asked for what was kept (`pencere.kept`) yet",
        ),
      );
      return;
    }
    const value = (params as { value: unknown }).value;
    // The widest answer it can be given in: with `failed`, and the greatest `id` a view can use.
    const widest = responsePayload(WIDEST_ID, { value, failed: true });
    if (unescapedLength(widest) > MAX_VIEW_MESSAGE) {
      tell(failurePayload(id, "message-too-long", "the value is over what an answer can carry"));
      return;
    }
    kept = value;
    answer(id, {});
  };

  const call = (request: Extract<ViewRequest, { type: "call" }>): void => {
    const { id } = request;
    // An id that is out is not used again; a view that does is not following §9.2.
    if (calls.has(id) || subs.has(id)) return;
    if (request.method === LOG_METHOD) {
      log(id, request.params);
      return;
    }
    if (request.method === TITLE_METHOD && handlers.onTitle !== undefined) {
      const said = readTitle(request.params);
      if (said !== undefined) handlers.onTitle(said.title);
      answer(id, {});
      return;
    }
    if (request.method === STATUS_METHOD && handlers.onStatus !== undefined) {
      const said = readStatus(request.params);
      if (said !== undefined) handlers.onStatus(said.status);
      answer(id, {});
      return;
    }
    if (request.method === OPEN_METHOD) {
      void openOutside(request.params).then((refused) => {
        if (refused === undefined) answer(id, {});
        else tell(failurePayload(id, refused.code, refused.message));
      });
      return;
    }
    if (request.method === KEPT_METHOD) {
      keptAnswer(id);
      return;
    }
    if (request.method === KEEP_METHOD) {
      keep(id, request.params);
      return;
    }
    const handler = handlerOf(handlers.calls, request.method);
    if (handler === undefined) {
      tell(failurePayload(id, "not-found", "there is nothing to call by that name"));
      return;
    }
    const controller = new AbortController();
    calls.set(id, controller);
    const context: CallContext = {
      method: request.method,
      signal: controller.signal,
      progress: (done, total, note) => {
        if (controller.signal.aborted) return;
        if (!Number.isFinite(done) || (total !== undefined && !Number.isFinite(total))) return;
        tell(progressPayload(id, done, total, note));
      },
    };
    void (async () => {
      try {
        const result = await handler(request.params, context);
        // Cancelled, or the view is over: the answer would be ignored.
        if (controller.signal.aborted) return;
        calls.delete(id);
        if (result instanceof ViewError) tell(failureOf(id, result));
        else answer(id, result);
      } catch (error) {
        if (controller.signal.aborted) return;
        calls.delete(id);
        tell(failureOf(id, error));
      }
    })();
  };

  const subscribe = (request: Extract<ViewRequest, { type: "subscribe" }>): void => {
    const { id, topic } = request;
    if (calls.has(id) || subs.has(id)) return;
    if (topic === TAKE_TOPIC && takes.size > 0) {
      subs.set(id, { controller: new AbortController(), cleanup: undefined });
      takers.add(id);
      for (const take of waiting.splice(0)) tell(pushPayload(id, take));
      return;
    }
    const handler = handlerOf(handlers.topics, topic);
    if (handler === undefined) {
      tell(failurePayload(id, "not-found", "there is nothing to subscribe to by that name"));
      return;
    }
    const controller = new AbortController();
    const subscribed: Subscribed = { controller, cleanup: undefined };
    subs.set(id, subscribed);
    const subscription: Subscription = {
      topic,
      signal: controller.signal,
      push: (value) => {
        if (controller.signal.aborted) return false;
        let payload: string;
        try {
          payload = pushPayload(id, value);
        } catch {
          return false;
        }
        return tell(payload);
      },
    };
    void (async () => {
      try {
        const cleanup = await handler(request.params, subscription);
        if (typeof cleanup !== "function") return;
        // Cancelled while the handler started: what feeds the subscription stops at once.
        if (controller.signal.aborted) stop(cleanup);
        else subscribed.cleanup = cleanup;
      } catch (error) {
        if (controller.signal.aborted) return;
        subs.delete(id);
        controller.abort();
        tell(failureOf(id, error));
      }
    })();
  };

  /** The view gives up a call that is out, or ends a subscription; an id that is not out changes nothing (§9.2). */
  const cancel = (id: number): void => {
    const pending = calls.get(id);
    if (pending !== undefined) {
      calls.delete(id);
      pending.abort();
      return;
    }
    const subscribed = subs.get(id);
    if (subscribed === undefined) return;
    subs.delete(id);
    takers.delete(id);
    stopSubscribed(subscribed);
  };

  return {
    handle(message) {
      const request = parseViewRequest(typeof message === "string" ? message : toWire(message));
      if (request === undefined) return false;
      switch (request.type) {
        case "call":
          call(request);
          break;
        case "subscribe":
          subscribe(request);
          break;
        case "cancel":
          cancel(request.id);
          break;
      }
      return true;
    },

    take(take) {
      if (!takes.has(takeKind(take))) return false;
      // Heard where it was written; where it was not, it waits for the next subscription.
      let heard = false;
      for (const id of takers) heard = tell(pushPayload(id, take)) || heard;
      if (!heard) {
        if (waiting.length === MOST_WAITING_TAKES) waiting.shift();
        waiting.push(take);
      }
      return true;
    },

    afterFailure() {
      shownAgain = true;
    },

    end() {
      asked = false;
      shownAgain = false;
      const pending = [...calls.values()];
      const subscribed = [...subs.values()];
      calls.clear();
      subs.clear();
      takers.clear();
      waiting.length = 0;
      for (const call of pending) call.abort();
      for (const one of subscribed) stopSubscribed(one);
    },
  };
}
