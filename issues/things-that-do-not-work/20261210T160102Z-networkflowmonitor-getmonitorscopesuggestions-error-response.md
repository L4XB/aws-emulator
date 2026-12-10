Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: adf671641e1b85a49292362cfd5ecb8e8790866c

# GetMonitorScopeSuggestions reports a missing monitor through the generic tagging renderer, so the one "Monitor [...] doesn't exist" condition is answered two different ways

_Filed: 2026-12-10T16:01:02Z_
_Operation: GetMonitorScopeSuggestions | Class: error-response_

> _Note: this issue was identified against the code base at commit `adf671641e1b85a49292362cfd5ecb8e8790866c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Ten call sites of this crate report the condition "the monitor this request names is not in the store". Nine of them render it through `state::missing_monitor` (via `monitor_not_found` / `performance_monitor_not_found`), which closes the sentence with the surfaced-call envelope. `GetMonitorScopeSuggestions` — the tenth, and the only reader of a monitor that is not routed through that renderer — calls `state::not_found(state::MONITOR_RESOURCE, ..)` instead, the renderer whose own documentation says it is for "an id that names nothing in the store and names NO resource this service mints an ARN for" and that a monitor has its own renderer.

Both renderers emit the SAME sentence — `not_found` upper-cases the resource type, so `not_found("monitor", arn)` produces exactly `Monitor [<arn>] doesn't exist` — and they differ only in what follows it: `missing_monitor` goes through `surfaced_refusal_message`, which appends ` (Service: NetworkFlowMonitor, Status Code: 404, Request ID: <id>) (SDK Attempt Count: 1)`; `not_found` goes through `refusal_message`, which appends nothing. So one condition is answered with two different `message` values depending on which operation reported it, and on this operation the status and the request id are absent from the words of the answer — which the crate itself calls out as the only place either is stated in a message (`surfaced_refusal_message`'s doc).

The handler also hands the renderer the caller's raw `monitorArn` rather than the ARN the service builds from the request (`resource_arn(region, MONITOR_RESOURCE, name)`) that every sibling site reports, so an input that merely satisfies `^arn:.*$` (e.g. another service's ARN) is echoed verbatim into the refusal.

The handler's own comment claims the refusal is the one this service words a missing monitor with ("reported as the absence it is, naming the ARN the request carried"), while the renderer it reaches for is documented as the leftover form for the tagging operations' `resourceArn`.

## Evidence

The renderer the handler picks, and the doc that excludes a monitor from it — services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1444-1459:
```
/// The modelled 404 for an id that names nothing in the store and names no
/// resource this service mints an ARN for.
///
/// The ARN-qualified forms below are for the resources this service DOES mint an
/// ARN for — a monitor ([`monitor_not_found`]) and a scope ([`scope_not_found`]) —
/// and a `queryId` has its own renderer ([`query_not_found`]). This generic form is
/// what is left: the tagging operations' `resourceArn`, which the caller already
/// addressed BY its ARN, so the id this message carries is that ARN.
pub fn not_found(resource_type: &str, id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(refusal_message(format!(
            "{} [{id}] doesn't exist",
            capitalized(resource_type)
        ))),
    }
}
```

The handler that calls it WITH the monitor resource type — src/ops/get_monitor_scope_suggestions.rs:177-189:
```
        // `monitorArn` is only constrained to be SOME ARN by the model, so whether
        // it names a monitor of this service is this handler's to enforce. This
        // operation DOES model `ResourceNotFoundException`, so an ARN the store
        // cannot resolve is reported as the absence it is, naming the ARN the
        // request carried — which is how the caller addressed it.
        let Some(monitor) = state.monitor_by_arn(&input.monitor_arn) else {
            return Err(
                GetMonitorScopeSuggestionsErrorModeled::ResourceNotFoundException(
                    crate::state::not_found(crate::state::MONITOR_RESOURCE, &input.monitor_arn),
                )
                .into(),
            );
        };
```
(`crate::state::MONITOR_RESOURCE` is `"monitor"` — src/state.rs:55 — i.e. exactly the resource the quoted doc routes to `monitor_not_found`.)

