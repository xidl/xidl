import type { XidlSchema } from 'xidl-typescript-codec';

export type FetchLike = (
  input: RequestInfo | URL,
  init?: RequestInit & { duplex?: 'half' },
) => Promise<Response>;

export interface HttpCodec {
  encode?: (value: unknown, schema?: XidlSchema) => BodyInit | null;
  decode?: <T>(resp: Response, schema?: XidlSchema) => Promise<T>;
}

export type ClientAuth =
  | { kind: 'basic'; username: string; password: string }
  | { kind: 'bearer'; token: string }
  | { kind: 'api_key'; value: string; name?: string; location?: string };

export interface ClientOptions {
  fetch?: FetchLike;
  headers?: Record<string, string>;
  auth?: ClientAuth;
  codecs?: Record<string, HttpCodec>;
}

export interface SecurityRequirement {
  kind: string;
  location?: string;
  name?: string;
  realm?: string;
}

export interface ResponseValueSpec {
  decode?: (value: string) => unknown;
  name: string;
  key: string;
  optional: boolean;
  isMulti: boolean;
}

export type MultipartPartKind =
  | 'binary'
  | 'binary_list'
  | 'text'
  | 'text_list'
  | 'json';

export interface MultipartFieldSpec {
  wireName: string;
  key: string;
  partKind: MultipartPartKind;
  optional?: boolean;
  schema?: XidlSchema;
}
