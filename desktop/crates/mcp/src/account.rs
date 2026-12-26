//! Tool provenance guards. Local tool calls need no account, credit or operation identity; wire
//! arguments still cannot claim host provenance.

use serde_json::{Value, json};

/// Published free-helper catalog: protocol, notification, render, catalog and diagnostics tools.
pub fn tool_is_free(name: &str) -> bool {
    matches!(
        name,
        "pending" | "screenshot" | "compare_picture" | "running" | "list_commands" | "describe_command" | "skill_reference" | "crash_reports"
    )
}

/// Fields that only describe host provenance, never a tool's own parameters.
const RESERVED_PROVENANCE_FIELDS: &[&str] = &[
    "trusted",
    "trustedContext",
    "trusted_context",
    "hostContext",
    "host_context",
    "entryCategory",
    "entry_category",
    "operationId",
    "operation_id",
    "sessionBinding",
    "admission",
];

/// The first reserved provenance-shaped field in tool arguments.
pub fn provenance_claim(args: &Value) -> Option<&'static str> {
    fn walk(value: &Value, depth: usize) -> Option<&'static str> {
        if depth > 8 {
            return None;
        }
        match value {
            Value::Object(object) => {
                for (key, child) in object {
                    if let Some(field) = RESERVED_PROVENANCE_FIELDS.iter().copied().find(|field| *field == key) {
                        return Some(field);
                    }
                    if let Some(field) = walk(child, depth.saturating_add(1)) {
                        return Some(field);
                    }
                }
                None
            }
            Value::Array(items) => items.iter().take(1024).find_map(|item| walk(item, depth.saturating_add(1))),
            _ => None,
        }
    }
    walk(args, 0)
}

pub fn forged_context_result(field: &str) -> Value {
    let body = json!({
        "error": "tool arguments cannot name host provenance",
        "errorDetails": {"code": "CAPABILITY_DENIED", "field": field, "retry": "never"},
    });
    json!({"content":[{"type":"text","text":body.to_string()}],"isError":true,"structuredContent":body})
}
