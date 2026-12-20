// SPDX-License-Identifier: CC0-1.0

//! `awsgluedq`: the DATA QUALITY transform a Glue ETL script evaluates a ruleset with.
//!
//! "You can use the `EvaluateDataQuality` transform in your AWS Glue ETL job" — a script
//! imports it as `from awsgluedq.transforms import EvaluateDataQuality` and applies it to a
//! frame with a DQDL ruleset — so a Glue Spark image ships this package beside the `awsglue`
//! one ([`super`]), and a script that imports it finds it here.
//!
//! Nothing here is synthesised: the transform READS the rules the script wrote and CHECKS each
//! one against the records the frame really holds, counting the rows, measuring how complete or
//! unique a column is and testing the values it carries — the same rule types, metric names and
//! failure wording as the service's own host-side evaluation of a ruleset
//! ([`crate::state::data_quality_rules`]), because a rule means one thing whichever side
//! evaluates it. A rule type neither side can decide from the records raises, so the run FAILS
//! carrying that rather than reporting a pass nothing computed.
//!
//! The reading is written TWICE for one reason: this half of it runs inside the contained
//! interpreter, over the frame's own records, where nothing of the host is reachable — a script
//! evaluates a ruleset over the frame it holds, and no API of this service evaluates one over
//! records a caller supplies. DQDL is proprietary to this service and no published package
//! parses it, so the guest's half is read here rather than through a dependency, and it is
//! BOUNDED the way the host's is: it reads at most a stated number of characters, nests no
//! deeper than a stated depth and never recurses, so a ruleset a caller wrote bounds neither
//! the memory nor the stack one evaluation takes.
//!
//! What the transform ANSWERS is one record per rule — the rule as its author wrote it, the
//! outcome, the reason a failed rule gives and the metrics the check measured — which is the
//! frame AWS documents it hands back.
//!
//! What it PUBLISHES is decided by `publishing_options`:
//!
//! * `enableDataQualityResultsPublishing`, "Default: true", decides whether the result goes to
//!   the data quality result store. A run that leaves it on publishes the result through the
//!   operation this service publishes a data quality result with
//!   (`PublishDataQualityResultV2`, "AWS Glue Data Quality uses this operation to publish a
//!   data quality result"), so `GetDataQualityResultV2` reports what the run evaluated; a run
//!   that turns it OFF publishes nothing at all, and the result store holds nothing for it —
//!   the result is withheld, and the script still has it as the frame.
//! * `dataQualityEvaluationContext` names the result, which is the `EvaluationContext` a
//!   published result carries.
//! * `resultsS3Prefix`, where stated, is where the result document is written as an object.
//! * `enableDataQualityCloudWatchMetrics` asks for metrics this emulator publishes none of, so
//!   a run that asks for them is REFUSED naming the option rather than answered a success for
//!   work nothing did — the way the library refuses every other option it performs nothing for
//!   ([`super::table_data`]).

/// The modules this emulator puts on a job script's import path for the data quality
/// transform: the `awsgluedq` package and the transforms under it.
pub(super) const AWSGLUEDQ_MODULES: [(&str, &str); 3] = [
    ("awsgluedq/__init__.py", AWSGLUEDQ_SOURCE),
    ("awsgluedq/_dqdl.py", DQDL_SOURCE),
    ("awsgluedq/transforms.py", DQ_TRANSFORMS_SOURCE),
];

/// `awsgluedq`: the package AWS Glue ships the data quality transform in.
const AWSGLUEDQ_SOURCE: &str = r#"
"""The `awsgluedq` package, as this emulator supplies it on a job script's import path."""
"#;

/// `awsgluedq._dqdl`: reading a DQDL ruleset, and checking one of its rules against records.
///
/// The rule types, the metric names and the failure wording are the ones the service's own
/// evaluation of a ruleset uses ([`crate::state::data_quality_rules`]): a rule means one thing
/// whichever side checks it, so a script that checks `RowCount > 0` over a frame and a
/// `StartDataQualityRulesetEvaluationRun` over the same table answer the same way.
const DQDL_SOURCE: &str = r##"
"""Reading a DQDL ruleset, and checking one of its rules against a frame's records."""


class InvalidRuleset(Exception):
    """Text that is no DQDL ruleset, or a rule this evaluation cannot decide."""


