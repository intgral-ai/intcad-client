//! One fixed-format app-log line per Direct Control billing step: the operation ID, the
//! capability or entry name, the event and the outcome or refusal code, and nothing else.
#![cfg(not(target_arch = "wasm32"))]

use intcad_entitlement::OperationId;
use solidcraft_ui_egui::control::{BillingEvent, billing_log_line};

fn op(raw: &str) -> OperationId {
    OperationId::parse(raw).unwrap()
}

#[test]
fn each_billing_event_has_one_fixed_line() {
    assert_eq!(
        billing_log_line(BillingEvent::Deferred, &op("op_test0001"), "direct_control", "AuthUnavailable"),
        "billing: deferred op_test0001 direct_control AuthUnavailable"
    );
    assert_eq!(billing_log_line(BillingEvent::Admitted, &op("op_test0002"), "control", "ok"), "billing: admitted op_test0002 control ok");
    assert_eq!(
        billing_log_line(BillingEvent::Settled, &op("op_test0003"), "control", "Succeeded"),
        "billing: settled op_test0003 control Succeeded"
    );
    assert_eq!(
        billing_log_line(BillingEvent::Released, &op("op_test0004"), "control", "UnsafeToStart"),
        "billing: released op_test0004 control UnsafeToStart"
    );
    assert_eq!(
        billing_log_line(BillingEvent::Unreleased, &op("op_test0005"), "control", "no_source"),
        "billing: unreleased op_test0005 control no_source"
    );
}
