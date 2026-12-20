Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__sqs.websocket-aws-integration-template-renders-the-frame-into-an-sqs-message apigatewayv2__sqs.websocket-aws-integration-send-without-queue-grant-rejected-until-granted
Issue-Key: apigatewayv2__sqs.websocket-aws-integration-template-renders-the-frame-into-an-sqs-message|_bodies#32|Timeout|got = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=2)
Issue-Key: apigatewayv2__sqs.websocket-aws-integration-send-without-queue-grant-rejected-until-granted|_bodies#29|Timeout|got = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=2)
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 4021f9c35202f5891cfb3a6ed489460d4bdd7b01

# apigatewayv2__sqs: both WebSocket AWS (non-proxy) SQS integration checks reach no verdict — a frame on a deployed WEBSOCKET stage never renders into an SQS message (1 cause)

> _Note: this issue was identified against the code base at commit `4021f9c35202f5891cfb3a6ed489460d4bdd7b01`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
WebSocket frame dispatch to an AWS (non-proxy) SQS integration (execute-api data plane)

## Description
One cause, grounded in the two failing apigatewayv2__sqs checks the replay report marked neither ALREADY FILED nor OWNED. Both constituent services are bootstrapped (get_bootstrap_status reports an empty `pending` set; apigatewayv2 and sqs are both stood up), so neither check is a bootstrap gap.