# How much of a ruleset is read, and how deeply its brackets may nest: a ruleset is text a
# caller wrote, so what reading one costs is bounded here the way the service's own reading of
# one is bounded.
MAX_RULESET_CHARS = 65536
MAX_NESTING = 32

# How a DQDL rule list opens.
RULES_KEYWORD = "Rules"

# The metric namespaces a check reports what it measured under: a metric of the whole dataset,
# and a metric of one column. The names are the ones a data quality result reports
# (`DataQualityRuleResult$EvaluatedMetrics`).
DATASET_METRIC = "Dataset.*.%s"
COLUMN_METRIC = "Column.%s.%s"

# The metric each rule type measures, named after the rule type that states a condition on it.
METRIC_ROW_COUNT = "RowCount"
METRIC_COLUMN_COUNT = "ColumnCount"
METRIC_COMPLETENESS = "Completeness"
METRIC_UNIQUENESS = "Uniqueness"
METRIC_DISTINCT_VALUES_COUNT = "DistinctValuesCount"
METRIC_MINIMUM = "Minimum"
METRIC_MAXIMUM = "Maximum"


def rules_of(ruleset):
    """The rules a DQDL ruleset declares, each as the text its author wrote for it.

    A ruleset declares its rules as one comma-separated list introduced by `Rules = [ ... ]`,
    so the rules are the entries of THAT list: a comma inside a rule's own brackets or quoted
    string belongs to the rule. A comment runs from `#` to the end of its line and declares
    nothing.
    """
    text = str(ruleset or "")[:MAX_RULESET_CHARS]
    opened = _rule_list_start(text)
    if opened is None:
        raise InvalidRuleset("the ruleset declares no %s = [ ... ] list" % RULES_KEYWORD)
    rules = []
    entry = []
    depth = 0
    quote = None
    comment = False
    escaped = False
    closed = False
    for character in text[opened:]:
        if comment:
            comment = character != "\n"
            continue
        if quote is not None:
            entry.append(character)
            if escaped:
                escaped = False
            elif character == "\\":
                escaped = True
            elif character == quote:
                quote = None
            continue
        if character in ('"', "'"):
            quote = character
            entry.append(character)
            continue
        if character == "#":
            comment = True
            continue
        if character in "[(":
            depth += 1
            if depth > MAX_NESTING:
                raise InvalidRuleset("the ruleset nests deeper than this reading follows")
            entry.append(character)
            continue
        if character in ")":
            depth -= 1
            entry.append(character)
            continue
        if character == "]":
            if depth == 0:
                closed = True
                break
            depth -= 1
            entry.append(character)
            continue
        if character == "," and depth == 0:
            rules.append("".join(entry).strip())
            entry = []
            continue
        entry.append(character)
    if not closed or quote is not None:
        raise InvalidRuleset("the ruleset's rule list is not terminated")
    last = "".join(entry).strip()
    if last:
        rules.append(last)
    return [rule for rule in rules if rule]


def _rule_list_start(text):
    """The index just past the `[` of the rule list, or `None` for text declaring none."""
    searched = 0
    while True:
        at = text.find(RULES_KEYWORD, searched)
        if at < 0:
            return None
        searched = at + len(RULES_KEYWORD)
        before = text[at - 1] if at > 0 else " "
        if before.isalnum() or before == "_":
            continue
        opened = text.find("[", searched)
        if opened < 0:
            return None
        return opened + 1


def tokens_of(rule):
    """One rule's text as its tokens: words, quoted literals, operators and punctuation."""
    tokens = []
    characters = list(str(rule or ""))
    index = 0
    while index < len(characters):
        character = characters[index]
        index += 1
        if character.isspace():
            continue
        if character in ('"', "'"):
            literal = []
            escaped = False
            terminated = False
            while index < len(characters):
                inside = characters[index]
                index += 1
                if escaped:
                    literal.append(inside)
                    escaped = False
                elif inside == "\\":
                    escaped = True
                elif inside == character:
                    terminated = True
                    break
                else:
                    literal.append(inside)
            if not terminated:
                raise InvalidRuleset("a rule carries an unterminated string literal")
            tokens.append(("text", "".join(literal)))
            continue
        if character in "[],":
            tokens.append(("punctuation", character))
            continue
        if character in "=!<>":
            operator = character
            if index < len(characters) and characters[index] == "=":
                operator += "="
                index += 1
            elif character == "<" and index < len(characters) and characters[index] == ">":
                operator += ">"
                index += 1
            tokens.append(("operator", operator))
            continue
        word = [character]
        while index < len(characters):
            following = characters[index]
            if following.isspace() or following in '"\'[],=!<>':
                break
            word.append(following)
            index += 1
        tokens.append(("word", "".join(word)))
    if not tokens:
        raise InvalidRuleset("a rule carries no text at all")
    return tokens