The renderer every sibling site uses, which claims to serve the condition wherever it is reported — src/state.rs:1487-1508:
```
/// The sentence a monitor of either kind is reported missing with, over the ARN its
/// own resource type gives it: one wording for the condition, one ARN builder for
/// the resource ([`performance_monitor_not_found`] is the other caller).
///
/// The monitor a request addresses by name is resolved behind the front door, so the
/// answer closes with the envelope of the call that decided it
/// ([`surfaced_refusal_message`]) — wherever that condition is reported, which is every
/// operation that has to resolve a monitor by name before it can answer.
pub fn missing_monitor(
    region: &str,
    resource_type: &str,
    monitor_name: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(surfaced_refusal_message(
            format!(
                "Monitor [{}] doesn't exist",
                resource_arn(region, resource_type, monitor_name)
            ),
            NOT_FOUND_STATUS,
        )),
    }
}
```
The nine sibling sites: src/ops/get_monitor.rs:180, src/ops/delete_monitor.rs:157, src/ops/update_monitor.rs:233, src/ops/get_performance_monitor.rs:177, src/ops/delete_performance_monitor.rs:159, src/ops/update_performance_monitor.rs:218, src/ops/start_query_performance_monitor.rs:210, src/ops/get_query_status_performance_monitor.rs:181, src/ops/get_query_results_performance_monitor.rs:186.

Why the missing suffix is behaviour and not taste — src/state.rs:1410-1413 (`surfaced_refusal_message`): "So a client that parses or logs one of those messages reads the status and the request id out of it, which is the only place either is stated in the words of an answer."

Test coverage, and why it does not pin the current message: tests/all/surfaced_refusal_envelope.rs:23-27 says the rows span "EVERY operation that reports that condition (both monitor kinds' readers, deletes and updates, both creates that take a scope reference, and all three scope-resource operations)" — yet the table at tests/all/surfaced_refusal_envelope.rs:150-219 has no `GetMonitorScopeSuggestions` row. The only test that drives this refusal asserts the SENTENCE only — tests/all/scope_monitor_lifecycle.rs:3093-3098:
```
        assert_eq!(
            refused.sentence(),
            format!("Monitor [{arn}] doesn't exist"),
            "case {case:?}: the refusal names the ARN the request carried, got {:?}",
            refused.sentence()
        );
```
and `Answer::sentence()` strips the envelope before comparing — tests/all/harness.rs:213-228 ("its `message` up to the envelope that may close it"), so nothing pins the absence of the suffix. `error_message_rules.rs` never calls this operation.

## Steps to Reproduce

1. POST /scopes with a valid `targets` list, then POST /monitors with {"monitorName":"m1","scopeArn":"<that scope's ARN>","localResources":[{"type":"AWS::EC2::VPC","identifier":"vpc-1"}]} — 200.
2. GET /monitors/never-created — 404, and the whole `message` is `Monitor [arn:aws:networkflowmonitor:<region>:<account>:monitor/never-created] doesn't exist (Service: NetworkFlowMonitor, Status Code: 404, Request ID: <id>) (SDK Attempt Count: 1)` (the rule tests/all/surfaced_refusal_envelope.rs:150-157 pins).
3. GET /monitor-scope-suggestions?monitorArn=arn%3Aaws%3Anetworkflowmonitor%3A<region>%3A<account>%3Amonitor%2Fnever-created — also 404 `ResourceNotFoundException` with the SAME sentence, but the `message` ENDS at `doesn't exist`: no ` (Service: NetworkFlowMonitor, Status Code: 404, Request ID: ...) (SDK Attempt Count: 1)`, because src/ops/get_monitor_scope_suggestions.rs:185 words it with `state::not_found` instead of `state::monitor_not_found`.
4. Echo variant: GET /monitor-scope-suggestions?monitorArn=arn%3Aaws%3Aec2%3A<region>%3A<account>%3Avpc%2Fvpc-123 (satisfies `^arn:.*$`, length 20..512) — 404 whose message is `Monitor [arn:aws:ec2:<region>:<account>:vpc/vpc-123] doesn't exist`, i.e. the caller's own string echoed as a monitor ARN, where every sibling site reports an ARN built by `state::resource_arn`.
