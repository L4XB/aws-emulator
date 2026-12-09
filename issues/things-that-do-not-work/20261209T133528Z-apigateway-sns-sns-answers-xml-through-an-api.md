Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__sns.stage-sns-list-topics-body-passes-through-unchanged apigateway__sns.stage-sns-invalid-next-token-rejected-with-sns-error-body apigateway__sns.test-invoke-sns-list-topics-returns-native-shape-before-deploy apigateway__sns.list-topics-service-proxy-stage-returns-the-sns-answer-unchanged apigateway__sns.test-invoke-of-an-unknown-sns-action-rejected-in-the-native-error-shape
Issue-Key: apigateway__sns.stage-sns-list-topics-body-passes-through-unchanged|_first_listing#21|AssertionError|raise AssertionError(f"stage never served a ListTopics body: status {status}, body {body!r:.300}")
Issue-Key: apigateway__sns.stage-sns-invalid-next-token-rejected-with-sns-error-body|_until_listing#23|AssertionError|raise AssertionError(f"plain GET never listed topics: {status} {body!r:.300}")
Issue-Key: apigateway__sns.test-invoke-sns-list-topics-returns-native-shape-before-deploy|_settled#21|AssertionError|raise AssertionError(f"test invoke never returned a listing: {status} {body!r:.300}")
Issue-Key: apigateway__sns.list-topics-service-proxy-stage-returns-the-sns-answer-unchanged|_first_answer#22|Timeout|time.sleep(2)
Issue-Key: apigateway__sns.test-invoke-of-an-unknown-sns-action-rejected-in-the-native-error-shape|_all_topics#20|Timeout|time.sleep(2)
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway__sns: SNS answers XML through an API Gateway AWS integration where AWS answers its native JSON (ListTopicsResponse / ErrorResponse)

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTopics

## Description
Cause 1 of 1: SNS serves the query-protocol XML document to an API Gateway AWS integration (and to TestInvokeMethod) where AWS serves SNS's native JSON, so an SNS service-proxy stage never passes the recorded body through.
AWS: an API Gateway AWS integration to SNS calls SNS with JSON output requested, and SNS answers its native JSON document, which the stage passes through unchanged. For ListTopics the body is {"ListTopicsResponse": {"ListTopicsResult": {"Topics": [{"TopicArn": ...}], "NextToken": ...}, "ResponseMetadata": {"RequestId": ...}}} — exactly those keys, Topics entries carrying only TopicArn, NextToken null on the last page, and RequestId a lowercase UUID. A refusal comes back in the same family: an unknown action answers {"Error": {"Code": "InvalidAction", "Message": "Could not find operation <action> for version 2010-03-31", "Type": "Sender"}, "RequestId": ...} — the Code/Type and the sentence are fixed text, the action name comes from the request — and an invalid NextToken answers SNS's InvalidParameter error document selected by the 4xx integration response. TestInvokeMethod on the same integration returns the same native JSON.
Emulator: answers the query-protocol XML instead — '<ListTopicsResponse xmlns="http://sns.amazonaws.com/doc/2010-03-31/"><ListTopicsResult><Topics><member ...><TopicArn>...</TopicArn></member></Topics></ListTopicsResult><ResponseMetadata>...' — for the plain GET through the stage, for the paged listing, and for TestInvokeMethod; the two checks that poll for a JSON body (the service-proxy listing and the unknown-action error shape) are killed at the 60 s budget because the JSON they wait for never arrives.
Why: an SNS service-proxy API is built precisely so clients can consume SNS's answer directly; serving XML breaks every consumer that parses JSON (and every mapping template that reads $input.path on the JSON shape), turns the documented error document into unparseable XML, and makes paging impossible because NextToken is never read.
Fix: the SNS query-protocol response serializer's output-format selection (and the Accept/JSON negotiation the API Gateway AWS-integration caller uses) — serve SNS's native JSON document (ListTopicsResponse/ErrorResponse envelopes with ResponseMetadata.RequestId) when JSON output is requested, so the AWS integration and TestInvokeMethod pass it through unchanged.
Traces: apigateway__sns.stage-sns-list-topics-body-passes-through-unchanged, apigateway__sns.stage-sns-invalid-next-token-rejected-with-sns-error-body, apigateway__sns.test-invoke-sns-list-topics-returns-native-shape-before-deploy, apigateway__sns.list-topics-service-proxy-stage-returns-the-sns-answer-unchanged, apigateway__sns.test-invoke-of-an-unknown-sns-action-rejected-in-the-native-error-shape.

## Evidence
Behavioral suite: '### apigateway__sns' 0/5 (0%), all five failing, none 'ALREADY FILED' or 'OWNED by'.

  [mismatch] stage-sns-list-topics-body-passes-through-unchanged — "stage never served a ListTopics body: status 200, body '<ListTopicsResponse xmlns=\"http://sns.amazonaws.com/doc/2010-03-31/\"><ListTopicsResult><Topics><member ...><TopicArn>arn:aws:sns:us-west-2:000000000000:sim2real-xsvc-lt-<id></TopicArn></member></Topics></ListTopicsResult><ResponseMetadata><Reques..." (the check requires a JSON object with the single key 'ListTopicsResponse')
  [mismatch] stage-sns-invalid-next-token-rejected-with-sns-error-body — 'plain GET never listed topics: 200 \'<ListTopicsResponse xmlns=...\'' (same requirement)
  [mismatch] test-invoke-sns-list-topics-returns-native-shape-before-deploy — 'test invoke never returned a listing: 200 \'<ListTopicsResponse xmlns=...\'' (the check requires out['body'] to start with {"ListTopicsResponse")
  [mismatch] list-topics-service-proxy-stage-returns-the-sns-answer-unchanged — 'Check timed out after 60.0s' while polling for a body starting {"ListTopicsResponse"
  [mismatch] test-invoke-of-an-unknown-sns-action-rejected-in-the-native-error-shape — 'Check timed out after 60.0s'; its asserted refusal is {"Error": {"Code": "InvalidAction", "Message": "Could not find operation <action> for version 2010-03-31", "Type": "Sender"}, "RequestId": <id>}

Topic ARNs, request ids and api ids are per-run values; the JSON envelope, its key set and the error Code/Message/Type are the requirement.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Create an SNS topic and a REST API whose GET /topics is an AWS integration to arn:aws:apigateway:<region>:sns:action/ListTopics with a role allowing sns:ListTopics, add a 200 integration response with an empty selectionPattern and deploy.
3. GET the stage path. Expect the body to be SNS's native JSON {"ListTopicsResponse": {"ListTopicsResult": {"Topics": [...], "NextToken": ...}, "ResponseMetadata": {"RequestId": ...}}}; actual: the query-protocol XML <ListTopicsResponse xmlns="http://sns.amazonaws.com/doc/2010-03-31/">...
4. Repeat through TestInvokeMethod (same expectation), and point the integration at an unknown SNS action: expect {"Error": {"Code": "InvalidAction", "Message": "Could not find operation <action> for version 2010-03-31", "Type": "Sender"}, "RequestId": ...}; actual XML / no JSON ever arrives.
