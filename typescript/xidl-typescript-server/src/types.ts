import type { XidlSchema } from 'xidl-typescript-codec';
import type { ServerSchema } from './validation.ts';

export type Awaitable<T> = T | Promise<T>;

export type RouteParams = Record<string, string | string[] | undefined>;

export interface HttpCodec {
  encode?: (value: unknown, schema?: XidlSchema) => BodyInit | null;
  decode?: <T>(response: Response, schema?: XidlSchema) => Promise<T>;
}

export interface SecurityRequirement {
  kind: string;
  location?: string;
  name?: string;
  realm?: string;
}

export interface ValueBinding {
  key: string;
  multi: boolean;
  wireName: string;
}

/** Request bindings retain logical optionality when wire occurrences are absent. */
export interface RequestValueBinding extends ValueBinding {
  optional: boolean;
}

export interface PathBinding extends ValueBinding {
  catchAll: boolean;
  parameter: string;
}

export type MultipartPartKind =
  | 'binary'
  | 'binary_list'
  | 'text'
  | 'text_list'
  | 'json';

export interface BodyField {
  key: string;
  optional?: boolean;
  partKind?: MultipartPartKind;
  wireName: string;
}

export interface RequestBodySpec {
  contentType: string;
  fields: BodyField[];
  kind: 'none' | 'value' | 'stream';
  schema?: ServerSchema;
  singleKey?: string;
}

export interface OperationRequestSpec {
  args: string[];
  body: RequestBodySpec;
  cookies: RequestValueBinding[];
  headers: RequestValueBinding[];
  kind: 'none' | 'object' | 'stream';
  path: PathBinding[];
  query: RequestValueBinding[];
  schema?: ServerSchema;
}

/** One negotiated representation of an `@http` union response. */
export interface ResponseRepresentation {
  contentType: string;
  kind: string;
  schema?: ServerSchema;
}

export interface OperationResponseSpec {
  /** Successful status selected by the IDL compiler. */
  status: number;
  bodyFields: BodyField[];
  bodyMode: 'none' | 'object' | 'return';
  contentType: string;
  cookies: ValueBinding[];
  headers: ValueBinding[];
  /** Fixed contract headers applied to every response of this operation. */
  fixedHeaders?: Readonly<Record<string, string>>;
  schema?: ServerSchema;
  stream: boolean;
  streamSchema?: ServerSchema;
  /** Non-empty for `@http` union responses (content negotiation). */
  representations?: ResponseRepresentation[];
}

/**
 * A `raises(...)` exception matched and serialized by generated code.
 */
export interface TypedErrorResponse {
  status: number;
  headers?: Headers;
  body?: unknown;
}

export interface OperationDescriptor<
  TService,
  THandler extends keyof TService = keyof TService,
> {
  handler: THandler;
  method: string;
  path: string;
  paths?: string[];
  request: OperationRequestSpec;
  response: OperationResponseSpec;
  security: SecurityRequirement[];
  /** Matches thrown typed exceptions; first match wins. */
  errors?: {
    match: (error: unknown) => TypedErrorResponse | undefined;
  };
}

export { defineOperation } from './operation.js';

export interface ServerContext {
  operation: {
    handler: PropertyKey;
    method: string;
    path: string;
  };
  params: Readonly<RouteParams>;
  request: Request;
}

/**
 * A rejection from HTTP routing or request decoding, before application error
 * handling. A declared raises(...) response may use the same status.
 */
export type ProtocolError =
  | { kind: 'bad_request'; status: 400; message: string; detail?: unknown }
  | { kind: 'not_found'; status: 404; message: string }
  | {
      kind: 'method_not_allowed';
      status: 405;
      allowedMethods: readonly string[];
      message: string;
    }
  | { kind: 'not_acceptable'; status: 406; message: string }
  | { kind: 'unsupported_media_type'; status: 415; message: string };

export interface ServerOptions {
  authorize?: (
    request: Request,
    requirements: SecurityRequirement[],
    context: ServerContext,
  ) => Awaitable<void>;
  codecs?: Record<string, HttpCodec>;
  /** Replace a framework rejection. Operation fixed headers and version Vary still apply. */
  onProtocolError?: (
    error: ProtocolError,
    request: Request,
  ) => Awaitable<Response>;
}

export interface NextRouteContext {
  params: Promise<RouteParams>;
}

export type NextRouteHandler = (
  request: Request,
  context: NextRouteContext,
) => Promise<Response>;

export type WebHandler = (request: Request) => Promise<Response>;
