import { StreamInterruptedError } from 'xidl-typescript-codec';
import type { ProtocolError, TypedErrorResponse } from './types.ts';

/** An application-side helper for producing an HTTP response at the host boundary. */
export class XidlServerError extends Error {
  readonly code: number;
  readonly msg: string;
  readonly headers?: Record<string, string>;

  constructor(code: number, msg: string, headers?: Record<string, string>) {
    super(msg);
    this.code = code;
    this.msg = msg;
    this.headers = headers;
  }
}

/** Identifies a rejection produced while interpreting an incoming request. */
export class RequestFailure extends Error {
  constructor(
    readonly code: 400 | 406 | 415,
    message: string,
    readonly detail?: readonly unknown[],
  ) {
    super(message);
  }

  static from(error: unknown): RequestFailure | ProducerFailure | undefined {
    if (error instanceof RequestFailure || error instanceof ProducerFailure) {
      return error;
    }
    if (error instanceof RequestStreamFailure) {
      return error.failure;
    }
    return undefined;
  }

  toProtocolError(): ProtocolError {
    const { code, message, detail } = this;
    switch (code) {
      case 400:
        return {
          kind: 'bad_request',
          message,
          status: code,
          ...(detail === undefined ? {} : { detail }),
        };
      case 406:
        return { kind: 'not_acceptable', message, status: code };
      case 415:
        return { kind: 'unsupported_media_type', message, status: code };
    }
  }

  response(): Response {
    return Response.json(
      {
        code: this.code,
        msg: this.message,
        ...(this.detail === undefined ? {} : { detail: this.detail }),
      },
      { status: this.code },
    );
  }
}

/** A valid NDJSON error frame carries the producer's own status. */
export class ProducerFailure extends StreamInterruptedError {
  constructor(private readonly status: number) {
    super('NDJSON producer failed');
  }

  response(): Response {
    const code = this.status >= 400 ? this.status : 400;
    return Response.json({ code, msg: this.message }, { status: code });
  }
}

/** An NDJSON request failed while the service was reading its input stream. */
export class RequestStreamFailure extends StreamInterruptedError {
  constructor(readonly failure: RequestFailure) {
    super(failure.message);
  }
}

/** The service result failed its declared response schema. */
export class ResponseValidationError extends Error {
  constructor(readonly issues: readonly unknown[]) {
    super('invalid response');
    this.name = 'ResponseValidationError';
  }
}

export function declaredErrorResponse(error: TypedErrorResponse): Response {
  return new Response(
    error.body === undefined ? null : JSON.stringify(error.body),
    { headers: error.headers, status: error.status },
  );
}
