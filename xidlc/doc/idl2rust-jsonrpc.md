# IDL4 to Rust JSON-RPC mapping

This document describes xidlc’s Rust JSON-RPC generator (`rust-jsonrpc`). It
projects IDL modules and interfaces via `jsonrpc_hir` and forwards non-interface
data definitions to the Rust generator.

## General

- Only `module` and `interface` definitions are rendered by `rust-jsonrpc`;
  structs, enums, unions, typedefs, and constants are forwarded to the Rust
  generator.
- IDL modules map to Rust `pub mod` blocks of the same name.
- Interface forward declarations (`interface Foo;`) are ignored during code
  generation.
- Method names use the raw IDL identifier for the JSON-RPC wire method name and
  the Rust-escaped identifier for the Rust trait method.
- Fully-qualified JSON-RPC wire method names are
  `module_path.join(".") + "." + interface + "." + method`.

## Type Mapping

- `any`, `object`, and `valuebase` map to `serde_json::Value`.
- `sequence<T>` maps to `Vec<T>` (or `::xidl_jsonrpc::BoundedVec<T, N>` when
  bounded).
- `map<K, V>` maps to `::std::collections::BTreeMap<K, V>` (or
  `::xidl_jsonrpc::BoundedMap<K, V, N>` when bounded).
- `string` / `wstring` map to `String` (or `::xidl_jsonrpc::BoundedString<N>`
  when bounded).
- `fixed` and floating-point types map to `f64`.
- Other scalar and enum mappings follow `idl2rust.md`.
- `@optional` parameters and output fields map to `Option<T>` with
  `#[serde(default, skip_serializing_if = "Option::is_none")]`.

## Parameter Directions and Return Shapes

- Input fields (`in` and `inout`) become trait parameters and fields of the
  generated `<Interface><Method>Params` struct.
- Output fields (return value plus `out` and `inout` parameters):
  - No outputs (`void` with no `out`/`inout`) ->
    `Result<(), xidl_jsonrpc::Error>` (wire result `{}`).
  - Single return value or single `out` parameter ->
    `Result<T, xidl_jsonrpc::Error>` wrapped in `<Interface><Method>Result` on
    the wire.
  - Multiple outputs ->
    `Result<<Interface><Method>Result, xidl_jsonrpc::Error>`.

## Interfaces and Generated Types

Each IDL interface produces:

- An `#[async_trait::async_trait]` Rust trait with methods returning
  `Result<Ret, xidl_jsonrpc::Error>`.
- A server wrapper `<Interface>Server<T>` implementing `xidl_jsonrpc::Handler`
  (including `accepts_method`, `accepts_bidi`, `validate_bidi`, and
  `handle_bidi`).
- A client wrapper `<Interface>Client<S>` backed by
  `xidl_jsonrpc::ConcurrentClient<S>` plus `<Interface>ClientBuilder` supporting
  `.with_endpoint(...)` and `.with_request_timeout(...)`.

## Attributes

Attributes synthesize RPC methods using explicit prefixes:

- `readonly attribute T foo` -> `get_attribute_foo` (unary).
- `attribute T foo` -> `get_attribute_foo` and `set_attribute_foo` (unary).
- `@server_stream` on either `readonly attribute` or `attribute` additionally
  synthesizes `watch_attribute_foo` (server stream source) and a client watch
  helper returning `xidl_jsonrpc::stream::Reader<'static, T>`.

## Streaming Operations

- `@server_stream`: takes request parameters and returns
  `Result<xidl_jsonrpc::stream::BoxStream<'a, serde_json::Value>, xidl_jsonrpc::Error>`.
- `@client_stream`: trait takes `BoxStream<'a, serde_json::Value>` and returns
  `Result<Ret, xidl_jsonrpc::Error>`; client also exposes an inherent
  `Writer<serde_json::Value, Ret>` helper via `Writer::open_json`.
- `@bidi_stream`: trait takes
  `xidl_jsonrpc::stream::ReaderWriter<serde_json::Value, serde_json::Value>`;
  client exposes an inherent `open_bidi_client` helper.
- Streaming server errors returned after the handshake acknowledgement are
  forwarded to the client as terminal JSON-RPC error frames rather than silent
  EOF.