=== Cause 1 of 1: a WEBSOCKET route whose target is an AWS (non-proxy) SQS integration never delivers the rendered message, so neither the happy-path rendering nor the credentials-role refusal can be observed ===
AWS: recorded behavior only — the execute-api data plane is not in the Smithy model (apigatewayv2's model covers only the control plane: CreateApi/CreateIntegration/CreateRoute/CreateStage/CreateDeployment, which this emulator accepts). On a deployed WEBSOCKET stage, API Gateway resolves the frame's route with RouteSelectionExpression, selects the integration's template via TemplateSelectionExpression, renders RequestTemplates against the frame and $context (here: `Action=SendMessage&MessageBody=$util.urlEncode("$context.routeKey|$input.path('$.note')")`), applies RequestParameters (`integration.request.header.Content-Type: 'application/x-www-form-urlencoded'`), and calls the SQS query API at the integration URI `arn:<partition>:apigateway:<region>:sqs:path/<account>/<queue>` under the role named by CredentialsArn. The queue then holds exactly one message per frame whose body is the rendered document — fields the template does not name (`ignored`) are not rendered, and URL-sensitive characters in the frame (`a b&c=d`, `plus+percent%`) survive $util.urlEncode. When the integration's CredentialsArn role grants only sqs:GetQueueAttributes and not sqs:SendMessage, the send is refused and nothing reaches the queue, while a twin route differing only in its credentials role delivers; adding sqs:SendMessage to the withheld role makes the same route deliver.
Emulator: neither check reaches any of that. Each creates the queue, the roles, the WEBSOCKET API, the $connect AWS_PROXY integration, the AWS (non-proxy) SQS integration(s), the stage and the deployment, then opens a SigV4-presigned $connect against the stage URL and polls the queue for the frames it sent; the queue stays empty and the check runs past the harness ceiling, reported as `Error: Check timed out after 60.0s` for both. Hypothesis (the report carries only the timeout, not the blocking call): either the signed $connect upgrade on the announced wss:// stage URL is never completed, or the upgrade succeeds and the AWS (non-proxy) integration is never executed, so no SendMessage is ever issued; both leave the collect loops spinning identically.
Why: a non-proxy AWS integration is the only way a WebSocket frame can be reshaped and handed to another AWS service without a Lambda in between, and CredentialsArn is the only authorization boundary on that hop. A client gets silence instead of a queued message, and a broken mapping template, a dropped RequestParameters header, or a missing sqs:SendMessage grant is all indistinguishable from a working integration until the code reaches AWS.
Fix: the execute-api WebSocket data plane for a deployed WEBSOCKET stage and its AWS (non-proxy) integration path — route selection from RouteSelectionExpression, TemplateSelectionExpression resolution and RequestTemplates rendering with the $input/$context/$util bindings, RequestParameters header mapping, dispatch to the SQS query API named by the `:sqs:path/<account>/<queue>` integration URI, and authorization of that dispatch against the CredentialsArn role's policy (so a role without sqs:SendMessage delivers nothing and a later PutRolePolicy grant makes the same route deliver). Related open issue 20261025T030504Z-apigatewayv2-lambda-both-websocket-aws-integration-request-template.md describes the same data-plane gap for a Lambda-backed AWS integration under the apigatewayv2__lambda heading; it does not carry these two checks' replay keys, and this issue adds the SQS dispatch and the CredentialsArn authorization legs.
Traces: apigatewayv2__sqs.websocket-aws-integration-template-renders-the-frame-into-an-sqs-message, apigatewayv2__sqs.websocket-aws-integration-send-without-queue-grant-rejected-until-granted.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 447/496 passed; apigatewayv2__sqs 15/17 (88%), 2 failed. Neither failing check carried an ALREADY FILED or OWNED-by marker.

apigatewayv2__sqs.websocket-aws-integration-template-renders-the-frame-into-an-sqs-message [mismatch]: Error: Check timed out after 60.0s.
  Expected: each graded frame appears in the queue exactly once with the body `<routeKey>|<note>` the request template renders (the note taken from the frame, including `a b&c=d ...` and `plus+percent% ...`; the frame's `ignored` field absent), a later control frame arrives as the read barrier, and the Counter of graded bodies equals the Counter of expected bodies.
  Actual: the queue returns nothing for any frame; the check's _collect loops never see a body and the run is killed at the 60 s ceiling, so no body, count or ordering is ever graded.

apigatewayv2__sqs.websocket-aws-integration-send-without-queue-grant-rejected-until-granted [mismatch]: Error: Check timed out after 60.0s.
  Expected: the route whose integration assumes a role granting sqs:SendMessage delivers `granted|<note>`; the twin route whose role grants only sqs:GetQueueAttributes delivers nothing (no body starting `withheld|` is ever received); after PutRolePolicy adds sqs:SendMessage to that role, a repeat frame on the same route delivers `withheld|repair-<n>`.
  Actual: not even the warm-up frame on the granted route reaches the queue, so the differential never arms and the check is killed at the 60 s ceiling. The refusal leg and the repair leg are both ungraded.

Both checks share one blocking step: a frame sent on a deployed WEBSOCKET stage whose route targets an AWS (non-proxy) SQS integration produces no SQS message at all.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. sqs.CreateQueue, then GetQueueAttributes(QueueArn) for the queue ARN.
3. iam.CreateRole with a trust policy for apigateway.amazonaws.com and PutRolePolicy granting sqs:SendMessage on that queue ARN.
4. apigatewayv2.CreateApi(ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action'); CreateIntegration(IntegrationType='AWS', IntegrationMethod='POST', IntegrationUri='arn:<partition>:apigateway:<region>:sqs:path/<account>/<queue>', CredentialsArn=<role arn>, PassthroughBehavior='NEVER', TemplateSelectionExpression='\\$default', RequestTemplates={'$default': "Action=SendMessage&MessageBody=$util.urlEncode(\"$context.routeKey|$input.path('$.note')\")"}, RequestParameters={'integration.request.header.Content-Type': "'application/x-www-form-urlencoded'"}); CreateRoute for that route key, plus a $connect route on an AWS_PROXY Lambda integration with AuthorizationType='AWS_IAM'; CreateStage; CreateDeployment.
5. Open a SigV4-presigned (execute-api) RFC 6455 upgrade to the announced wss:// stage URL and send {"action": "<routeKey>", "note": "a b&c=d x", "ignored": "not rendered"}.
6. ReceiveMessage on the queue: expect one message whose Body is `<routeKey>|a b&c=d x`; observe an empty queue and the check hanging to the 60 s cap.
7. For the second check, add a twin route whose integration's CredentialsArn role grants only sqs:GetQueueAttributes, send one frame on each route, and expect only the granted one to arrive; then PutRolePolicy sqs:SendMessage on the withheld role and expect the same route to deliver.
8. Re-replay the two check ids in trace_ids.
