use std::collections::HashMap;

use crate::generate_rust_jsonrpc_file;

#[test]
fn rust_jsonrpc_method_naming_oneway_keywords_and_merged_modules_match_wire_contract() {
    let source = r#"
        struct RootCfg {
            string host;
        };

        @name("v1")
        module billing {
            struct RootCfg {
                long port;
            };

            enum PlanTier {
                FREE,
                PRO
            };

            exception AccountNotFound {
                string account_id;
                @optional string reason;
            };
        };

        module billing {
            @name("Accounts")
            interface AccountApi {
                @name("getAccount")
                ::RootCfg get_account(
                    @name("accountId") in string account_id,
                    @optional in PlanTier tier,
                    out RootCfg local_cfg
                ) raises(AccountNotFound);

                @name("rpc.health")
                boolean health();

                @oneway
                void notify_oneway(in string event);

                @notification
                void notify_custom(in string payload);

                @name("channel")
                @server_stream
                attribute string mode;
            };
        };

        interface gen {
            string match(
                in string type,
                in string async,
                in string await,
                in string ref,
                in string move,
                in string in,
                in string gen,
                in string self,
                in string super,
                in string crate
            );

            @server_stream
            string stream_shadow(
                in string io,
                in string endpoint,
                in string params,
                in string source
            );
        };
    "#;

    let code = generate_rust_jsonrpc_file(source, "billing.idl", HashMap::new());

    // Reopened `module billing` must merge into a single `pub mod billing` block.
    assert_eq!(
        code.matches("pub mod billing").count(),
        1,
        "reopened IDL modules must merge into a single Rust module:\n{code}"
    );

    // Unused `use crate::...` imports must not appear when no external units are imported.
    assert!(
        !code.contains("use crate::"),
        "unimported units must not emit `use crate::` statements:\n{code}"
    );

    // Verify wire method names with @name overrides on module, interface, operation, and attribute.
    for expected_wire in [
        "\"v1.Accounts.getAccount\"",
        "\"rpc.health\"",
        "\"v1.Accounts.notify_oneway\"",
        "\"v1.Accounts.notify_custom\"",
        "\"v1.Accounts.get_attribute_channel\"",
        "\"v1.Accounts.set_attribute_channel\"",
        "\"v1.Accounts.watch_attribute_channel\"",
    ] {
        assert!(
            code.contains(expected_wire),
            "expected wire method {expected_wire} in generated Rust:\n{code}"
        );
    }

    // Verify parameter @name override preserves Rust identifier and overrides serde wire key.
    assert!(
        code.contains("#[serde(rename = \"accountId\")]") && code.contains("account_id: String"),
        "parameter @name override must map wire key to `accountId`:\n{code}"
    );

    // Verify shadowed `::RootCfg` resolves to `super::RootCfg` while local `RootCfg` stays `RootCfg`.
    assert!(
        code.contains("pub r#return: super::RootCfg") && code.contains("pub local_cfg: RootCfg"),
        "shadowed root vs module-scoped types must resolve accurately:\n{code}"
    );

    // Verify @oneway and @notification invoke `.notify(...)` (never `.call(...)`) and omit unused Result structs.
    assert!(
        code.contains(".notify(\"v1.Accounts.notify_oneway\"")
            && !code.contains(".call(\"v1.Accounts.notify_oneway\""),
        "@oneway must use client `.notify(...)` rather than `.call(...)`:\n{code}"
    );
    assert!(
        code.contains(".notify(\"v1.Accounts.notify_custom\"")
            && !code.contains(".call(\"v1.Accounts.notify_custom\""),
        "@notification must use client `.notify(...)` rather than `.call(...)`:\n{code}"
    );
    assert!(
        !code.contains("AccountApiNotifyOnewayResult")
            && !code.contains("AccountApiNotifyCustomResult"),
        "notification methods must not emit unused Result structs:\n{code}"
    );

    // Verify Edition 2024 keywords (`r#gen`, `r#type`, `r#match`, `r#async`, `r#await`, `r#ref`,
    // `r#move`, `r#in`) and raw-forbidden identifiers (`self_`, `super_`, `crate_`).
    assert!(code.contains("pub trait r#gen"));
    assert!(code.contains("pub struct genServer<T>"));
    assert!(code.contains("pub struct genClient<S>"));
    for field_decl in [
        "r#type: String",
        "r#async: String",
        "r#await: String",
        "r#ref: String",
        "r#move: String",
        "r#in: String",
        "r#gen: String",
        "self_: String",
        "super_: String",
        "crate_: String",
    ] {
        assert!(
            code.contains(field_decl),
            "missing escaped keyword parameter `{field_decl}`:\n{code}"
        );
    }
}
