#!/usr/bin/env python3
"""F3's owner-wait test posts a recovery message without the activation that F2 now
requires for every page write. Stamp it from the page state, as the other tests do.

Usage: adapt_f3_test_activation.py <path-to-new_project_tests.rs>
"""
import sys
path = sys.argv[1]
s = open(path).read()
old = '''    let context = host.state()["workItemsContext"].as_str().expect("the project context").to_owned();
    let gate = ui::tickets::test_stall_next_recovery_worker();
    ui::tickets::receive(&mut host.app, &host.ctx, &json!({"type":"ticket_work_items_recovery_run","context":context}).to_string()).unwrap();
'''
new = '''    let state = host.state();
    let context = state["workItemsContext"].as_str().expect("the project context").to_owned();
    let gate = ui::tickets::test_stall_next_recovery_worker();
    ui::tickets::receive(&mut host.app, &host.ctx, &json!({"type":"ticket_work_items_recovery_run","context":context,
        "activation":state["ticketActivation"]}).to_string()).unwrap();
'''
assert s.count(old) == 1
open(path, 'w').write(s.replace(old, new))
print('stamped the recovery message with the page activation')