def _number(value):
    """`value` as the number a condition is checked against, or `None` when it is none."""
    try:
        return float(str(value).strip())
    except (TypeError, ValueError):
        return None


def _compare(operator, measured, against):
    """Whether `measured` compares to `against` the way `operator` asks."""
    if operator in ("=", "=="):
        return measured == against
    if operator in ("!=", "<>"):
        return measured != against
    if operator == ">":
        return measured > against
    if operator == ">=":
        return measured >= against
    if operator == "<":
        return measured < against
    if operator == "<=":
        return measured <= against
    raise InvalidRuleset("a rule states the comparison %r, which is none" % operator)


def _listed(tokens):
    """The values of a bracketed list, each as the text it was written as."""
    if not tokens or tokens[0] != ("punctuation", "["):
        raise InvalidRuleset("a rule states a list that opens with no bracket")
    values = []
    for kind, token in tokens[1:]:
        if (kind, token) == ("punctuation", "]"):
            return values
        if (kind, token) == ("punctuation", ","):
            continue
        values.append(token)
    raise InvalidRuleset("a rule states a list that is not closed")


class Condition(object):
    """A condition a rule states on a number: a comparison, a span, or a set of numbers."""

    def __init__(self, tokens):
        kind, token = tokens[0]
        rest = tokens[1:]
        if kind == "operator":
            if len(rest) != 1:
                raise InvalidRuleset("a rule compares against %r, which is no number" % (rest,))
            against = _number(rest[0][1])
            if against is None:
                raise InvalidRuleset("a rule compares against %r, which is no number" % rest[0][1])
            self.check = lambda measured: _compare(token, measured, against)
            self.bound = token
            return
        keyword = str(token).lower()
        if keyword == "between" and len(rest) == 3 and str(rest[1][1]).lower() == "and":
            lower = _number(rest[0][1])
            upper = _number(rest[2][1])
            if lower is None or upper is None:
                raise InvalidRuleset("a rule states a span over %r, which is no span" % (rest,))
            self.check = lambda measured: lower < measured < upper
            self.bound = "between"
            return
        if keyword == "in":
            numbers = [_number(value) for value in _listed(rest)]
            if any(number is None for number in numbers):
                raise InvalidRuleset("a rule states a set holding something that is no number")
            self.check = lambda measured: measured in numbers
            self.bound = "in"
            return
        raise InvalidRuleset("a rule states the condition %r, which this reading does not read"
                             % keyword)


class ValueCondition(object):
    """A condition a rule states on a column's VALUES, over numbers or over text."""

    def __init__(self, tokens):
        kind, token = tokens[0]
        rest = tokens[1:]
        keyword = str(token).lower() if kind == "word" else ""
        if keyword == "in":
            admitted = _listed(rest)
            self.check = lambda value: value is not None and str(value) in admitted
            self.bound = None
            return
        if keyword == "not" and rest and str(rest[0][1]).lower() == "in":
            admitted = _listed(rest[1:])
            self.check = lambda value: value is not None and str(value) not in admitted
            self.bound = None
            return
        if kind == "operator" and len(rest) == 1 and rest[0][0] == "text":
            against = rest[0][1]
            if token in ("=", "=="):
                self.check = lambda value: value is not None and str(value) == against
            elif token in ("!=", "<>"):
                self.check = lambda value: value is not None and str(value) != against
            else:
                raise InvalidRuleset("a rule compares text with %r, which it cannot" % token)
            self.bound = None
            return
        numeric = Condition(tokens)
        def check(value, numeric=numeric):
            number = None if value is None else _number(value)
            return number is not None and numeric.check(number)
        self.check = check
        # A condition bounding the values from one side is decided by the extremum on that
        # side, which is what checking such a rule measures over the records.
        self.bound = numeric.bound


