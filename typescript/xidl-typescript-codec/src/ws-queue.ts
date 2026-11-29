interface QueueWaiter<T> {
  resolve(value: T | null): void;
  reject(error: unknown): void;
}

/** FIFO message pump shared by client and server WebSocket sessions. */
export class WsMessageQueue<T> {
  private readonly values: T[] = [];
  private readonly waiters: QueueWaiter<T>[] = [];
  private closed = false;
  private failed = false;
  private failure: unknown;

  push(value: T): void {
    if (this.closed || this.failed) return;
    const waiter = this.waiters.shift();
    if (waiter) {
      waiter.resolve(value);
    } else {
      this.values.push(value);
    }
  }

  close(): void {
    if (this.closed || this.failed) return;
    this.closed = true;
    for (const waiter of this.waiters.splice(0)) {
      waiter.resolve(null);
    }
  }

  fail(error: unknown): void {
    if (this.closed || this.failed) return;
    this.failed = true;
    this.failure = error;
    this.values.length = 0;
    for (const waiter of this.waiters.splice(0)) {
      waiter.reject(error);
    }
  }

  read(): Promise<T | null> {
    if (this.values.length > 0) {
      return Promise.resolve(this.values.shift() as T);
    }
    if (this.failed) {
      return Promise.reject(this.failure);
    }
    if (this.closed) {
      return Promise.resolve(null);
    }
    return new Promise<T | null>((resolve, reject) => {
      this.waiters.push({ reject, resolve });
    });
  }
}
