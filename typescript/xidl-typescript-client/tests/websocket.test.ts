import assert from 'node:assert/strict';
import test from 'node:test';

import {
  openWsBidiClient,
  type WebSocketLike,
  type WsBidiSession,
} from '../src/index.js';

class FakeWebSocket implements WebSocketLike {
  readonly sent: string[] = [];
  protocol = 'xidl-test';
  readyState = 1;

  private readonly listeners = new Map<
    string,
    Array<(event: unknown) => void>
  >();

  addEventListener(type: string, listener: (event: unknown) => void): void {
    const listeners = this.listeners.get(type) ?? [];
    listeners.push(listener);
    this.listeners.set(type, listeners);
  }

  close(): void {
    this.emit('close', {});
  }

  emit(type: string, event: unknown): void {
    for (const listener of this.listeners.get(type) ?? []) {
      listener(event);
    }
  }

  send(data: string): void {
    this.sent.push(data);
  }
}

async function connect<TIn, TOut>(): Promise<{
  session: WsBidiSession<TIn, TOut>;
  socket: FakeWebSocket;
}> {
  const socket = new FakeWebSocket();
  const pending = openWsBidiClient<TIn, TOut>('ws://test', {
    connect: () => socket,
  });
  socket.emit('open', {});
  return { session: await pending, socket };
}

test('WebSocket JSON parse errors reject the current and future receives', async () => {
  const { session, socket } = await connect<unknown, unknown>();
  const pending = session.recv();
  socket.emit('message', { data: '{invalid' });

  await assert.rejects(pending, SyntaxError);
  await assert.rejects(session.recv(), SyntaxError);
});

test('post-handshake WebSocket errors reject a waiting receive', async () => {
  const { session, socket } = await connect<unknown, unknown>();
  const pending = session.recv();
  const failure = new Error('socket failed');
  socket.emit('error', failure);

  await assert.rejects(pending, error => error === failure);
  await assert.rejects(session.recv(), error => error === failure);
});

test('queued WebSocket receives are served in order', async () => {
  const { session, socket } = await connect<unknown, { id: number }>();
  const first = session.recv();
  const second = session.recv();
  socket.emit('message', { data: '{"id":1}' });
  socket.emit('message', { data: '{"id":2}' });

  assert.deepEqual(await first, { id: 1 });
  assert.deepEqual(await second, { id: 2 });
});