def _cells(records, columns, column):
    """Every record's value of `column`, or `None` when the frame declares no such column."""
    declared = None
    for name in columns:
        if name == column or name.lower() == str(column).lower():
            declared = name
            break
    if declared is None:
        return None, None
    return declared, [record.get(declared) for record in records]


def _completeness(cells):
    """The fraction of records in which the column holds a value."""
    if not cells:
        return 1.0
    held = len([cell for cell in cells if cell is not None])
    return float(held) / float(len(cells))


def _uniqueness(cells):
    """The fraction of the column's values that occur exactly once."""
    held = [str(cell) for cell in cells if cell is not None]
    if not held:
        return 1.0
    once = 0
    for value in set(held):
        if held.count(value) == 1:
            once += 1
    return float(once) / float(len(held))


def _extremum(cells, bound):
    """The extremum a one-sided condition is decided by, with the metric it is reported under."""
    numbers = [_number(cell) for cell in cells if cell is not None]
    numbers = [number for number in numbers if number is not None]
    if not numbers:
        return None
    if bound in (">", ">="):
        return (METRIC_MINIMUM, min(numbers))
    if bound in ("<", "<="):
        return (METRIC_MAXIMUM, max(numbers))
    return None


def _column_of(tokens):
    """The column a rule names — a quoted name — and the rest of its tokens."""
    if not tokens or tokens[0][0] != "text":
        raise InvalidRuleset("a rule names its column as a quoted name, and this one does not")
    return tokens[0][1], tokens[1:]


def evaluate(rule, records, columns):
    """Check one DQDL rule against `records`, answering `(passed, metrics)`.

    `metrics` is what the check MEASURED over the records, under the name the metric is
    reported by — empty for a rule type decided off the schema alone.
    """
    tokens = tokens_of(rule)
    kind, first = tokens[0]
    if kind != "word":
        raise InvalidRuleset("a rule opens with its type, and %r is none" % (first,))
    rest = tokens[1:]
    rule_type = str(first).lower()
    if rule_type == "rowcount":
        measured = float(len(records))
        return Condition(rest).check(measured), {DATASET_METRIC % METRIC_ROW_COUNT: measured}
    if rule_type == "columncount":
        measured = float(len(columns))
        return Condition(rest).check(measured), {DATASET_METRIC % METRIC_COLUMN_COUNT: measured}
    if rule_type == "columnexists":
        column, rest = _column_of(rest)
        if rest:
            raise InvalidRuleset("a ColumnExists rule states nothing beyond its column")
        declared, _cell_values = _cells(records, columns, column)
        return declared is not None, {}
    if rule_type in ("iscomplete", "isunique", "completeness", "uniqueness",
                     "distinctvaluescount", "columnvalues"):
        column, rest = _column_of(rest)
        declared, cells = _cells(records, columns, column)
        if declared is None:
            raise InvalidRuleset("a rule names the column %r, which the frame does not hold"
                                 % column)
        if rule_type == "iscomplete":
            if rest:
                raise InvalidRuleset("an IsComplete rule states nothing beyond its column")
            measured = _completeness(cells)
            return measured >= 1.0, {COLUMN_METRIC % (declared, METRIC_COMPLETENESS): measured}
        if rule_type == "isunique":
            if rest:
                raise InvalidRuleset("an IsUnique rule states nothing beyond its column")
            measured = _uniqueness(cells)
            return measured >= 1.0, {COLUMN_METRIC % (declared, METRIC_UNIQUENESS): measured}
        if rule_type == "completeness":
            measured = _completeness(cells)
            return (Condition(rest).check(measured),
                    {COLUMN_METRIC % (declared, METRIC_COMPLETENESS): measured})
        if rule_type == "uniqueness":
            measured = _uniqueness(cells)
            return (Condition(rest).check(measured),
                    {COLUMN_METRIC % (declared, METRIC_UNIQUENESS): measured})
        if rule_type == "distinctvaluescount":
            measured = float(len(set(str(cell) for cell in cells if cell is not None)))
            return (Condition(rest).check(measured),
                    {COLUMN_METRIC % (declared, METRIC_DISTINCT_VALUES_COUNT): measured})
        condition = ValueCondition(rest)
        passed = all(condition.check(cell) for cell in cells)
        metrics = {}
        extremum = _extremum(cells, condition.bound)
        if extremum is not None:
            metrics[COLUMN_METRIC % (declared, extremum[0])] = extremum[1]
        return passed, metrics
    raise InvalidRuleset(
        "the rule type %r is one this emulator's data quality evaluation cannot decide" % first
    )
