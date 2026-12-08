Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 998b08cce78e1b5dc0230333f2630e546a06dd13

# StartCommandExecution's targetArn thing-name refusal breaks the message rule its own function doc states: a fixed sentence quoting ThingName's anchored pattern instead of reading the supplied value back

_Filed: 2026-12-08T12:09:33Z_
_Operation: StartCommandExecution | Class: error-response_

> _Note: this issue was identified against the code base at commit `998b08cce78e1b5dc0230333f2630e546a06dd13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`thing_name_from_target_arn` has three refusal branches for a `targetArn` the operation cannot target. Two of them build the message this crate says the operation builds — the reading of the supplied value plus "not supported as a target" — and the third one does not.

The third branch fires when the ARN IS an IoT `thing` ARN carrying a name, but the name does not satisfy `ThingName` (a `!` in it, or more than 128 characters). It answers 400 `ValidationException` with the hand-written sentence `targetArn names a thing whose name is not 1..128 characters matching ^[a-zA-Z0-9:_-]+$`. Three rules this crate states are broken by that one sentence:

1. The function's own doc says every other value "is refused with the modeled `ValidationException`, whose message reads the supplied value back ([`unsupported_target_message`])" — this message carries NO part of the request at all, so two different malformed thing names (`thing/bad!name` and a 129-character name) are refused with one byte-identical sentence. `unsupported_target_message`'s doc states the opposite as the reason it is request-derived: "two rejections of two different values are distinguishable rather than one fixed template", and the suite asserts exactly that for the other two branches.

2. It quotes `^[a-zA-Z0-9:_-]+$` — the model's ANCHORED text. This crate states, for that exact text, that the expression this plane publishes for the shape is the UNANCHORED run: `src/service/stated_refusal.rs` maps `MODEL_THING_NAME_PATTERN` ("`ThingName`'s `@pattern` as the MODEL writes it … which is also the text `DetailsKey` declares") through `service_common::validation::unanchored`, and the shared status-detail refusal renders the same declared text unanchored "for every other member of this family targeting the same text". So one shape's pattern reaches clients from this one crate in two different forms.

3. It words a constraint in a sentence of this plane's own, stating the bound, where this crate's other handler-applied constraint check (`crate::state::check_describe_job_id`) deliberately uses the framework's counted envelope and clause over the member and the value the request sent, "rather than in a sentence of this plane's own", and `step_timeout_refusal` deliberately "states no bound".

The branch is reachable on input the model allows (`TargetArn` is `length 0..2048` with no pattern, so any thing name arrives) and no test pins its message, so the sentence can be brought into line with the two sibling branches without changing any asserted response.

## Evidence

The rule, in the doc of the very function that breaks it — services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/src/ops/start_command_execution.rs:221-225: "/// The thing name `target_arn` names, as the device whose queue the execution is / enqueued on. `targetArn` is documented as \"the ARN of the device where the command execution is occurring\" … anything else is refused with the modeled `ValidationException`, whose message reads the supplied value back ([`unsupported_target_message`])."

The same rule stated as the reason the message is request-derived — same file:159-167: "/// The 400 message the service builds for a `targetArn` it cannot target: it says how the service READ the supplied value, then that the value is not a target. /// Both halves come FROM THE REQUEST, so a caller (or an operator reading a log) can see what it passed, and two rejections of two different values are distinguishable rather than one fixed template."

The branch that breaks it — same file:252-262: "// The ARN's resource segment has to satisfy `ThingName` for the execution to be reachable through the `/things/{thingName}` operations. … if !::service_common::iot_job_executions::is_modeled_thing_name(thing_name) { return Err(invalid(&format!( \"names a thing whose name is not 1..{} characters matching ^[a-zA-Z0-9:_-]+$\", ::service_common::iot_job_executions::MAX_THING_NAME_LEN ))); }" with the one-use closure at :227-229: "let invalid = |why: &str| -> StartCommandExecutionError { invalid_request(format!(\"targetArn {why}\")) };" — the full sentence is `targetArn names a thing whose name is not 1..128 characters matching ^[a-zA-Z0-9:_-]+$`, while the sibling branches at :236 and :246-250 call `invalid_target_arn_message(target_arn)` / `unsupported_target_type_message(resource_type)`.

The published form of that pattern, as THIS crate states it — src/service/stated_refusal.rs:31-34: "/// `ThingName`'s `@pattern` as the MODEL writes it …, which is also the text `DetailsKey` declares. const MODEL_THING_NAME_PATTERN: &str = \"^[a-zA-Z0-9:_-]+$\";" and :44-47: "* `ThingName` (and `DetailsKey`, which declares the same text) is published as the unanchored run the model wrapped, which `service_common::validation::unanchored` renders from that text;" applied at :58: "MODEL_THING_NAME_PATTERN => Some(::service_common::validation::unanchored(declared))," — pinned by the test at :114-135 expecting "[a-zA-Z0-9:_-]+".

The same declared text, published unanchored for the sibling refusal this plane's handlers raise — services/common/src/iot_job_executions.rs:330-333: "/// `DetailsKey`'s declared pattern, as a refusal states it … pub const STATUS_DETAIL_NAME_PATTERN: &str = \"^[a-zA-Z0-9:_-]+$\";" and :368-373: "/// The `@pattern` is quoted in the form this family PUBLISHES for the shape — the expression without the whole-value pair the model wraps it in ([`crate::validation::unanchored`]) … for a status-detail name and for every other member of this family targeting the same text.", used at :385: "Some(&crate::validation::unanchored(STATUS_DETAIL_NAME_PATTERN)),".

The crate's rule for a constraint a HANDLER applies — src/state.rs:165-172: "/// Check a read's `jobId` against what its member admits … and answer `Err` with the message a request-validation refusal carries: the framework's own counted envelope and clause over this member and the value the request sent … It states the constraint the MODEL declares, so it is worded by the layer that reports every other declared constraint rather than in a sentence of this plane's own"; and src/ops/types/… aside, `step_timeout_refusal` (services/common/src/iot_job_executions.rs:208-216) states "The sentence states no bound."

Test coverage: tests/all/command_execution_validation.rs:269-398 (`an_unsupported_target_is_read_back_in_the_refusal`) covers only the other two branches — all 13 rows assert `format!("{reading} not supported as a target")` with `reading` either "Resource type <type>" or "Invalid target arn <value>" — and asserts the distinguishability rule at :379-387: "// Two rejections of two different targets are DISTINGUISHABLE, which a fixed template could not be … assert_eq!(distinct.len(), 12, …)". A grep of the whole crate for "names a thing" / "is not 1.." matches only start_command_execution.rs:259-260, so this branch's message is pinned by no test.

## Steps to Reproduce

1. Build an emulator whose shared IoT command index holds arn:aws:iot:us-east-1:111122223333:command/reboot (the same seeding tests/all/support.rs:50 does).
2. POST /command-executions with {"targetArn": "arn:aws:iot:us-east-1:111122223333:thing/bad!name", "commandArn": "arn:aws:iot:us-east-1:111122223333:command/reboot"} — the start is refused 400 ValidationException with message "targetArn names a thing whose name is not 1..128 characters matching ^[a-zA-Z0-9:_-]+$": no part of the request is read back, and the pattern is quoted with the model's ^...$ anchors rather than in the unanchored form src/service/stated_refusal.rs:58 publishes for that shape.
3. Repeat with {"targetArn": "arn:aws:iot:us-east-1:111122223333:thing/" + "x".repeat(129)} — the message is byte-identical, so the two rejected values are indistinguishable, contrary to the rule tests/all/command_execution_validation.rs:379-387 asserts for the other target refusals.
4. Contrast with a target the sibling branches refuse: POST with {"targetArn": "arn:aws:s3:us-east-1:111122223333:thing/laser-1"} answers "Invalid target arn arn:aws:s3:us-east-1:111122223333:thing/laser-1 not supported as a target", and with {"targetArn": "arn:aws:iot:us-east-1:111122223333:job/upgrade-42"} answers "Resource type job not supported as a target" — both read the request back, as start_command_execution.rs:221-225 says every refusal of this member does.
5. Contrast the pattern form with a boundary refusal of the same shape's text: GET /things/bad!name/jobs quotes "[a-zA-Z0-9:_-]+" (src/service/stated_refusal.rs:58 and its test at :114-135), while the start above quotes "^[a-zA-Z0-9:_-]+$".
