use super::*;
use crate::hir::{
    BinaryOperator, ConstExpr, DecNumber, FloatingPtLiteral, IntegerLiteral, IntegerSign, Literal,
    ScopedName, UnaryOperator,
};

fn int(value: &str) -> ConstExpr {
    ConstExpr::Literal(Literal::IntegerLiteral(IntegerLiteral(value.to_string())))
}

#[test]
fn render_const_expr_covers_scoped_names_literals_unary_and_binary_ops() {
    let scoped = ConstExpr::ScopedName(ScopedName {
        name: vec!["MyModule".to_string(), "MyValue".to_string()],
        is_root: true,
    });
    assert_eq!(render_const_expr(&scoped), "::my_module::my_value");

    let float = ConstExpr::Literal(Literal::FloatingPtLiteral(FloatingPtLiteral {
        sign: Some(IntegerSign::Minus),
        integer: DecNumber("12".to_string()),
        fraction: DecNumber("5".to_string()),
    }));
    assert_eq!(render_const_expr(&float), "-12.5");
    assert_eq!(
        render_const_expr(&ConstExpr::Literal(Literal::CharLiteral("'x'".to_string()))),
        "'x'"
    );
    assert_eq!(
        render_const_expr(&ConstExpr::Literal(Literal::WideCharacterLiteral(
            "L'x'".to_string()
        ))),
        "L'x'"
    );
    assert_eq!(
        render_const_expr(&ConstExpr::Literal(Literal::StringLiteral(
            "\"hi\"".to_string()
        ))),
        "\"hi\""
    );
    assert_eq!(
        render_const_expr(&ConstExpr::Literal(Literal::WideStringLiteral(
            "L\"hi\"".to_string()
        ))),
        "L\"hi\""
    );
    assert_eq!(
        render_const_expr(&ConstExpr::Literal(Literal::BooleanLiteral(true))),
        "true"
    );

    let unary_cases = [
        (UnaryOperator::Add, "(+1)"),
        (UnaryOperator::Sub, "(-1)"),
        (UnaryOperator::Not, "(~1)"),
    ];
    for (op, expected) in unary_cases {
        let expr = ConstExpr::UnaryExpr(op, Box::new(int("1")));
        assert_eq!(render_const_expr(&expr), expected);
    }

    let binary_cases = [
        (BinaryOperator::Or, "(1 | 2)"),
        (BinaryOperator::Xor, "(1 ^ 2)"),
        (BinaryOperator::And, "(1 & 2)"),
        (BinaryOperator::LeftShift, "(1 << 2)"),
        (BinaryOperator::RightShift, "(1 >> 2)"),
        (BinaryOperator::Add, "(1 + 2)"),
        (BinaryOperator::Sub, "(1 - 2)"),
        (BinaryOperator::Mult, "(1 * 2)"),
        (BinaryOperator::Div, "(1 / 2)"),
        (BinaryOperator::Mod, "(1 % 2)"),
    ];
    for (op, expected) in binary_cases {
        let expr = ConstExpr::BinaryExpr(op, Box::new(int("1")), Box::new(int("2")));
        assert_eq!(render_const_expr(&expr), expected);
    }
}
