Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53-recovery-cluster.batch-update-with-unknown-routing-control-rejected route53-recovery-cluster.override-must-name-every-blocking-safety-rule
Issue-Shape-Id: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Key: route53-recovery-cluster.batch-update-with-unknown-routing-control-rejected|run#12|AssertionError|assert got == ("ResourceNotFoundException", "One or more resources not found"), (
Issue-Key: route53-recovery-cluster.override-must-name-every-blocking-safety-rule|run#18|AssertionError|assert refused == ("ValidationException", expected), (
Issue-Finder-Service: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Trace-Services: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Commit: 1c31de061dc889e1d911f8300d0be6245c28a53c

# route53-recovery-cluster: 2 net-new causes — the batch not-found refusal states the single-control sentence instead of "One or more resources not found", and the safety-rule refusal clause never agrees its noun with the required count

> _Note: this issue was identified against the code base at commit `1c31de061dc889e1d911f8300d0be6245c28a53c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRoutingControlStates

## Description
This issue bundles 2 net-new root causes in the Route 53 ARC cluster (data-plane) API. Both are refusal MESSAGES: in both cases the HTTP status and the error code are already right and only the human-readable `message` member diverges from what AWS words for that error class. Each cause must be closed before submitting.

Cause 1 of 2: UpdateRoutingControlStates (the BATCH update) naming a routing control that does not exist reports the SINGLE-control not-found sentence instead of the batch sentence.
  AWS: Smithy (services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json): UpdateRoutingControlStates declares ResourceNotFoundException (errorKind client, httpError 404, required members message/resourceId/resourceType). The model does not state the message text, so: recorded behavior only — a batch one of whose entries names an ARN the endpoint serves no routing control for is refused ResourceNotFoundException with message `One or more resources not found`. That whole string is FIXED text for this error class: the batch refusal interpolates nothing from the request and deliberately does not say WHICH entry was unknown. The per-ARN wording (`Routing Control '<arn>' not found`, fixed text `Routing Control '` + the ARN taken verbatim from the request + `' not found`) belongs to the single-ARN operations only — the same check asserts it for GetRoutingControlState on the same unknown ARN and the emulator matches there, so the singular wording itself is correct and must not be changed.
  Emulator: the batch answers ResourceNotFoundException with message `Routing Control '<arn>' not found`, i.e. the per-ARN sentence naming the one entry that did not resolve (observed with the ARN of the ghost entry the request carried).
  Why: a client that distinguishes a batch not-found from a single not-found by message — or that diffs responses against recorded AWS traffic — gets no match, and the emulator discloses which entry failed where AWS states only that one or more resources were not found, so a caller written against AWS cannot rely on either text.
  Fix: the UpdateRoutingControlStates handler's not-found refusal wording — the batch must state its own sentence rather than reuse the shared per-ARN message helper the single-ARN operations use.
  Traces: route53-recovery-cluster.batch-update-with-unknown-routing-control-rejected.

Cause 2 of 2: the quoted condition in the safety-rule ValidationException always pluralises "routing controls", so a rule that requires one control On is worded ungrammatically and does not match AWS.
  AWS: Smithy: UpdateRoutingControlState / UpdateRoutingControlStates declare ValidationException (errorKind client, httpError 400, required member message). Message text is recorded behavior only — an update a deployed safety rule refuses is answered HTTP 400 ValidationException with `Can't update the routing control state because of a configured safety rule: "<condition>." To override the rule and change the state, see the guidance for AllowSafetyRulesOverride in the Route 53 ARC Developer Guide. \nRouting control: [<routing control ARNs the request asked to move>] \nSafety rule: <ARN of the rule that blocked it>`. Everything outside the three slots is fixed text. In the recorded refusal the condition clause of an ATLEAST assertion rule whose Threshold is 1 reads `At least 1 routing control must be On` — the noun AGREES with the required count (singular at 1, plural above 1); the ARNs and the rule ARN are values taken from the request and from the control plane's rule record, never part of the template.
  Emulator: the clause is built as `At least {N} routing controls must be On` unconditionally, so the threshold-1 case comes back as `Can't update the routing control state because of a configured safety rule: "At least 1 routing controls must be On." …` — one word off from AWS. The negated (Inverted) clause `Fewer than {N} routing controls must be On` is built the same way and has the same defect at N = 1. The rest of the refusal is correct in this check: the override list IS honoured (the rule named is the still-blocking rule, not the one the request overrode), the control list and the rule ARN slots are filled as AWS fills them, and the refused update leaves the control On.
  Why: a client, runbook or break-glass tool that keys on the documented condition clause (to report which safety rule blocks a failover and what it demands) gets text AWS never returns, and a response diff against recorded AWS traffic fails on a correct-looking 400.
  Fix: the clause builder the safety-rule refusal message is composed from in this service's state module (the function that renders "At least N …" / "Fewer than N …"), which must agree the noun with the count; the surrounding sentence template is already right.
  Traces: route53-recovery-cluster.override-must-name-every-blocking-safety-rule.

