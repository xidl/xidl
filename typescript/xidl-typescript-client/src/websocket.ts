import {
  deserialize,
  serialize,
  WsMessageQueue,
  type XidlSchema,
} from 'xidl-typescript-codec';

/** One application message equals one WebSocket Text frame (JSON codec). */
export interface WsBidiSession<TIn, TOut> {
  send(value: TIn): Promise<void>;
  recv(): Promise<TOut | null>;
  close(code?: number, reason?: string): Promise<void>;
  readonly subprotocol: string | null;
}

/** Handshake transport for environments that can send custom HTTP headers. */
export interface WebSocketConnectRequest {
  url: string;
  protocols?: string[];
  headers: Record<string, string>;
}

/** Options shared by browser constructors and header-capable transports. */
export interface OpenWsOptions {
  headers?: Record<string, string>;
  connect?: (request: WebSocketConnectRequest) => WebSocketLike;
  subprotocol?: string;
  protocols?: string[];
  WebSocketImpl?: typeof WebSocket;
  inSchema?: XidlSchema;
  outSchema?: XidlSchema;
}

/** The event and message operations used by a generated WebSocket client. */
export interface WebSocketLike {
  send(data: string): void;
  close(code?: number, reason?: string): void;
  addEventListener(type: string, listener: (event: unknown) => void): void;
  readyState: number;
  protocol: string;
}

function resolveWebSocketCtor(options?: OpenWsOptions): typeof WebSocket {
  if (options?.WebSocketImpl) {
    return options.WebSocketImpl;
  }
  const global = globalThis as { WebSocket?: typeof WebSocket };
  if (!global.WebSocket) {
    throw new Error('WebSocket is not available; pass options.WebSocketImpl');
  }
  return global.WebSocket;
}

function transportError(event: unknown): Error {
  return event instanceof Error
    ? event
    : new Error('websocket transport error');
}

/** Open a typed full-duplex WebSocket session to `url`. */
export async function openWsBidiClient<TIn, TOut>(
  url: string,
  options?: OpenWsOptions,
): Promise<WsBidiSession<TIn, TOut>> {
  const protocols =
    options?.protocols ??
    (options?.subprotocol ? [options.subprotocol] : undefined);
  let ws: WebSocketLike;
  if (options?.connect) {
    ws = options.connect({ headers: options.headers ?? {}, protocols, url });
  } else {
    // Browser WebSocket constructors cannot send custom headers or cookies.
    const Ctor = resolveWebSocketCtor(options);
    ws = protocols?.length ? new Ctor(url, protocols) : new Ctor(url);
  }
  await new Promise<void>((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error('websocket connect timeout')),
      15000,
    );
    ws.addEventListener('open', () => {
      clearTimeout(timer);
      resolve();
    });
    ws.addEventListener('error', (event: unknown) => {
      clearTimeout(timer);
      reject(transportError(event));
    });
  });

  const messages = new WsMessageQueue<TOut>();
  ws.addEventListener('message', event => {
    try {
      const data = (event as { data?: unknown }).data;
      const raw = typeof data === 'string' ? data : String(data);
      const parsed = JSON.parse(raw);
      messages.push(
        (options?.outSchema
          ? deserialize(parsed, options.outSchema)
          : parsed) as TOut,
      );
    } catch (error) {
      messages.fail(error);
    }
  });
  ws.addEventListener('error', event => {
    messages.fail(transportError(event));
  });
  ws.addEventListener('close', () => {
    messages.close();
  });

  return {
    async close(code = 1000, reason = '') {
      ws.close(code, reason);
    },
    async recv() {
      return messages.read();
    },
    async send(value: TIn) {
      const payload = options?.inSchema
        ? serialize(value, options.inSchema)
        : value;
      ws.send(JSON.stringify(payload));
    },
    subprotocol: ws.protocol || null,
  };
}