"##;

/// `awsgluedq.transforms`: the transform itself.
const DQ_TRANSFORMS_SOURCE: &str = r#"
"""The data quality transform a Glue ETL script evaluates a ruleset with."""

import json
import sys

import boto3
from awsglue.dynamicframe import DynamicFrame
from awsgluedq import _dqdl

# The outcome a rule's record reports, as the result frame spells it.
OUTCOME_PASSED = "Passed"
OUTCOME_FAILED = "Failed"

# The columns the result frame declares, in order: the rule as its author wrote it, the
# outcome, the reason a failed rule gives and the metrics the check measured.
RESULT_COLUMNS = [
    ("Rule", "string"),
    ("Outcome", "string"),
    ("FailureReason", "string"),
    ("EvaluatedMetrics", "map"),
]

# The publishing options a caller states, as AWS names them.
RESULTS_PUBLISHING_OPTION = "enableDataQualityResultsPublishing"
CLOUDWATCH_METRICS_OPTION = "enableDataQualityCloudWatchMetrics"
EVALUATION_CONTEXT_OPTION = "dataQualityEvaluationContext"
RESULTS_PREFIX_OPTION = "resultsS3Prefix"
PUBLISHING_OPTIONS = (
    RESULTS_PUBLISHING_OPTION,
    CLOUDWATCH_METRICS_OPTION,
    EVALUATION_CONTEXT_OPTION,
    RESULTS_PREFIX_OPTION,
)

# The additional options this transform honours: a tuning hint changes how the evaluation is
# performed and nothing it computes, so it is accepted and nothing else is.
HONOURED_ADDITIONAL_OPTIONS = ("performanceTuning.caching",)

# The job argument the SERVICE supplies on a script's command line, which names the job a run
# belongs to: the label a published result carries for where it was evaluated.
JOB_NAME_ARGUMENT = "JOB_NAME"

# What a published result is labelled with when the script was given no job name: the context
# the evaluation itself names.
EVALUATION_CONTEXT_LABEL = "EvaluationContext"
JOB_NAME_LABEL = "JobName"


def _truthy(value, absent):
    """A publishing flag, whether it arrived as a boolean or as its text."""
    if value is None:
        return absent
    if isinstance(value, bool):
        return value
    return str(value).strip().lower() in ("true", "1")


def _refuse_unhonoured(given, honoured, what):
    """Refuse the options `given` that are not among `honoured`."""
    extra = sorted(str(name) for name in (given or {}) if str(name) not in honoured)
    if extra:
        raise ValueError(
            "this emulator %s; the options %r are not ones it honours" % (what, extra)
        )


def _job_name():
    """The job this run belongs to, off the command line the service supplied."""
    arguments = list(sys.argv)
    for index, token in enumerate(arguments):
        if token == "--" + JOB_NAME_ARGUMENT and index + 1 < len(arguments):
            return arguments[index + 1]
        if token.startswith("--" + JOB_NAME_ARGUMENT + "="):
            return token.split("=", 1)[1]
    return ""


