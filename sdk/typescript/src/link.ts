/**
 * The program's end of the stream: the bytes the host writes into the tty's
 * input are read, frame by frame, from one reader; the bytes the program writes
 * are framed and queued in order, each message whole.
 */

import { latin1Bytes, utf8Bytes } from "./bytes.js";
import { Ids, StreamDecoder, encode } from "./frame.js";
import type { DecodeError, DecodeEvent, Message, Outgoing, Split } from "./frame.js";
import { below, type Word } from "./status.js";

/** What the program reads: its stdin. */
export interface Input {
  readonly isTTY?: boolean | undefined;
  on(event: "data", listener: (chunk: Uint8Array | string) => void): unknown;
  removeListener(event: "data", listener: (chunk: Uint8Array | string) => void): unknown;
  resume(): unknown;
  pause(): unknown;
}

/** What the program writes: its stdout. */
export interface Output {
  readonly isTTY?: boolean | undefined;
  write(chunk: Uint8Array | string, callback?: (error?: Error | null) => void): unknown;
  on?(event: "error", listener: (error: Error) => void): unknown;
  removeListener?(event: "error", listener: (error: Error) => void): unknown;
}

/**
 * Finds the terminal's answer to `CSI c` in what is not a frame: `ESC [ ? ... c`
 * with digits and semicolons between (specification §5.3).
 */
export class ReplyScanner {
  /** 0 nothing, 1 after ESC, 2 after ESC [, 3 inside the parameters. */
  #state = 0;

  /** Takes the next byte; `true` when it ends a reply. */
  feed(byte: number): boolean {
    switch (this.#state) {
      case 1:
        if (byte === 0x5b) {
          this.#state = 2;
          return false;
        }
        break;
      case 2:
        if (byte === 0x3f) {
          this.#state = 3;
          return false;
        }
        break;
      case 3:
        if ((byte >= 0x30 && byte <= 0x39) || byte === 0x3b) return false;
        if (byte === 0x63) {
          this.#state = 0;
          return true;
        }
        break;
    }
    this.#state = byte === 0x1b ? 1 : 0;
    return false;
  }
}

/** What the link reports. */
export interface LinkHandlers {
  /** A message of the host, whole. */
  message(message: Message): void;
  /** The terminal answered `CSI c`. */
  reply(): void;
  /** A frame or a message of the host was dropped (§4.7). */
  dropped?(error: DecodeError): void;
}

/** A word that waits to be written ({@link Link.say}). */
interface Queued {
  tag: Word["tag"];
  bytes: Uint8Array;
}

/** A message that was queued: its id, and the moment it has been written. */
export interface Sent {
  readonly id: number;
  readonly written: Promise<void>;
}

/** One reader and one ordered writer on the program's tty. */
export class Link {
  readonly #input: Input;
  readonly #output: Output;
  readonly #handlers: LinkHandlers;
  readonly #ids = new Ids();
  readonly #scanner = new ReplyScanner();
  readonly #decoder: StreamDecoder;
  #queue: Promise<void> = Promise.resolve();
  #running = false;
  #stopped = false;
  #muted = false;
  #failure: Error | undefined;

  readonly #onData = (chunk: Uint8Array | string): void => {
    if (!this.#running) return;
    const bytes = typeof chunk === "string" ? latin1Bytes(chunk) : chunk;
    this.#decoder.feed(bytes, (event) => this.#event(event));
  };

