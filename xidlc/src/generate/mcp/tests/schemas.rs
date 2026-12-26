//! Tests for MCP JSON Schema generation of structs, enums, unions, and graphs.

use serde_json::json;

use super::{find_tool, generate_single};

#[test]
fn renders_structs_inheritance_flatten_rename_skip_optional_and_constraints() {
    let source = r#"
        struct BaseEntity {
            /// Unique entity identifier.
            string id;
            string created_at;
        };

        struct AuditMeta {
            string created_by;
            @optional string trace_id;
        };

        @rename_all("camelCase")
        struct Order : BaseEntity {
            /// Order display title.
            string<64> display_name;
            @rename("unit_price")
            @range(min = 1, max = 10000)
            @default(100)
            int32 price;
            @min(0)
            @max(50)
            uint16 discount_pct;
            @optional
            sequence<string, 5> tags;
            @skip
            string internal_secret;
            @flatten
            AuditMeta audit;
            @flatten
            map<string, int32> extra_counters;
            int32 matrix[2][3];
        };

        struct UnusedModel {
            string never_referenced;
        };

        interface Orders {
            /// Create a new order record.
            Order create_order(
                /// Order payload to store.
                Order payload,
                /// Retry count for submission.
                @optional @min(0) @max(5) @default(1) int32 retries
            );
        };
    "#;

    let (_, doc) = generate_single(source, "orders.idl");
    let tool = find_tool(&doc, "Orders_create_order");
    assert_eq!(tool["description"], "Create a new order record.");

    let input = &tool["inputSchema"];
    assert_eq!(input["required"], json!(["payload"]));
    assert_eq!(
        input["properties"]["payload"]["description"],
        "Order payload to store."
    );
    assert_eq!(input["properties"]["payload"]["$ref"], "#/$defs/Order");
    assert_eq!(input["properties"]["retries"]["minimum"], 0);
    assert_eq!(input["properties"]["retries"]["maximum"], 5);
    assert_eq!(input["properties"]["retries"]["default"], 1);
    assert_eq!(
        input["properties"]["retries"]["description"],
        "Retry count for submission."
    );

    let defs = input["$defs"].as_object().expect("$defs");
    assert!(defs.contains_key("Order"));
    assert!(
        !defs.contains_key("UnusedModel"),
        "unreferenced struct must be pruned from $defs"
    );

    let order = &defs["Order"];
    assert_eq!(order["type"], "object");
    let props = order["properties"].as_object().expect("Order properties");
    assert!(props.contains_key("id"), "inherited field must appear");
    assert_eq!(props["id"]["description"], "Unique entity identifier.");
    assert!(
        props.contains_key("created_at"),
        "inherited multi-word field must preserve base struct wire name"
    );
    assert!(props.contains_key("displayName"), "@rename_all camelCase");
    assert_eq!(props["displayName"]["maxLength"], 64);
    assert_eq!(props["displayName"]["description"], "Order display title.");
    assert!(
        props.contains_key("unit_price"),
        "@rename overrides rename_all"
    );
    assert_eq!(props["unit_price"]["minimum"], 1);
    assert_eq!(props["unit_price"]["maximum"], 10000);
    assert_eq!(props["unit_price"]["default"], 100);
    assert_eq!(props["discountPct"]["minimum"], 0);
    assert_eq!(props["discountPct"]["maximum"], 50);
    assert_eq!(props["tags"]["maxItems"], 5);
    assert!(props["tags"].get("minItems").is_none());
    assert!(
        !props.contains_key("internalSecret") && !props.contains_key("internal_secret"),
        "@skip field must be omitted"
    );
    assert!(props.contains_key("created_by"), "@flatten struct field");
    assert!(props.contains_key("trace_id"), "@flatten optional field");
    assert_eq!(order["additionalProperties"]["type"], "integer");
    assert_eq!(props["matrix"]["minItems"], 2);
    assert_eq!(props["matrix"]["maxItems"], 2);
    assert_eq!(props["matrix"]["items"]["minItems"], 3);
    assert_eq!(props["matrix"]["items"]["maxItems"], 3);
    assert_eq!(props["matrix"]["items"]["items"]["type"], "integer");

    assert_eq!(
        order["required"],
        json!([
            "id",
            "created_at",
            "displayName",
            "unit_price",
            "discountPct",
            "created_by",
            "matrix"
        ])
    );
    assert_eq!(
        tool["outputSchema"]["properties"]["return"]["$ref"],
        "#/$defs/Order"
    );
    assert!(tool["outputSchema"]["$defs"].get("Order").is_some());
}

