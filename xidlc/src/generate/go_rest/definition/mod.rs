mod definition_emit;
mod definition_format;
mod definition_templates;

pub(crate) use self::definition_emit::{
    emit_cookie_encode, emit_header_encode, emit_query_encode, emit_request_bind,
    emit_response_cookie_decode, emit_response_cookie_encode, emit_response_header_decode,
    emit_response_header_encode,
};
pub(crate) use self::definition_format::render_format_path_fn;

pub(crate) fn go_pattern_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut chars = path.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '{' {
            if chars.peek() == Some(&'*') {
                chars.next();
                out.push('*');
                for token in chars.by_ref() {
                    if token == '}' {
                        break;
                    }
                    out.push(token);
                }
            } else {
                out.push(':');
                for token in chars.by_ref() {
                    if token == '}' {
                        break;
                    }
                    out.push(token);
                }
            }
            continue;
        }

        out.push(ch);
    }

    out
}
