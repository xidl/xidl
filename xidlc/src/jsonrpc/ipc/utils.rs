//! Line framing shared by both external plugin interfaces.

use super::{Codegen, Linter, RpcError, RpcRequest, RpcResponse, dispatch};
use std::io::{self, BufRead, Write};

/// Serve [`Codegen`] on stdin/stdout using the NDJSON protocol.
pub fn serve_stdio(handler: impl Codegen + Send + 'static) -> io::Result<()> {
    serve_stdio_dyn(Box::new(handler))
}

/// Object-safe variant of [`serve_stdio`].
pub fn serve_stdio_dyn(handler: Box<dyn Codegen + Send>) -> io::Result<()> {
    serve(io::stdin().lock(), io::stdout().lock(), |request| {
        dispatch(handler.as_ref(), request)
    })
}

/// Serve [`Linter`] on stdin/stdout using the NDJSON protocol.
pub fn serve_linter_stdio(handler: impl Linter + Send + 'static) -> io::Result<()> {
    serve_linter_stdio_dyn(Box::new(handler))
}

/// Object-safe variant of [`serve_linter_stdio`].
pub fn serve_linter_stdio_dyn(handler: Box<dyn Linter + Send>) -> io::Result<()> {
    serve(io::stdin().lock(), io::stdout().lock(), |request| {
        request.dispatch_lint(handler.as_ref())
    })
}

pub(super) fn serve(
    mut reader: impl BufRead,
    mut writer: impl Write,
    dispatch: impl Fn(RpcRequest) -> RpcResponse,
) -> io::Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<RpcRequest>(trimmed) {
            Ok(request) => dispatch(request),
            Err(err) => RpcResponse::from_result(0, Err(RpcError::from(err))),
        };
        writeln!(writer, "{}", serde_json::to_string(&response)?)?;
        writer.flush()?;
    }
}
