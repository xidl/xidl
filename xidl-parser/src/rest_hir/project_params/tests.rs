use super::*;
use crate::hir::{
    Annotation, AnnotationParams, OpDcl, OpTypeSpec, ParamDcl, ParameterDcls, SimpleDeclarator,
    StringType, TypeSpec,
};
use crate::rest_hir::HttpMethod;

fn builtin(name: &str, raw: &str) -> Annotation {
    Annotation::Builtin {
        name: name.to_string(),
        params: Some(AnnotationParams::Raw(raw.to_string())),
    }
}

fn param(name: &str, annotations: Vec<Annotation>) -> ParamDcl {
    ParamDcl {
        constraints: None,
        annotations,
        attr: None,
        ty: TypeSpec::StringType(StringType { bound: None }),
        declarator: SimpleDeclarator(name.to_string()),
    }
}

#[test]
fn project_params_infers_kinds_and_tracks_bindings() {
    let op = OpDcl {
        annotations: Vec::new(),
        ty: OpTypeSpec::Void,
        ident: "get_city".to_string(),
        parameter: Some(ParameterDcls(vec![
            param(
                "id",
                vec![
                    builtin("path", ""),
                    Annotation::Rename {
                        name: "cityId".to_string(),
                    },
                ],
            ),
            param(
                "region",
                vec![
                    builtin("query", ""),
                    Annotation::Rename {
                        name: "r".to_string(),
                    },
                ],
            ),
            param("payload", vec![builtin("flatten", "")]),
        ])),
        raises: None,
    };
    let routes = [super::super::HttpRoute {
        path: "/{cityId}".into(),
        path_params: vec!["cityId".into()],
        query_params: vec!["r".into()],
    }];
    let sources = ParameterSources::new(HttpMethod::Post, None, &routes);
    let projected = project_params(&op, &sources).expect("project params");
    assert!(projected.response_params.is_empty());
    assert_eq!(projected.request_params[0].kind, HttpParamKind::Path);
    assert_eq!(projected.request_params[1].kind, HttpParamKind::Query);
    assert_eq!(projected.request_params[2].kind, HttpParamKind::Body);
    assert!(projected.request_params[2].flatten);
    assert_eq!(projected.path_binding_count.get("cityId"), Some(&1));
    assert_eq!(projected.query_binding_count.get("r"), Some(&1));
}
