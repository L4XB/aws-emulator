Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url|_poll_refused#12|Timeout|time.sleep(2)
Issue-Key: route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served|_child_failures#11|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 71f43dff02cb2adcfa2c86223f9124f3b0aab001

# route53: GetHealthCheckLastFailureReason never reports per-checker failure observations for an endpoint health check, so both last-failure-reason scenarios exhaust their budget

> _Note: this issue was identified against the code base at commit `71f43dff02cb2adcfa2c86223f9124f3b0aab001`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHealthCheckLastFailureReason

## Description
Cause 1 of 1: an endpoint (HTTPS) health check whose endpoint refuses unsigned requests never accumulates HealthCheckObservations, so every poll of GetHealthCheckLastFailureReason keeps answering without the per-checker 403 failures AWS reports and both scenarios run out their budget with nothing graded. Failing checks: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url, route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served.

AWS: Smithy GetHealthCheckLastFailureReason — GET /2013-04-01/healthcheck/{HealthCheckId}/lastfailurereason, 200, output member HealthCheckObservations (required list), errors InvalidInput (400) and NoSuchHealthCheck (404). For a Type=HTTPS health check on a FullyQualifiedDomainName whose endpoint answers 403 to unsigned requests, AWS returns one observation per health checker: Region drawn from the HealthCheckRegion enum (us-east-1, us-west-1, us-west-2, eu-west-1, ap-southeast-1, ap-southeast-2, ap-northeast-1, sa-east-1), a checker IPAddress distinct per observation and distinct from the endpoint address, and StatusReport{Status, CheckedTime} where Status is the fixed text "Failure: HTTP Status Code 403, Forbidden. Resolved IP: " followed by the variable endpoint IP the checker resolved, and CheckedTime lies within the health check's lifetime. With no Regions list configured, every checker Region probes, so at least three distinct Regions report. The two per-run values here (the checker IPs and the resolved endpoint IP, and CheckedTime) are variable parts filled from state — the fixed text and the per-checker/per-Region structure are the requirement. For a Type=CALCULATED health check AWS refuses with InvalidInput and the message "Invalid parameter : To get the status of a calculated health check, use either the Route 53 console or the CloudWatch console. The GetHealthCheckStatus action can't return the health of calculated health checks." After DeleteHealthCheck the same call answers NoSuchHealthCheck with "A health check with id <id> does not exist." (<id> taken from the request).

Emulator: both checks were killed at their 60.0s budget. The only loop in each is the GetHealthCheckLastFailureReason poll (_poll_refused / _child_failures), which waits for every observation's StatusReport.Status to be the 403 failure with a parseable resolved IP from at least three checker Regions; it never converges, so the emulator never produces those observations for an endpoint health check it is serving. Everything gated behind the poll is therefore also unverified: the distinctness of checker IPAddress per observation, CheckedTime being inside the health check's lifetime, the Regions being only checker Regions, the post-delete NoSuchHealthCheck refusal, and (in the calculated-parent check) the second InvalidInput refusal once the child has reported.

Why: a client that drives Route 53 DNS failover reads this operation to learn why an endpoint was judged unhealthy and from where. Against the emulator it never learns anything: there is no per-checker evidence, no Region coverage and no failure text, so health-check diagnostics and any logic keyed on the 403/Resolved-IP status string silently never fire, and callers that poll for them hang instead of being answered.

Fix: the route53 GetHealthCheckLastFailureReason handler and the health-check state/probing component behind it — endpoint health checks must accumulate per-checker observations (one per checker Region, each with its own checker IPAddress, a CheckedTime, and a Status carrying the probe outcome and the resolved endpoint IP) and the handler must project them into HealthCheckObservations.

Traces: the two checks listed above, both killed at the 60s budget while polling GetHealthCheckLastFailureReason.

## Evidence
Expected (AWS): GetHealthCheckLastFailureReason(HealthCheckId=<HTTPS health check of an endpoint answering 403>) -> 200 with HealthCheckObservations holding one entry per health checker, Region in the HealthCheckRegion enum, at least 3 distinct Regions, a distinct IPAddress per observation, and StatusReport.Status == "Failure: HTTP Status Code 403, Forbidden. Resolved IP: <resolved endpoint IP>" with CheckedTime inside the health check's lifetime.
Actual (emulator): the condition is never reached — both checks are killed at 60.0s while polling, so no set of observations matching AWS's shape is ever served.
Replay output: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url — "Check timed out after 60.0s"; route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served — "Check timed out after 60.0s". The polling helpers that never converge are _poll_refused (line ~112) and _child_failures (line ~878), both of which call get_health_check_last_failure_reason in a loop.

## Steps to Reproduce
1. lambda/iam: create a function with a function URL whose AuthType=AWS_IAM, so unsigned requests to its hostname answer 403.
2. route53: CreateHealthCheck(HealthCheckConfig={Type: "HTTPS", FullyQualifiedDomainName: <that hostname>, Port: 443, ResourcePath: "/", EnableSNI: true, RequestInterval: 30, FailureThreshold: 1}).
3. Poll GetHealthCheckLastFailureReason(HealthCheckId=<id>) — it never returns observations whose StatusReport.Status is "Failure: HTTP Status Code 403, Forbidden. Resolved IP: <ip>" from three or more checker Regions, each with its own IPAddress.
4. Also create a CALCULATED health check with ChildHealthChecks=[<that id>] and call GetHealthCheckLastFailureReason on the parent; and after DeleteHealthCheck call it again on the deleted id — neither the InvalidInput calculated-health-check refusal nor the NoSuchHealthCheck refusal can be observed because step 3 never settles.