  readonly #onError = (error: Error): void => {
    this.#failure = error;
  };

  constructor(input: Input, output: Output, handlers: LinkHandlers) {
    this.#input = input;
    this.#output = output;
    this.#handlers = handlers;
    this.#decoder = new StreamDecoder("to-program", {
      noise: (byte) => {
        if (this.#running && this.#scanner.feed(byte)) this.#handlers.reply();
      },
    });
  }

  #event(event: DecodeEvent): void {
    if (!this.#running) return;
    if (event.type === "message") this.#handlers.message(event.message);
    else this.#handlers.dropped?.(event.error);
  }

  /** The error the output last reported, if any: a tty that is gone. */
  get failure(): Error | undefined {
    return this.#failure;
  }

  /**
   * Takes bytes the caller read from the input itself, as if they had come as data: for a program
   * that reads the tty without the event loop, where nothing runs after it (an `exit` handler).
   */
  feed(bytes: Uint8Array): void {
    this.#onData(bytes);
  }

  /** Starts reading the input and watching the output. */
  start(): void {
    if (this.#running) return;
    this.#running = true;
    this.#output.on?.("error", this.#onError);
    this.#input.on("data", this.#onData);
    this.#input.resume();
  }

  /**
   * Stops reading: nothing more is delivered, and the input is left paused. What
   * was queued and has not begun to be written is dropped: a program that stops
   * is giving the terminal back, and a frame written after that would land on the
   * screen it was just given.
   */
  stop(): void {
    this.#stopped = true;
    if (!this.#running) return;
    this.#running = false;
    this.#input.removeListener("data", this.#onData);
    this.#input.pause();
    this.#output.removeListener?.("error", this.#onError);
  }

  /**
   * Stops writing what is queued, and anything queued from now on, while reading goes on: the
   * program has ended its view and waits for the host's last word (§10.3). {@link Link.sendNow} and
   * {@link Link.writeNow} still write.
   */
  mute(): void {
    this.#muted = true;
  }

  /**
   * Queues a message toward the host. Its frames are written together, and after
   * everything queued before it.
   *
   * @throws {WriteError} for a message that does not follow the wire; nothing is queued.
   */
  send(
    kind: string,
    payload: string,
    params: {
      re?: number;
      digest?: string;
      handle?: string;
      offset?: number;
      end?: boolean;
      split?: Split;
    } = {},
  ): Sent {
    const id = this.#ids.next();
    const message: Outgoing = {
      kind,
      id,
      payload,
      ...(params.re === undefined ? {} : { re: params.re }),
      ...(params.digest === undefined ? {} : { digest: params.digest }),
      ...(params.handle === undefined ? {} : { handle: params.handle }),
      ...(params.offset === undefined ? {} : { offset: params.offset }),
      ...(params.end === true ? { end: true } : {}),
    };
    const bytes = encode("to-host", message, params.split ?? "fill");
    return { id, written: this.#write(bytes) };
  }

  /** The words of the program that wait to be written, by what they are about. */
  readonly #words = new Map<string, Queued>();
  /** In the order they were queued, for {@link Link.writeWords}. */
  readonly #unwritten = new Set<Queued>();
  #titleSaved = false;

  /**
   * Queues a word of what the program says of itself (§7.3): between two frames, never inside one.
   * A newer word takes the place of one of the same that still waits, and a clear takes what was to
   * be said of its records. A muted link writes it still: it is the terminal's and no message of
   * the view, and what the program said last (a result) is to arrive.
   */
  say(word: Word): void {
    const queued: Queued = { tag: word.tag, bytes: utf8Bytes(word.text) };
    if (word.tag === "title" || word.tag === "status" || word.tag === "resume") {
      const slot = `${word.tag}:${word.id}`;
      const held = this.#words.get(slot);
      if (held !== undefined) {
        held.bytes = queued.bytes;
        return;
      }
      this.#words.set(slot, queued);
    } else if (word.tag !== "save") {
      for (const [slot, held] of this.#words) {
        const taken =
          word.tag === "restore"
            ? held.tag === "title"
            : held.tag === "status" &&
              (slot === `status:${word.id}` || below(slot.slice("status:".length), word.id));
        if (!taken) continue;
        this.#words.delete(slot);
        this.#unwritten.delete(held);
      }
    }
    this.#unwritten.add(queued);
    const written = this.#queue.then(
      () => new Promise<void>((resolve) => this.#writeWord(queued, resolve)),
    );
    this.#queue = written;
  }

  /** What waits is said before what is queued from here on: the words that come after an `open`. */
  holdOrder(): void {
    this.#words.clear();
  }

  /** Writes the words that wait, at once: for a program that gives the terminal back now. */
  writeWords(): void {
    for (const queued of this.#unwritten) this.#writeWord(queued, () => {});
  }

  /** Whether the terminal holds a title of ours on its stack, which the way out pops; told once. */
  takeSavedTitle(): boolean {
    const saved = this.#titleSaved;
    this.#titleSaved = false;
    return saved;
  }

  #writeWord(queued: Queued, done: () => void): void {
    // Not waiting any more: written already, or taken out by a newer one.
    if (this.#stopped || !this.#unwritten.delete(queued)) {
      done();
      return;
    }
    for (const [slot, held] of this.#words) if (held === queued) this.#words.delete(slot);
    // From its first byte on, the way out owes what this word did.
    if (queued.tag === "save") this.#titleSaved = true;
    else if (queued.tag === "restore") this.#titleSaved = false;
    this.#put(queued.bytes, done);
  }

  /** Queues bytes that are not a frame (an escape sequence), after everything queued before. */
  raw(text: string): Promise<void> {
    return this.#write(latin1Bytes(text));
  }

  /**
   * Writes now, ahead of what is queued and without waiting for the write to end:
   * for a program that is leaving and will not run another turn. A tty's output
   * is synchronous on POSIX, so what is written here is written when this returns.
   */
  writeNow(text: string): void {
    this.#output.write(latin1Bytes(text), (error) => {
      if (error) this.#failure = error;
    });
  }

  /**
   * Writes a message now, like {@link Link.writeNow}: the `bye` of a program that
   * is leaving. It has the next id, as any message has, and the id is returned.
   */
  sendNow(kind: string, payload: string): number {
    const id = this.#ids.next();
    const bytes = encode("to-host", { kind, id, payload });
    this.#output.write(bytes, (error) => {
      if (error) this.#failure = error;
    });
    return id;
  }

  /** Resolves when everything queued so far has been written. */
  flush(): Promise<void> {
    return this.#queue;
  }

  #write(bytes: Uint8Array): Promise<void> {
    const written = this.#queue.then(
      () =>
        new Promise<void>((resolve) => {
          if (this.#stopped || this.#muted) {
            resolve();
            return;
          }
          this.#put(bytes, resolve);
        }),
    );
    this.#queue = written;
    return written;
  }

  // A write to a stream that is gone may throw as well as report: neither is thrown at the
  // program, and the queue goes on to its end.
  #put(bytes: Uint8Array, done: () => void): void {
    try {
      this.#output.write(bytes, (error) => {
        if (error) this.#failure = error;
        done();
      });
    } catch (error) {
      this.#failure = error instanceof Error ? error : new Error(String(error));
      done();
    }
  }
}
