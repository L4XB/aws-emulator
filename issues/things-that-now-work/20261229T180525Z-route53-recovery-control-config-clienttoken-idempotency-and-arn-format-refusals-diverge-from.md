Issue-Source: trace-sweep-divergence
Issue-Trace: route53-recovery-control-config-create-routing-control-client-token-replay
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-recovery-control-config-create-routing-control-client-token-replay route53-recovery-control-config-routing-control-arn-trailing-segment-rejected
Issue-Shape-Id: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Key: route53-recovery-control-config|CreateRoutingControl|2xx->2xx|$.RoutingControl.RoutingControlArn
Issue-Key: route53-recovery-control-config|CreateRoutingControl|4xx->4xx|$.message
Issue-Key: route53-recovery-control-config|CreateRoutingControl|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: route53-recovery-control-config|CreateRoutingControl|4xx->4xx|status
Issue-Key: route53-recovery-control-config|DescribeRoutingControl|4xx->4xx|$.message
Issue-Key: route53-recovery-control-config|UpdateRoutingControl|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Trace-Services: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 495093fe9e5d32bda08a0817eff3b59bc385e22e

# ClientToken idempotency and ARN-format refusals diverge from recorded AWS behavior

> _Note: this issue was identified against the code base at commit `495093fe9e5d32bda08a0817eff3b59bc385e22e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRoutingControl

## Description
Replay of the wire corpus (trace set simparity-wire-aws-v1) produced 4 divergence clusters for this service, covering 3 distinct causes in the recovery-control routing-control surface: the ClientToken idempotency path of CreateRoutingControl (two causes) and the wording of the ARN-format refusal shared by DescribeRoutingControl and UpdateRoutingControl (one cause, two clusters). A fixer must close ALL FOUR causes below before submitting.

Cause 1 of 4: CreateRoutingControl does not replay an already-honoured ClientToken — it mints a second routing control.
AWS: CreateRoutingControl$ClientToken is @idempotencyToken (Smithy: CreateRoutingControl.ClientToken idempotencyToken=true, @length 1..64, @pattern ^\S+$). A create re-sent with a ClientToken the account has already used for the SAME request is a retry: AWS answers 200 with the routing control the FIRST call minted, i.e. the identical RoutingControl$RoutingControlArn, and creates nothing new. Recorded step: the retry returns the ARN bound by the first create (the fixture asserts the replayed RoutingControlArn equals the ARN of the earlier create).
Emulator: the retry answers 200 but with a NEWLY minted ARN ($.RoutingControl.RoutingControlArn value_mismatch — expected the first call's ARN, got a freshly generated arn:aws:route53-recovery-control::<account>:controlpanel/<panel-id>/routingcontrol/<new-id>), so a second routing control exists where AWS has one.
Why: a client that retries a create after a timeout — exactly what the token exists for — gets a duplicate resource and a different ARN than the one its first attempt may already have returned. Routing-control count, list results and safety-rule targets all drift from AWS, and the duplicate is never reclaimed.
Fix: the ClientToken branch of the CreateRoutingControl handler and the fingerprint it builds (src/ops/create_routing_control.rs, the RequestFingerprint built from ClusterArn + resolved ControlPanelArn + RoutingControlName, and Store::token_outcome in src/state.rs). Hypothesis: the fingerprint stands for the request as RESOLVED rather than as AWS identifies it, so a retry that spells the control panel differently from the first call (omitted vs. explicit) fingerprints differently and takes the TokenOutcome::Fresh path and performs the create again; the Replay(arn) arm also falls through to a fresh create when the stored ARN is no longer in the routing_controls map. Either way the honoured token must return the first call's record.
Traces: route53-recovery-control-config-create-routing-control-client-token-replay#task#5.

Cause 2 of 4: a ClientToken reused with DIFFERENT parameters is refused in the wrong class and with the wrong message.
AWS: the same operation refuses a token already spent on another request as a 400 ValidationException (Smithy: CreateRoutingControl errors include ValidationException httpError 400 and ConflictException httpError 409; the recording pins status 400). Message, as AWS words this error class: the fixed text "The client token included in the request has already been used by another request" — the sentence has no variable part; nothing from the request or from state is interpolated into it.
Emulator: answers HTTP 409 with x-amzn-errortype ConflictException and the message "ClientToken was already used for a CreateRoutingControl request with different parameters" (the operation name is interpolated into a sentence AWS does not word that way).
Why: a client distinguishing a retryable conflict (409) from a malformed request (400) branches the wrong way, and SDK retry policies treat the two classes differently; code that matches on the error message or on errorType ConflictException/ValidationException does not recognise the refusal at all.
Fix: the TokenOutcome::Mismatch arm of the CreateRoutingControl handler (src/ops/create_routing_control.rs) — it must raise ValidationException/400 with AWS's fixed sentence, and the sentence belongs in the shared state wording helpers so the sibling creates cannot word it differently. NOTE: open issue 20261226T104305Z-route53-recovery-control-config-createsafetyrule-error-response--r3.md asks for the OPPOSITE — it proposes converging CreateSafetyRule onto ConflictException/409 because three sibling creates already answer 409. The recorded AWS response contradicts that direction for CreateRoutingControl; the convergence should be onto 400 ValidationException with the message above, and that open issue should be reconciled rather than applied as written.
Traces: route53-recovery-control-config-create-routing-control-client-token-replay#task#7.

Cause 3 of 4: DescribeRoutingControl words the refusal of an over-long routing-control ARN differently from AWS.
AWS: a routing-control ARN whose resource path carries a trailing segment beyond controlpanel/<id>/routingcontrol/<id> is refused as malformed INPUT — ValidationException/400 (Smithy: DescribeRoutingControl errors include ValidationException httpError 400; RoutingControlArn is an @httpLabel @required member). Message: the fixed clause "invalid arn format " followed by the ARN exactly as the request sent it — the echoed ARN is the sentence's only variable part, and nothing closes the sentence (no trailing full stop, lower-case "invalid arn format").
Emulator: status 400 is right, but the message is "Malformed Arn <arn>" — a different fixed clause (capitalised, differently worded) with the same echoed ARN ($.message value_mismatch).
Why: a client or test asserting on the refusal text for a bad ARN sees a sentence AWS never emits, so message-matching error handling and recorded-response comparison both fail even though the status is correct.
Fix: the shared ARN wording in src/state.rs — malformed_arn_message ("Malformed Arn {arn}") and invalid_arn_format_message ("ARN format is invalid: {arn}.") both diverge from the recorded clause "invalid arn format {arn}"; the kind/format refusal that the routing-control read path runs through must emit AWS's clause, with the ARN echoed verbatim and nothing appended.
Traces: route53-recovery-control-config-routing-control-arn-trailing-segment-rejected#task#8 (cluster also covers #task#9).

Cause 4 of 4: UpdateRoutingControl words the same refusal the same wrong way.
AWS: as Cause 3 — ValidationException/400 with the fixed clause "invalid arn format " followed by the request's ARN verbatim (Smithy: UpdateRoutingControl.RoutingControlArn @required, @length 1..256, @pattern ^[A-Za-z0-9:\\/_-]*$; errors include ValidationException httpError 400).
Emulator: 400 with "Malformed Arn <arn>" ($.message value_mismatch).
Why: same as Cause 3, on the write path — a caller cannot tell AWS's malformed-ARN refusal from the emulator's by its text.
Fix: same shared wording helper, reached from the UpdateRoutingControl handler's ARN gate; both read and write paths must share the one corrected sentence so they cannot drift.
Traces: route53-recovery-control-config-routing-control-arn-trailing-segment-rejected#task#10.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 83 steps, 78 passed, 5 mismatched, score 94.0%, divergence_count 4 — every divergence in this service.

Cause 1 — fixture route53-recovery-control-config-create-routing-control-client-token-replay, step task#5, CreateRoutingControl, verdict mismatch, expected_status 200 / actual_status 200:
  $.RoutingControl.RoutingControlArn: value_mismatch (expected the ARN bound by the first create, got 'arn:aws:route53-recovery-control::000000000000:controlpanel/6c601ffd-d5f8-e41d-aa5b-5648725cdba3/routingcontrol/aa5b5648-725c-dba3-cbd3-4db3333764fc')
  Expected: the retry returns the FIRST call's RoutingControlArn. Actual: a newly minted ARN (the id and account shown are this run's values, not a requirement — the requirement is that the two ARNs are the SAME).

Cause 2 — same fixture, step task#7, CreateRoutingControl, verdict mismatch:
  status: expected 400, got 409
  $.message: value_mismatch (expected 'The client token included in the request has already been used by another request', got 'ClientToken was already used for a CreateRoutingControl request with different parameters')
  $headers.x-amzn-errortype: shape_mismatch (expected <shaped-not-asserted>, got 'ConflictException')
  Expected: 400, ValidationException-class body, AWS's fixed sentence (no variable part). Actual: 409 ConflictException with the emulator's own sentence.

Cause 3 — fixture route53-recovery-control-config-routing-control-arn-trailing-segment-rejected, step task#8 (cluster also covers task#9), DescribeRoutingControl, expected_status 400 / actual_status 400:
  $.message: value_mismatch (expected 'invalid arn format arn:aws:route53-recovery-control::000000000000:controlpanel/edee89a3-17e7-54ac-02cf-7ab504fa931f/routingcontrol/02cf7ab5-04fa-931f-d580-5474571fe03d/extra', got 'Malformed Arn arn:aws:route53-recovery-control::000000000000:controlpanel/edee89a3-17e7-54ac-02cf-7ab504fa931f/routingcontrol/02cf7ab5-04fa-931f-d580-5474571fe03d/extra')
  Fixed text: 'invalid arn format ' (AWS) vs 'Malformed Arn ' (emulator). Variable part: the ARN the request sent, echoed verbatim — identical on both sides, so the divergence is the fixed clause alone.

Cause 4 — same fixture, step task#10, UpdateRoutingControl, expected_status 400 / actual_status 400: identical $.message divergence ('invalid arn format <arn>' vs 'Malformed Arn <arn>').

Emulator sources behind causes 3/4 (src/state.rs): invalid_arn_format_message => format!("ARN format is invalid: {arn}."); malformed_arn_message => format!("Malformed Arn {arn}"). Neither spells AWS's recorded clause. Cause 2 source: src/ops/create_routing_control.rs, TokenOutcome::Mismatch arm returning CreateRoutingControlErrorModeled::ConflictException. Cause 1 source: same file, the RequestFingerprint over ClusterArn + resolved panel + RoutingControlName and the TokenOutcome::Replay arm that falls through when the stored ARN is absent.

Smithy consulted: CreateRoutingControl (ClientToken idempotencyToken=true; errors ValidationException/400, ConflictException/409; POST /routingcontrol, 200), DescribeRoutingControl (RoutingControlArn @httpLabel @required; ValidationException/400; GET /routingcontrol/{RoutingControlArn}), UpdateRoutingControl (RoutingControlArn @required; ValidationException/400; PUT /routingcontrol). The exact refusal sentences are recorded behavior only — the model documents no message text — and are taken from the recorded responses.

## Steps to Reproduce
Cause 1 and 2 (fixture route53-recovery-control-config-create-routing-control-client-token-replay):
1. Create a cluster, then create a routing control in it with ClientToken "t1" -> 200; note RoutingControl.RoutingControlArn as A.
2. Re-send the SAME CreateRoutingControl request with ClientToken "t1" (the idempotent retry, step task#5) -> AWS returns 200 with RoutingControlArn == A. Observed: 200 with a different, newly minted ARN, and a second routing control now exists.
3. Send CreateRoutingControl with ClientToken "t1" and DIFFERENT parameters (step task#7) -> AWS returns 400 with message "The client token included in the request has already been used by another request". Observed: 409, x-amzn-errortype ConflictException, message "ClientToken was already used for a CreateRoutingControl request with different parameters".

Causes 3 and 4 (fixture route53-recovery-control-config-routing-control-arn-trailing-segment-rejected):
4. GET /routingcontrol/{arn} with a routing-control ARN carrying a trailing segment beyond .../routingcontrol/<id> (e.g. .../routingcontrol/<id>/extra) (steps task#8, task#9) -> AWS returns 400 with message "invalid arn format <the ARN as sent>". Observed: 400 with "Malformed Arn <the ARN as sent>".
5. PUT /routingcontrol with RoutingControlArn set to the same over-long ARN (step task#10) -> same expectation, same divergence.

Replay with replay_wire_corpus() to confirm: all four steps must pass.
