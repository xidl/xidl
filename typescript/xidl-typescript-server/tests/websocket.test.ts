import assert from 'node:assert/strict';
import test from 'node:test';

import { type WsLikeSocket, wrapWsBidiServer } from '../src/index.js';

class FakeSocket implements WsLikeSocket {
  readonly sent: string[] = [];

  private readonly listeners = new Map<
    string,
    Array<(...args: unknown[]) => void>
  >();

  close(): void {
    this.emit('close');
  }

  emit(type: string, ...args: unknown[]): void {
    for (const listener of this.listeners.get(type) ?? []) {
      listener(...args);
    }
  }

  on(type: string, listener: (...args: unknown[]) => void): void {
    const listeners = this.listeners.get(type) ?? [];
    listeners.push(listener);
    this.listeners.set(type, listeners);
  }

  send(data: string): void {
    this.sent.push(data);
  }
}

test('server WebSocket JSON parse errors reject the current and future reads', async () => {
  const socket = new FakeSocket();
  const session = wrapWsBidiServer<unknown, unknown>(socket);
  const pending = session.read();
  socket.emit('message', '{invalid');

  await assert.rejects(pending, SyntaxError);
  await assert.rejects(session.read(), SyntaxError);
});

test('server WebSocket errors reject waiting reads', async () => {
  const socket = new FakeSocket();
  const session = wrapWsBidiServer<unknown, unknown>(socket);
  const pending = session.read();
  const failure = new Error('socket failed');
  socket.emit('error', failure);

  await assert.rejects(pending, error => error === failure);
  await assert.rejects(session.read(), error => error === failure);
});

test('server WebSocket reads support queued waiters', async () => {
  const socket = new FakeSocket();
  const session = wrapWsBidiServer<{ id: number }, unknown>(socket);
  const first = session.read();
  const second = session.read();
  socket.emit('message', '{"id":1}');
  socket.emit('message', '{"id":2}');

  assert.deepEqual(await first, { id: 1 });
  assert.deepEqual(await second, { id: 2 });
});
