# Billing and account follow-ups: minimal handling

Approved by the user on 2026-12-13. This is a small change. The user's constraint: keep the engineering as simple as possible, and don't do anything that isn't needed.

## Intent

Close out the account and billing items handed over in `../2026-12-12-preparation-plan/handoff-account-billing.md` and Client #180, with the least possible code.

## Key fact

The server (`intcad-server` origin/develop `861d3e6`) already releases every unsettled hold automatically and never charges it. An operation's settlement deadline is its last authorization expiry (`AUTHORIZATION_TTL_SECONDS` = 300) plus `UNKNOWN_RELEASE_GRACE_SECONDS` = 600. The expiry sweeper (`src/jobs/expiry_sweeper.rs` → `operation::apply_expiry` → `release_expired_holds`) and the inline checks in status and admission release it. The user accepted that a hold can last up to about 15 minutes and is then returned, uncharged.

## Approaches

1. **Rely on server expiry, plus the minimal client fixes (chosen).**
2. Keep settlement-only credentials across sign-out so the client can release holds immediately. Rejected: a change to the L3 credential lifecycle that isn't needed given (1).
3. A new server contract that lets the same account release its own earlier operation after signing in again. Rejected: server, client and contract work that isn't needed.

## Do

- **Client PR, based on `develop` `ec76fcb`:**
  - **Billing log lines:** one fixed-format line each time a Direct Control operation is admitted, settled (with the result), released, or deferred to `pending_settlements`. Include the operation ID, capability and outcome. Never include a token, credential, email or account label.
  - **Test deadline:** relax the 5 s real-time deadline in the `wait_for_login` test helper so it tolerates load (the flake seen in `a_prompt_sign_in_after_a_failed_switch_does_not_adopt_the_context`).
- **#180:** comment with the server expiry fact and the user's decision, then close it as a known limitation.
- **One tracking issue** for deferred items:
  - the identity barrier lock budget of 1 s from the start of the check, which can drop rotated tokens under contention;
  - shutdown joins on login, cleanup and renewal workers have no time limit when the keychain stalls;
  - automation reads on the control port are billed (a product rule, kept); acceptance should run signed out or use free methods.

## Don't

- Retain settlement credentials, add a server contract, drain `pending_settlements`, free-list read-only control methods, or change server code.

## Staging

Read-only investigation first: the deploy source and trigger, whether the two server commits since 24 November need migrations, and whether production is also behind. Then a separate decision by the user.
