use super::WhitespaceFormatter;

#[test]
fn strips_spaces_and_tabs_from_blank_lines() {
    let source = "fn main() {\n    \n\t\t\n \t \n    println!(\"ok\");\n}\n";
    let formatted = WhitespaceFormatter::format(source);
    assert_eq!(formatted, "fn main() {\n\n\n\n    println!(\"ok\");\n}\n");
}

#[test]
fn preserves_non_blank_line_whitespace_and_non_ascii_text() {
    let source = "    let x = 1;  \n\t// 注释\n\u{00a0}\n\x0c\na  \r\n  b  ";
    let formatted = WhitespaceFormatter::format(source);
    assert_eq!(formatted, source);
}

#[test]
fn preserves_line_endings_and_eof_state() {
    assert_eq!(WhitespaceFormatter::format(""), "");
    assert_eq!(WhitespaceFormatter::format("\n"), "\n");
    assert_eq!(WhitespaceFormatter::format("\r\n"), "\r\n");
    assert_eq!(WhitespaceFormatter::format("   "), "");
    assert_eq!(WhitespaceFormatter::format("\t"), "");
    assert_eq!(WhitespaceFormatter::format("   \na\n"), "\na\n");
    assert_eq!(WhitespaceFormatter::format("\t\r\na\r\n"), "\r\na\r\n");
    assert_eq!(WhitespaceFormatter::format("a\n\nb\n"), "a\n\nb\n");
    assert_eq!(WhitespaceFormatter::format("a\n   "), "a\n");
    assert_eq!(WhitespaceFormatter::format("a\n   \nb"), "a\n\nb");
    assert_eq!(WhitespaceFormatter::format("a\r\n\t \r\n   "), "a\r\n\r\n");
    assert_eq!(WhitespaceFormatter::format("a\r\n \t \nb\n"), "a\r\n\nb\n");
    assert_eq!(WhitespaceFormatter::format("  \r"), "  \r");
}

#[test]
fn formatting_is_idempotent() {
    let source = "export interface A {\n    \n    x: number;\n        \n}\n";
    let expected = "export interface A {\n\n    x: number;\n\n}\n";
    let once = WhitespaceFormatter::format(source);
    assert_eq!(once, expected);
    let twice = WhitespaceFormatter::format(&once);
    assert_eq!(twice, once);
}