#[test]
fn renders_enums_unions_bitmasks_maps_and_typedefs() {
    let source = r#"
        @rename_all("snake_case")
        enum JobStatus {
            InProgress,
            @rename("done")
            Completed,
            @deprecated(since = "2025-01-01")
            LegacyState
        };

        bitmask Permissions {
            READ,
            WRITE,
            ADMIN
        };

        struct Circle { double radius; };
        struct Square { double side; };

        @rename_all("snake_case")
        enum ShapeKind {
            Circle,
            Square
        };

        @discriminator("kind")
        union Shape switch (ShapeKind) {
            case ShapeKind::Circle: Circle circle;
            case ShapeKind::Square: Square square;
        };

        union EventPayload switch (long) {
            case 1: string text;
            default: int64 code;
        };

        typedef map<string, JobStatus, 16> StatusMap;

        interface Registry {
            EventPayload inspect(
                StatusMap statuses,
                Shape shape,
                Permissions perms
            );
        };
    "#;

    let (_, doc) = generate_single(source, "registry.idl");
    let tool = find_tool(&doc, "Registry_inspect");
    let input_defs = tool["inputSchema"]["$defs"]
        .as_object()
        .expect("input $defs");
    assert!(input_defs.contains_key("StatusMap"));
    assert!(input_defs.contains_key("JobStatus"));
    assert!(input_defs.contains_key("Shape"));
    assert!(input_defs.contains_key("Permissions"));
    assert!(
        !input_defs.contains_key("EventPayload"),
        "output-only schema must not leak into inputSchema.$defs"
    );

    let status_enum = &input_defs["JobStatus"];
    assert_eq!(
        status_enum["enum"],
        json!(["in_progress", "done", "legacy_state"])
    );
    assert!(status_enum.get("deprecated").is_none());
    let enum_desc = status_enum["description"]
        .as_str()
        .expect("enumerator deprecation note");
    assert!(enum_desc.contains("`legacy_state` is deprecated"));
    assert!(enum_desc.contains("2025-01-01T00:00:00Z"));

    let status_map = &input_defs["StatusMap"];
    assert_eq!(status_map["type"], "object");
    assert_eq!(status_map["maxProperties"], 16);
    assert_eq!(
        status_map["additionalProperties"]["$ref"],
        "#/$defs/JobStatus"
    );

    let perms = &input_defs["Permissions"];
    assert_eq!(perms["type"], "integer");
    assert_eq!(perms["minimum"], 0);

    let shape = &input_defs["Shape"];
    let shape_branches = shape["oneOf"].as_array().expect("Shape oneOf");
    assert_eq!(shape_branches.len(), 2);
    assert_eq!(
        shape_branches[0]["properties"]["kind"]["enum"],
        json!(["circle"])
    );
    assert_eq!(shape_branches[0]["properties"]["radius"]["type"], "number");
    assert_eq!(shape_branches[0]["required"], json!(["kind", "radius"]));
    assert_eq!(shape_branches[0]["additionalProperties"], false);
    assert_eq!(
        shape_branches[1]["properties"]["kind"]["enum"],
        json!(["square"])
    );
    assert_eq!(shape_branches[1]["properties"]["side"]["type"], "number");
    assert_eq!(shape_branches[1]["required"], json!(["kind", "side"]));
    assert_eq!(shape_branches[1]["additionalProperties"], false);

    let output_defs = tool["outputSchema"]["$defs"]
        .as_object()
        .expect("output $defs");
    assert!(output_defs.contains_key("EventPayload"));
    assert!(!output_defs.contains_key("Shape"));
    let event_branches = output_defs["EventPayload"]["oneOf"]
        .as_array()
        .expect("EventPayload oneOf");
    assert_eq!(event_branches[0]["properties"]["tag"]["enum"], json!(["1"]));
    assert_eq!(event_branches[0]["properties"]["data"]["type"], "string");
    assert_eq!(event_branches[0]["required"], json!(["tag", "data"]));
    assert_eq!(
        event_branches[1]["properties"]["tag"]["enum"],
        json!(["default"])
    );
    assert_eq!(event_branches[1]["properties"]["data"]["type"], "integer");
    assert_eq!(event_branches[1]["required"], json!(["tag", "data"]));
}

#[test]
fn handles_direct_and_mutually_recursive_types_without_infinite_loops() {
    let source = r#"
        struct TreeNode {
            string label;
            sequence<TreeNode> children;
            @optional TreeNode parent;
        };

        struct NodeB;
        struct NodeA {
            string id;
            @optional NodeB next;
        };
        struct NodeB {
            int32 weight;
            @optional NodeA back;
        };

        interface Graph {
            TreeNode walk_tree(TreeNode root);
            NodeA ping_pong(NodeA start);
        };
    "#;

    let (_, doc) = generate_single(source, "graph.idl");
    let walk = find_tool(&doc, "Graph_walk_tree");
    let walk_defs = walk["inputSchema"]["$defs"]
        .as_object()
        .expect("walk $defs");
    assert_eq!(walk_defs.keys().collect::<Vec<_>>(), vec!["TreeNode"]);
    assert_eq!(
        walk_defs["TreeNode"]["properties"]["children"]["items"]["$ref"],
        "#/$defs/TreeNode"
    );

    let ping = find_tool(&doc, "Graph_ping_pong");
    let ping_defs = ping["inputSchema"]["$defs"]
        .as_object()
        .expect("ping $defs");
    assert_eq!(ping_defs.keys().collect::<Vec<_>>(), vec!["NodeA", "NodeB"]);
}