class EvaluateDataQuality(object):
    """Evaluate a DQDL ruleset over a frame, as the Glue data quality library does."""

    @classmethod
    def apply(cls, frame=None, ruleset="", publishing_options=None,
              additional_options=None, **kwargs):
        return cls()(
            frame=frame,
            ruleset=ruleset,
            publishing_options=publishing_options,
            additional_options=additional_options,
            **kwargs
        )

    @classmethod
    def name(cls):
        return cls.__name__

    def __call__(self, frame=None, ruleset="", publishing_options=None,
                 additional_options=None, **kwargs):
        if frame is None:
            raise ValueError("EvaluateDataQuality evaluates a frame, and was given none")
        options = dict(publishing_options or {})
        _refuse_unhonoured(
            options, PUBLISHING_OPTIONS, "publishes a data quality result as these options ask"
        )
        _refuse_unhonoured(
            additional_options,
            HONOURED_ADDITIONAL_OPTIONS,
            "evaluates a ruleset as these additional options ask",
        )
        # Metrics this emulator publishes none of: a run that ASKS for them is told so rather
        # than answered a success for work nothing did.
        if _truthy(options.get(CLOUDWATCH_METRICS_OPTION), False):
            raise ValueError(
                "this emulator publishes no Amazon CloudWatch metrics for a data quality "
                "evaluation; %s cannot be enabled" % CLOUDWATCH_METRICS_OPTION
            )
        records = frame.records
        columns = [name for name, _declared in frame._columns]
        results = []
        for rule in _dqdl.rules_of(ruleset):
            passed, metrics = _dqdl.evaluate(rule, records, columns)
            results.append(
                {
                    "Rule": rule,
                    "Outcome": OUTCOME_PASSED if passed else OUTCOME_FAILED,
                    "FailureReason": None if passed else _failure_reason(metrics),
                    "EvaluatedMetrics": dict(metrics),
                }
            )
        context = str(options.get(EVALUATION_CONTEXT_OPTION) or frame.name or "")
        # "Default: true": a run that does not turn results publishing off publishes the
        # result, and one that turns it off publishes nothing at all — the result store holds
        # nothing for it, and the script still has the outcome as the frame below.
        if _truthy(options.get(RESULTS_PUBLISHING_OPTION), True):
            _publish(context, results)
        prefix = str(options.get(RESULTS_PREFIX_OPTION) or "")
        if prefix:
            _write_results(prefix, context, results)
        return DynamicFrame(
            results,
            getattr(frame, "glue_ctx", None),
            context or frame.name,
            list(RESULT_COLUMNS),
        )


def _failure_reason(metrics):
    """Why a rule failed: what the check measured, and that the rule does not admit it."""
    for measured in metrics.values():
        return "Value: %r does not meet the constraint requirement!" % (measured,)
    return "Value: does not meet the constraint requirement!"


def _score(results):
    """The fraction of the ruleset's rules the records satisfied."""
    if not results:
        return 1.0
    passed = len([result for result in results if result["Outcome"] == OUTCOME_PASSED])
    return float(passed) / float(len(results))


def _rule_results(results):
    """The per-rule results as a published data quality result carries them."""
    published = []
    for position, result in enumerate(results, start=1):
        entry = {
            "Name": "Rule_%d" % position,
            "Description": result["Rule"],
            "EvaluatedRule": result["Rule"],
            "Result": "PASS" if result["Outcome"] == OUTCOME_PASSED else "FAIL",
            "EvaluatedMetrics": dict(result["EvaluatedMetrics"]),
        }
        if result["FailureReason"]:
            entry["EvaluationMessage"] = result["FailureReason"]
        published.append(entry)
    return published


def _publish(context, results):
    """Publish the result to the data quality result store, through the service's own publish.

    The client is the one the RUNTIME supplies the guest: its transport is this emulator's own
    in-process callback, signed as the role the run is performed as, so the publish is
    authorized exactly as any other client's would be.
    """
    job_name = _job_name()
    dimensions = (
        {JOB_NAME_LABEL: job_name} if job_name else {EVALUATION_CONTEXT_LABEL: context or "-"}
    )
    boto3.client("glue").publish_data_quality_result_v2(
        ClientToken=_client_token(),
        EvaluationContext=context or "-",
        Dimensions=dimensions,
        RuleResults=_rule_results(results),
        Score=_score(results),
    )


def _client_token():
    """A token for one publish: the idempotency token the publish takes."""
    import uuid

    return uuid.uuid4().hex


def _write_results(prefix, context, results):
    """Write the result document under the Amazon S3 prefix the options name."""
    location = str(prefix)
    if not location.startswith("s3://"):
        raise ValueError(
            "%s names the Amazon S3 prefix a result is written under, and %r is no s3:// "
            "location" % (RESULTS_PREFIX_OPTION, prefix)
        )
    rest = location[len("s3://"):]
    bucket, _, key_prefix = rest.partition("/")
    if not bucket:
        raise ValueError("%s names no bucket in %r" % (RESULTS_PREFIX_OPTION, prefix))
    key = "%s/%s.json" % (key_prefix.rstrip("/"), context or "result") if key_prefix \
        else "%s.json" % (context or "result")
    boto3.client("s3").put_object(
        Bucket=bucket,
        Key=key,
        Body=json.dumps(
            {"EvaluationContext": context, "Score": _score(results), "RuleResults": results},
            sort_keys=True,
        ).encode("utf-8"),
    )
"#;