Neither cause is covered by an already-open issue for this service: 20261229T180311Z-route53-recovery-cluster-validationexception-messages-use-generic-smithy-constraint-text-instead concerns generic Smithy CONSTRAINT text on input validation (invalid ARN, MaxResults range, unexpected state token) and carries no replay key for either of these refusals, and 20261229T012139Z-route53-recovery-cluster-updateroutingcontrolstate-maintainability--r4 is a refactor of the write-path refusal-to-error-class mapping, not of the message text.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against this checkout: 19/23 checks passed; the two checks below are verdict=mismatch (service route53-recovery-cluster).

Cause 1 — route53-recovery-cluster.batch-update-with-unknown-routing-control-rejected
  Call: UpdateRoutingControlStates with three entries, the middle one carrying a well-formed routing-control ARN under the same control panel that names no existing control.
  expected (code, message): ('ResourceNotFoundException', 'One or more resources not found')
  actual   (code, message): ('ResourceNotFoundException', "Routing Control 'arn:aws:route53-recovery-control::<account>:controlpanel/<panel-id>/routingcontrol/<unknown-id>' not found")
  Same check, GetRoutingControlState on that same unknown ARN: expected and actual both "Routing Control '<arn>' not found" — the singular wording is correct, only the batch sentence is wrong. The refused batch correctly applied none of its entries (both real controls stayed Off), so only the message diverges.

Cause 2 — route53-recovery-cluster.override-must-name-every-blocking-safety-rule
  Call: UpdateRoutingControlState moving the only On control to Off with SafetyRulesToOverride naming one of the two ATLEAST(Threshold=1) assertion rules that each guard it.
  expected (code, message): ('ValidationException', 'Can\'t update the routing control state because of a configured safety rule: "At least 1 routing control must be On." To override the rule and change the state, see the guidance for AllowSafetyRulesOverride in the Route 53 ARC Developer Guide. \nRouting control: [<hub control ARN>] \nSafety rule: <the NOT-overridden rule ARN>')
  actual   (code, message): ('ValidationException', 'Can\'t update the routing control state because of a configured safety rule: "At least 1 routing controls must be On." To override the rule and change the state, see the guidance for AllowSafetyRulesOverride in the Route 53 ARC Developer Guide. \nRouting control: [<hub control ARN>] \nSafety rule: <safety rule ARN>')
  The two strings differ only in `routing controls` vs `routing control` in the quoted clause.

Model evidence (com-amazonaws-route53recoverycluster-togglecustomerapi.json): ResourceNotFoundException errorKind client / httpError 404 with required message, resourceId, resourceType; ValidationException errorKind client / httpError 400 with required message plus optional reason and fields; UpdateRoutingControlStates lists both among its errors and takes UpdateRoutingControlStateEntries (required) and SafetyRulesToOverride.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Cause 1 — replay check route53-recovery-cluster.batch-update-with-unknown-routing-control-rejected: create a cluster, take its default control panel, create two routing controls, set both Off through the cluster endpoint, then call UpdateRoutingControlStates with three entries [control A -> On, an ARN under the same panel that names no control -> On, control B -> On]. Observe HTTP 404 ResourceNotFoundException whose message is "Routing Control '<arn>' not found" instead of "One or more resources not found". (The same check then calls GetRoutingControlState on the unknown ARN and that message is correct, which is the contrast.)
3. Cause 2 — replay check route53-recovery-cluster.override-must-name-every-blocking-safety-rule: in one control panel create controls hub/east/west, set hub On and east/west Off, create two ATLEAST(Threshold=1, Inverted=false) assertion rules, one over [hub, east] and one over [hub, west], wait for both DEPLOYED, then call UpdateRoutingControlState(hub, 'Off', SafetyRulesToOverride=[the east rule]). Observe the ValidationException whose quoted clause reads "At least 1 routing controls must be On." instead of "At least 1 routing control must be On."; the rest of the sentence, including the still-blocking rule's ARN, matches.
4. In both cases the HTTP status and the error code match AWS; only the message member diverges.
