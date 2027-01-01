// SPDX-License-Identifier: CC0-1.0

//! The single-state trial `TestState` runs: ONE state of a definition, with no
//! execution around it.
//!
//! One concern in a file of its own, reached from [`super`]: the request fixes the
//! state, its input, the attempt it is on and the mock that stands in for its work, and
//! the walk reports what that one state computed.

use super::*;

/// One `TestState` call: the state under test, and everything the request fixed
/// about it.
pub struct StateTest<'a> {
    /// The state's name, which `$$.State.Name` reports. Empty for a `definition`
    /// that is the state alone, which carries no name — only a `stateName` naming a
    /// state of a full definition gives it one.
    pub name: &'a str,
    /// The state's own definition: the object the Amazon States Language declares it
    /// as.
    pub state: &'a Map<String, Value>,
    /// "A string that contains the JSON input data for the state", as the caller
    /// wrote it.
    pub input: &'a str,
    /// When the state is being tested, which `$$.State.EnteredTime` reports.
    pub start: SystemTime,
    /// What the context object reports about this test, for the members the request
    /// fixes.
    pub context: &'a Context,
    /// "A JSON string representing a valid Context object for the state under test":
    /// the whole `$$` document, which replaces the one built from `context`.
    pub context_override: Option<&'a Value>,
    pub mock: Option<&'a Mock>,
    /// The bytes the request wrote the mocked RESULT in (`mock.result`: "a JSON string
    /// containing the mocked result of the state invocation").
    ///
    /// The mocked result is a document the caller supplied AS TEXT, exactly as the
    /// state's input is, so it is reported in those bytes wherever it is reported or
    /// quoted ([`super::Supplied`]) rather than in a re-encoding of the parsed copy.
    pub mock_result: Option<&'a str>,
    /// `stateConfiguration.mapIterationFailureCount`: "The number of Map state
    /// iterations that failed during the Map state invocation", which is what the
    /// state's tolerated-failure threshold is weighed against.
    pub map_iteration_failures: Option<u64>,
    /// `stateConfiguration.mapItemReaderData`: "The data read by ItemReader in
    /// Distributed Map states as found in its original source".
    ///
    /// A `Map` state that declares an `ItemReader` iterates a DATASET rather than its own
    /// input, and this member is that dataset's own bytes: the request supplies what the
    /// reader read, so the state's iterations are derived from it and nothing is read for
    /// them.
    pub map_item_reader_data: Option<&'a str>,
    /// `stateConfiguration.errorCausedByState`: "the name of the state from which an error
    /// originates when an error is mocked for a Map or Parallel state".
    ///
    /// Whose failure the mocked error output is: a name here is the NESTED state the error
    /// was raised in, so the failure reaching the state under test is one of its CHILDREN's
    /// and is folded back into the state that ran it — weighed against the tolerated-failure
    /// threshold that state declares, whatever that threshold admits. A request naming none
    /// has mocked the tested state's own report of its invocation, which is passed through
    /// as the request wrote it.
    pub error_caused_by_state: Option<&'a str>,
    /// `stateConfiguration.retrierRetryCount`: "The number of retry attempts that
    /// have occurred for the state's Retry that applies to the mocked error", which
    /// is what decides whether the state's failure is still RETRIABLE.
    pub retries_taken: u64,
    /// "JSON object literal that sets variables used in the state under test. Object
    /// keys are the variable names and values are the variable values": the scope the
    /// state's own expressions read, before its `Assign` writes to it.
    pub variables: Option<&'a Value>,
    /// The `QueryLanguage` the submitted DEFINITION declares, as that definition wrote
    /// it; `None` where it declares none.
    ///
    /// "The state machine's query language" is declared at the definition's top level
    /// and INHERITED by every state it holds, which a state overrides for itself by
    /// declaring its own — so a `stateName` naming one state of a full definition is
    /// tested in the language that definition set, exactly as an execution of it would
    /// run that state. A `definition` that IS the state carries the member at its own
    /// top level, where it is the state's own.
    pub definition_language: Option<&'a Value>,
    /// What performs the integration call of a `Task` state under test
    /// ([`super::super::integration::Tasks`]).
    ///
    /// `TestState` "can test ... an Amazon Web Services service integration request and
    /// response", so a `Task` state with no `mock` standing in for its work has that
    /// work DONE: the call is made through the same seam an execution's `Task` state
    /// makes it through, as the role the request named.
    pub tasks: &'a dyn Tasks,
}

/// Run the ONE state `test` names over its input and report what it produced.
///
/// This is `TestState`'s walk: a single state, with no state machine around it, so
/// nothing is transitioned to and nothing is persisted. The state's data flow, its
/// `Choice` rules, its `Wait` members and its `Fail` members are evaluated by the
/// same code an execution's walk uses; an invocation this process cannot make is
/// answered by the request's `mock`, and without one the state fails with ASL's own
/// [`RUNTIME_ERROR`] rather than with a fabricated result.
pub fn test_state(test: &StateTest<'_>) -> Trial {
    // The trial is a caller-sized walk too, so it runs under the same work allowance an
    // execution's does ([`work_meter`]).
    let _allowance = WorkAllowance::of(MAX_INTERPRET_WORK);
    let inspection = Inspection {
        input: Some(test.input.to_string()),
        ..Inspection::default()
    };
    let raw: Value = match serde_json::from_str(test.input) {
        Ok(value) => value,
        Err(why) => {
            return Trial::failed(
                inspection,
                runtime(format!(
                    "the state input is not valid JSON: {}",
                    crate::state::json_parse_diagnostic(test.input, &why)
                )),
            );
        }
    };
    // The input is a caller's document too, so it is measured against the ceiling
    // every document a state produces is measured against: an input larger than a
    // state's output may carry is answered with ASL's own data-limit error rather
    // than evaluated, which is also what bounds what one path or one `StringMatches`
    // rule can be asked to walk.
    if let Err(failure) = measure_payload(&raw, UNNAMED_PRODUCER) {
        // The document measured here is the state's INPUT, which the request supplied:
        // the quota sentence is about a result a state RETURNED, so an input past the
        // ceiling says what it is instead.
        return Trial::failed(
            inspection,
            Failure {
                error: failure.error,
                cause: Some(format!(
                    "the state input is larger than the {MAX_PAYLOAD_BYTES} bytes a state's \
                     document may carry"
                )),
                ..Failure::default()
            },
        );
    }
    let base_context = match test.context_override {
        Some(context) => context.clone(),
        None => test.context.value(&raw, test.start),
    };
    // The state machine the ONE state under test belongs to, which a trial reads off the
    // context object it is given: `TestState` names a state rather than a state machine,
    // so the only state machine a trial can be attributed to is the one a supplied
    // context object says it runs.
    let machine_arn = base_context
        .pointer("/StateMachine/Id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    // The language the state under test INHERITS: the one the submitted definition
    // declares, which is what a state of it that declares none is written in.
    let inherited = match declared_language(test.definition_language) {
        Ok(declared) => declared.unwrap_or(JSONPATH),
        Err(why) => return Trial::failed(inspection, runtime(why)),
    };
    let mut interpreter = Interpreter {
        // `TestState` keeps no history of its own, so the allowance it runs under is a
        // whole execution's: what bounds the ONE state it tests is the work that state
        // asks for and not a history it writes nothing into.
        events_left: MAX_HISTORY_EVENTS,
        // The one state under test records what it records for the trial to report; no
        // child workflow execution's events are counted here, because `TestState` starts
        // none.
        unheld: None,
        held: Vec::new(),
        depth: 0,
        call_wait_left: MAX_CALL_WAIT_DURATION,
        // `TestState` tests ONE state, with no execution and so no definition-level
        // `TimeoutSeconds` around it: nothing here bounds the span the state runs in.
        timeout_left: None,
        timed_out: false,
        // The state is tested as the attempt the request says it is on, which is what a
        // state of a kind that can be retried reads through `$$.State.RetryCount`.
        retry_count: test.retries_taken,
        // The state is tested at the instant the request is answered at, so the clock it
        // reads stands where this walk begins.
        clock_offset: Duration::ZERO,
        // `TestState` tests one state at the instant the request is answered at, so
        // nothing of an execution's clock stands under it.
        clock_base: Duration::ZERO,
        steps: Vec::new(),
        // `TestState` keeps no history: the state under test is the first thing this
        // walk would record, so a diagnosis it raises names the id the first event of
        // a history carries.
        first_event_id: FIRST_EVENT_ID,
        start: test.start,
        // `TestState` owes the clock nothing: it reports what one state computes in the
        // call that asked, and the child executions a span like this would date belong
        // to an execution.
        settle: Duration::ZERO,
        base_context,
        // `TestState` "can test ... an Amazon Web Services service integration request
        // and response": the call a `Task` state under test makes is made through the
        // same seam an execution's is, by whatever the operation handed this walk
        // ([`StateTest::tasks`]), and a mocked state's work is the mock instead.
        tasks: test.tasks,
        waiting: Vec::new(),
        parked: None,
        // `TestState` tests ONE state and reports what it computed in the call that
        // asked, so a `Wait` state under test waits for nothing here: there is no
        // execution for a span to suspend and nothing after the state to run later.
        parked_wait: None,
        // And a `Map` state under test runs its items here, in the call that asked: there
        // is no execution for a Map Run's items to be worked on after, and no child of
        // one for a worker to be handed a task of.
        parked_map_run: None,
        suspended_item: None,
        parks_at_waits: false,
        elapsed_wait: None,
        // `TestState` tests one state, so there is no concurrent state around it to
        // park inside, no job of its own to abandon and no sibling branch whose
        // failure could stop it.
        abandoned: Vec::new(),
        aborted_task: Vec::new(),
        // It continues no execution either, so it reaches no work an execution had
        // already handed over and is inside no concurrent unit.
        refreshed: Vec::new(),
        outstanding: Vec::new(),
        inside: Vec::new(),
        cancel_after: None,
        resume_frames: Vec::new(),
        map_depth: 0,
        // `TestState` starts nothing: it reports what one state computes, and the
        // Map Runs a Distributed Map starts — and the child executions its items run
        // as — belong to an execution.
        map_runs: Vec::new(),
        map_runs_entered: 0,
        map_runs_entered_by_label: BTreeMap::new(),
        held_runs: 0,
        // `TestState` continues nothing: it reports what ONE state computes.
        resumed_step: None,
        // `TestState` continues no execution: a state whose work is an invocation is
        // answered by the request's own `mock`, not by a worker's reply.
        reply: None,
        job_reply: None,
        callback_reply: None,
        resumed_attempts: None,
        resumed_retries: None,
        attempts_spent: Vec::new(),
        resumed: None,
        machine_name: test.context.state_machine_name.clone(),
        region: super::super::arn_region(&test.context.state_machine_arn),
        machine_arn,
        execution_arn: test.context.execution_arn.clone(),
        child_counter: 0,
        // The state under test belongs to no state machine, so no workflow type
        // refuses it: the context the request supplies says nothing of one.
        express: test.context.express,
        // `TestState` redrives nothing: the step a redrive would continue from
        // belongs to an execution.
        failed_at: None,
        // The state under test is written in the language it declares, and in the one
        // the submitted definition declares where it declares none — which is what
        // `QueryLanguage` at a definition's top level sets for every state it holds.
        language: inherited,
        // "The set will include variables assigned in the state and variables set up
        // as test state input": the request's own set is what the state's expressions
        // read, and its `Assign` writes into it.
        variables: test
            .variables
            .and_then(Value::as_object)
            .map(|variables| {
                variables
                    .iter()
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        // Nothing has been assigned BY the state under test yet; what the request set
        // up is the scope around it.
        assigned: BTreeMap::new(),
        // The request's own input is the caller's document here, so what the trial
        // reports of it is the bytes the request carried. The state under test
        // arrives PARSED, so the text the definition wrote its own documents in is
        // not one this walk was given.
        supplied: {
            let mut supplied = Supplied::default();
            // The mocked result is a caller's document too: it reaches this walk as the
            // text the request wrote it in, so that text is what reports it. The
            // request's own INPUT is remembered last, so it decides for a document the
            // two were written as differently.
            if let Some(mocked) = test.mock_result {
                supplied.supplied(mocked);
            }
            supplied.supplied(test.input);
            supplied
        },
        // `TestState` continues no execution either, so the state under test is entered
        // by this walk and names the event this walk numbers for it.
        continued_entry: None,
        skipping_entry: false,
        // Read off the entry of the state being run ([`super::Interpreter::step`]).
        entered_at: super::FIRST_EVENT_ID,
        // And written by the state whose own `Catch` takes its failure over.
        caught_fault: None,
        // The trial of a single state starts no call of its own beside another's
        // ([`super::map_items`]).
        started: None,
        probing: None,
        unwinding: false,
    };
    // And the same document for the diagnoses the trial's own expressions word, which
    // quote the document they could not be applied to ([`GivenDocuments`]).
    let _given = GivenDocuments::of(&interpreter.supplied);
    interpreter.trial(test, &raw, inspection)
}

impl Interpreter<'_> {
    /// [`test_state`]'s walk of the one state under test.
    pub(super) fn trial(&mut self, test: &StateTest<'_>, raw: &Value, mut inspection: Inspection) -> Trial {
        let state = test.state;
        let state_type = state.get("Type").and_then(Value::as_str).unwrap_or_default();
        let context = self.context_for(&Scope::default(), test.name, state_type, Duration::ZERO);
        // "The set will include variables assigned in the state and variables set up as
        // test state input": the request's own set is in scope for the paths of the
        // state under test, installed for this trial exactly as it is for a state of a
        // walk ([`variables`]).
        let _scope = VariableScope::of(&self.variables);

        if let Some(language) = state.get("QueryLanguage").and_then(Value::as_str) {
            if !QUERY_LANGUAGES.contains(&language) {
                return Trial::failed(
                    inspection,
                    runtime(format!(
                        "{SINGLE_STATE_LABEL} declares the query language '{}', which is not one \
                         of {}, so nothing was run for it",
                        echoed(language),
                        QUERY_LANGUAGES.join(", ")
                    )),
                );
            }
        }
        let language = match self.language_of(state) {
            Ok(language) => language,
            Err(why) => return Trial::failed(inspection, runtime(why)),
        };
        // A member this emulator does not interpret changes what the state does, so
        // the state is not run for it — the rule the walk applies at every state. A
        // MOCKED state is exempt: the members that describe the invocation the mock
        // stands in for are the mock's business, and nothing is invoked for them; a
        // type this emulator does not run at all is reported by `produce` as the
        // invocation it is, not as a member.
        if test.mock.is_none() && EXECUTED_STATE_TYPES.contains(&state_type) {
            if let Some(member) = unexecutable_member(state_type, state, language) {
                return Trial::failed(
                    inspection,
                    runtime(format!(
                        "{SINGLE_STATE_LABEL} carries the member '{member}', which this emulator \
                         does not interpret, so nothing was run for it"
                    )),
                );
            }
        }
        // The input side: `InputPath`, then the `Parameters` payload template — or, in
        // JSONata, the `Arguments` the state hands its work. "Not populated when the
        // QueryLanguage is JSONata" is why each stage is reported only for the
        // language that has it.
        let effective = match self.input_value(state, raw, &context) {
            Ok(value) => value,
            Err(failure) => return self.classify(test, language, raw, &context, failure, inspection),
        };
        if language != JSONATA {
            inspection.after_input_path = Some(self.echo(&effective));
        }
        let templated = TEMPLATED_STATE_TYPES.contains(&state_type);
        let after_parameters = match templated {
            true => match self.task_request(state, language, &effective, &context) {
                Ok(value) => value,
                Err(failure) => {
                    return self.classify(test, language, raw, &context, failure, inspection)
                }
            },
            false => effective.clone(),
        };
        if templated {
            match language {
                JSONATA => inspection.after_arguments = Some(self.echo(&after_parameters)),
                _ => inspection.after_parameters = Some(self.echo(&after_parameters)),
            }
        }

        // The ITERATION side, which only a `Map` state has: the stages its items pass
        // through and the bounds it declared ([`Interpreter::map_inspection`]).
        let bounds = match state_type == MAP_STATE_TYPE {
            true => {
                match self.map_inspection(test, language, &effective, &context, &mut inspection) {
                    Ok(bounds) => bounds,
                    // A member the state cannot be configured from is the state's own
                    // run-time failure, reported exactly as every other failure of the
                    // state under test is.
                    Err(failure) => {
                        return self.classify(test, language, raw, &context, failure, inspection)
                    }
                }
            }
            false => MapBounds::none(),
        };
        // "The number of Map state iterations that failed during the Map state
        // invocation": a figure counting more failed iterations than the state HAS
        // describes no invocation of this state, so the request is refused rather than
        // an outcome being computed from it.
        if let (Some(failures), Some(iterations)) = (test.map_iteration_failures, bounds.iterations)
        {
            if failures > iterations as u64 {
                return Trial::refusal(
                    inspection,
                    MAP_ITERATION_FAILURES_PAST_ITERATIONS.to_string(),
                );
            }
        }
        // "A JSON string containing the mocked result of the state invocation": the
        // invocation a `Map` state's mock stands in for is its ITERATIONS, whose results
        // are the ARRAY the state puts out — one element per iteration of its own input
        // array. So a mocked result array of another size describes no invocation of
        // this state, and the request is refused for it rather than an outcome being
        // computed from a result that fits none of its items.
        if let (Some(iterations), Some(mocked)) = (bounds.iterations, mocked_results(test.mock)) {
            if mocked != iterations {
                return Trial::refusal(inspection, MOCK_RESULTS_NOT_ONE_PER_ITERATION.to_string());
            }
        }
        // And what that count says about the state: a `Map` state whose failed
        // iterations went past the threshold it declared fails with the BREACH of that
        // threshold, which supersedes whatever the iterations themselves failed with —
        // weighed with the same reading of the two members an execution's `Map` state
        // weighs its items by ([`MapBounds::admits`]). A state whose threshold admits no
        // failed iteration at all has no budget for one to go past, so what ends it is the
        // failure its ITERATION raised, which the mock standing in for that iteration
        // names — unless the request ATTRIBUTES that failure to a state inside this one
        // ([`StateTest::error_caused_by_state`]), which makes it a child's rather than the
        // state's own report of its invocation, and a child's failure the state was
        // allowed none of is the exhaustion of its budget ([`MapBounds::breached`]).
        let attributed_to_a_child =
            state_type == MAP_STATE_TYPE && test.error_caused_by_state.is_some();
        if let Some(failure) = bounds.breached(test.map_iteration_failures, attributed_to_a_child) {
            // The state's own error handling is still REPORTED for that error — the
            // `Retry` entry that answers for it, and the `Catch` entry that would have
            // taken it over — but the breach of the failure budget is what ENDED the
            // state, so this trial's own status is FAILED, and a state that failed
            // puts out no document and transitions nowhere: "if the execution of the
            // state fails, this field doesn't contain a value"
            // (`TestStateOutput$nextState`).
            let mut trial = self.classify(test, language, raw, &context, failure, inspection);
            trial.status = TEST_STATUS_FAILED;
            trial.output = None;
            trial.next_state = None;
            return trial;
        }

        // A `Choice` state's transition is what the state DOES, and the walk decides
        // it before the state's output is built, so a rule that cannot be evaluated
        // is what such a state fails with.
        let chosen = if state_type == "Choice" {
            match self.choose(state, language, &effective, &context) {
                Ok(chosen) => Some(chosen),
                Err(failure) => {
                    return self.classify(test, language, raw, &context, failure, inspection)
                }
            }
        } else {
            None
        };

        let produced = self.produce(
            state,
            state_type,
            language,
            &after_parameters,
            &effective,
            &context,
            test.mock,
        );
        let placed = match produced {
            Ok(result) => match language {
                // A JSONata state's output is its `Output`, evaluated before the
                // `Assign` that follows it; there are no result-side filters to
                // record stages for. A `Choice` state's own members and the SELECTED
                // rule's decide it together, exactly as they do in the walk.
                JSONATA => {
                    if let Some(result) = result.as_ref() {
                        inspection.result = Some(self.echo(result));
                    }
                    match chosen.as_ref() {
                        Some(chosen) => {
                            self.choice_output(state, chosen.rule.as_ref(), &effective, &context)
                        }
                        None => {
                            self.jsonata_output(state, &effective, result.as_ref(), None, &context)
                        }
                    }
                }
                _ => match result {
                    Some(result) => self.place_recorded(
                        state,
                        state_type,
                        raw,
                        result,
                        &context,
                        &mut inspection,
                    ),
                    None => {
                        // The `Assign` of whichever decided the transition, for a
                        // `Choice` state: the rule that matched, or the state itself
                        // where none did — exactly as the walk reads it
                        // ([`Interpreter::jsonpath_assign`]).
                        let owner = chosen
                            .as_ref()
                            .and_then(|chosen| chosen.rule.as_ref())
                            .map_or(state, |(_, rule)| rule);
                        match self.jsonpath_assign(owner, &effective, &context) {
                            Ok(()) => self.output_value(state, effective.clone(), &context),
                            Err(failure) => Err(failure),
                        }
                    }
                },
            },
            Err(failure) => Err(failure),
        };
        let output = match placed {
            Ok(output) => output,
            Err(failure) => return self.classify(test, language, raw, &context, failure, inspection),
        };
        // The document the state produced is measured here, at the state that
        // produced it, against what a state's output may carry — as the walk measures
        // every state's.
        if let Err(failure) = measure_payload(&output, SINGLE_STATE_LABEL) {
            return self.classify(test, language, raw, &context, failure, inspection);
        }
        inspection.variables = self.assigned_variables();

        let next_state = match chosen {
            // The rule that matched names the next state; a JSONata rule may also
            // declare the state's own output.
            Some(chosen) => Some(chosen.next),
            None if TERMINAL_STATE_TYPES.contains(&state_type) => None,
            None if state.get("End").and_then(Value::as_bool) == Some(true) => None,
            // A single state's `Next` names a state no definition around it declares,
            // so it is REPORTED rather than resolved; a state that names none has no
            // next state at all.
            None => state.get("Next").and_then(Value::as_str).map(str::to_string),
        };
        Trial::succeeded(Some(self.echo(&output)), next_state, inspection)
    }

    /// What `TestState` reports about a `Map` state's ITERATION side: the stages its
    /// items pass through, the bounds it declared, and how many iterations its items
    /// make.
    ///
    /// The items are derived from the state's own definition and input — its
    /// `ItemsPath` (or its `Items`) selects them, its `ItemSelector` transforms each
    /// one and its `ItemBatcher` groups them — through the SAME readers an execution's
    /// `Map` state derives them with ([`Interpreter::map_items`],
    /// [`Interpreter::batches_of`]), so what the stages report is the documents this
    /// state's iterations would be handed.
    ///
    /// A state whose items are a DATASET its `ItemReader` names derives them from the
    /// data the request supplied for that reader — "the data read by ItemReader in
    /// Distributed Map states as found in its original source"
    /// ([`StateTest::map_item_reader_data`]) — read as that reader's own `ReaderConfig`
    /// says the dataset is written ([`Interpreter::supplied_dataset_items`]). The data
    /// IS what the read delivered, so nothing is read for it.
    ///
    /// Nothing is RUN for the items: the ITERATION itself is the invocation the request's
    /// `mock` stands in for. What DERIVES them is the state's own data flow, so a state
    /// whose items cannot be derived — one whose `ItemsPath` points at no array, one whose
    /// template cannot be rendered, one whose supplied data its reader cannot read — FAILS
    /// for that, exactly as an execution's `Map` state fails for it. The one case that is
    /// not a failure is a reader the request supplied no data for: nothing was read, the
    /// read being part of the invocation the mock stands in for, so the state reports the
    /// stages it has and no more.
    ///
    /// What the state is CONFIGURED by is read whether or not there are items: its numeric
    /// members — the concurrency bound, each tolerated-failure threshold, the bounds of its
    /// `ItemBatcher` and the `MaxItems` of its `ItemReader`, each in the literal form or
    /// in the `*Path` form that reads the figure out of the state's own input — are
    /// resolved and held to the type and range the member publishes, exactly as an
    /// execution's `Map` state resolves them ([`Interpreter::map_concurrency`],
    /// [`Interpreter::threshold_member`], [`Interpreter::item_batching`]). A member whose
    /// figure cannot be read, or that was read and is outside that range, is a state the
    /// language cannot configure at all, so the trial reports the state's own failure for
    /// it rather than a run under a bound of this emulator's choosing.
    fn map_inspection(
        &mut self,
        test: &StateTest<'_>,
        language: &'static str,
        effective: &Value,
        context: &Value,
        inspection: &mut Inspection,
    ) -> Result<MapBounds, Failure> {
        let state = test.state;
        // A tolerated-failure threshold is reported as the state DECLARES it: the member
        // the definition leaves out names no threshold for this state, so nothing is
        // reported for it.
        let tolerated_count =
            self.declared_bound(state, language, TOLERATED_COUNT_MEMBER, None, effective, context)?;
        let tolerated_percentage = self.declared_bound(
            state,
            language,
            TOLERATED_PERCENTAGE_MEMBER,
            Some(MAX_TOLERATED_PERCENTAGE),
            effective,
            context,
        )?;
        // "The max concurrency of the Map state" is the concurrency the state RUNS
        // under, which every `Map` state has whether or not it writes the member down:
        // "MaxConcurrency ... its default value is 0, which places no limit on
        // parallelism", so a definition that declares none is reported at that default
        // rather than at no value at all.
        inspection.max_concurrency = Some(reported_bound(
            self.map_concurrency(state, language, effective, context)? as f64,
        ));
        inspection.tolerated_failure_count = tolerated_count.map(reported_bound);
        inspection.tolerated_failure_percentage = tolerated_percentage.map(|share| share as f32);
        let mut bounds = MapBounds {
            iterations: None,
            items: None,
            tolerated_count: tolerated_count.unwrap_or(0.0),
            tolerated_percentage: tolerated_percentage.unwrap_or(0.0),
            // This operation starts no Map Run and iterates nothing: it tests ONE state
            // against the configuration its definition declares and the invocation the
            // request stands in for. So the threshold it weighs the request's
            // failed-iteration count against is the one the state DECLARES — in either
            // member, in either processor mode — and a state that declares neither has no
            // threshold for a failure to exceed, so the iteration's own error stands.
            tolerant: tolerated_count.is_some() || tolerated_percentage.is_some(),
        };
        // How its items would be GROUPED is read at the stage that groups them, below:
        // the `ItemBatcher` is a filter over the items the `ItemSelector` produced, so
        // the stages before it are reported before anything of it is read.
        // "ItemReader — specifies a dataset and its location": a state that declares
        // one iterates THAT dataset rather than anything its own input carries, so its
        // items are the ones the DATA the request supplied for that reader holds. A
        // state given no such data has nothing read and nothing to derive, the read
        // being part of the invocation the mock stands in for.
        let reader = state.get("ItemReader");
        let items = match reader {
            Some(reader) => {
                // "MaxItems — limits the number of data items passed" is the reader's own
                // configuration too, so it is resolved beside the state's other bounds.
                let max_items = self.reader_max_items(reader, language, effective, context)?;
                let Some(data) = test.map_item_reader_data else {
                    return Ok(bounds);
                };
                match crate::state::item_reader::items_pointer_of(reader).is_some() {
                    // "The effective input after the ItemsPointer filter is applied in a
                    // Map state": the member selects the array to iterate INSIDE the
                    // document its dataset is, so the stage is the array that selection
                    // produced — before `MaxItems`, which bounds the DELIVERY of its items
                    // rather than the filter — and the state then iterates at most the
                    // items the reader delivers. No other state passes its items through
                    // such a filter, so no other reports the stage.
                    true => {
                        let selected =
                            crate::state::item_reader::pointed_items(
                                &self.tested_map_state(test),
                                reader,
                                data,
                            )
                            .map_err(reported)?;
                        // The stage leaves through the same `SensitiveData` maximum every
                        // other one does, so an array past what the member carries is no
                        // value of it ([`MAX_PAYLOAD_BYTES`], which [`Listed`] holds the
                        // listed stages to).
                        let stage = self.echo(&Value::Array(selected.clone()));
                        inspection.after_items_pointer =
                            (stage.len() <= MAX_PAYLOAD_BYTES).then_some(stage);
                        let mut delivered = selected;
                        delivered
                            .truncate(crate::state::item_reader::delivered_items(max_items));
                        delivered
                    }
                    // The ITERATIONS are the invocation the request's `mock` stands in
                    // for; what DERIVES the items is the state's own data flow, and a
                    // state whose items cannot be derived — data its reader's own
                    // `ReaderConfig` cannot read — fails exactly as an execution's `Map`
                    // state fails for it, rather than succeeding with a stage left
                    // unreported.
                    false => self.supplied_dataset_items(test.name, reader, data, max_items)?,
                }
            }
            // And the same for a path that selects no array and a template that cannot be
            // rendered, which is how a state iterating its own input derives them.
            None => self.map_items(test.name, state, language, effective, context)?,
        };
        // "The effective input after the ItemsPath filter is applied. Not populated
        // when the QueryLanguage is JSONata" — and a state whose items are its own
        // `Items` member, or the dataset its `ItemReader` names, passes them through no
        // such filter at all.
        if language != JSONATA && !state.contains_key("Items") && reader.is_none() {
            inspection.after_items_path = self.listed(&items);
        }
        // "An array containing the inputs for each Map iteration, transformed by the
        // ItemSelector specified in a Map state": one document per iteration, which is
        // the item itself for a state that declares no such template. Each is rendered
        // with `$$.Map.Item` set to the item and its position, which is what the
        // template reads them through ([`super::map_items`]) — and the stage is built as
        // the TEXT it is reported in, so neither the text nor what is held to build it
        // grows with how many items a caller's array holds past what the member carries.
        bounds.iterations = Some(items.len());
        bounds.items = Some(items.len());
        let selector = state.get("ItemSelector").or_else(|| state.get("Parameters"));
        let mut iterated = Listed::default();
        for (index, item) in items.iter().enumerate() {
            let selected = match selector {
                None => Ok(item.clone()),
                Some(template) => {
                    let map_item = json!({ "Index": index, "Value": item });
                    let item_context = with_map_item(context, &map_item);
                    self.render_selector(language, template, effective, &item_context)
                }
            };
            let value = selected?;
            if !iterated.push(&self.echo(&value)) {
                return Ok(bounds);
            }
        }
        inspection.after_item_selector = iterated.reported();
        // "The effective input after the ItemBatcher filter is applied in a Map state":
        // a state that declares one hands each iteration a BATCH of its items, so the
        // batches are what its iterations are, and the selector was already spent on
        // the items on their way into them. How they are grouped is the state's own
        // configuration, so a bound the state cannot be configured with is its failure
        // ([`Interpreter::item_batching`]), while the GROUPING of items nothing could
        // iterate is a stage like every other.
        if let Some(batcher) = state.get("ItemBatcher") {
            let batching = self.item_batching(batcher, language, effective, context)?;
            let batches =
                self.batches_of(test.name, state, language, &batching, items, effective, context)?;
            bounds.iterations = Some(batches.len());
            // "An array containing the inputs for each Map iteration, transformed by the
            // ItemSelector": a state that declares such a template hands each iteration a
            // document it BUILT for that item, and a batch of those states each one as the
            // text it is carried as ([`Interpreter::batch_stage`]) — while a state that
            // declares none batches the items it was given and states them as the
            // documents they are. RECORDED on both sides, by two steps of one fixture that
            // differ in the template alone: the processor mode they declare is the same, so
            // what decides the encoding is the template and not the mode.
            let reported: Vec<Value> = match selector {
                Some(_) => batches.iter().map(|batch| self.batch_stage(batch)).collect(),
                None => batches,
            };
            inspection.after_item_batcher = self.listed(&reported);
        }
        Ok(bounds)
    }

    /// How a diagnosis about the `Map` state under test NAMES it ([`named_state`]): the
    /// state's own name where a `stateName` of a full definition gave it one, and the
    /// subject a state definition carrying no name has.
    fn tested_map_state(&self, test: &StateTest<'_>) -> String {
        named_state(MAP_STATE_SUBJECT, test.name)
    }

    /// One batch as the `afterItemBatcher` stage reports it, for a state whose
    /// `ItemSelector` built the document each of its iterations is handed: the batch's
    /// own document, with each of its `Items` as the TEXT of that document.
    ///
    /// RECORDED encoding: a batch of documents the state's own template RENDERED states
    /// each of them as the text it is carried as — a text item as the text it already is,
    /// so nothing is quoted twice — while a batch of the items the state was GIVEN states
    /// them as the documents they are. Every other member of the batch — the `BatchInput`
    /// every batch of the state carries a copy of — is the document it is either way.
    fn batch_stage(&self, batch: &Value) -> Value {
        let Some(members) = batch.as_object() else {
            return batch.clone();
        };
        let mut reported = Map::new();
        for (member, held) in members {
            let value = match (member.as_str(), held) {
                (crate::state::item_batcher::ITEMS_MEMBER, Value::Array(items)) => {
                    Value::Array(items.iter().map(|item| self.batched_item(item)).collect())
                }
                _ => held.clone(),
            };
            reported.insert(member.clone(), value);
        }
        Value::Object(reported)
    }

    /// One item of a batch as that stage states it ([`Interpreter::batch_stage`]): the
    /// text the item is carried as.
    fn batched_item(&self, item: &Value) -> Value {
        match item {
            Value::String(_) => item.clone(),
            document => Value::String(self.echo(document)),
        }
    }

    /// A numeric bound a `Map` state DECLARES, resolved from the member itself or from
    /// its reference-path form and held to the range that member publishes
    /// ([`Interpreter::threshold_member`]); `None` where the state declares neither
    /// form.
    ///
    /// `maximum` is the largest figure the member carries, where it publishes one. A
    /// value no figure can be read from, and one read outside that range, is the
    /// state's own failure rather than a bound this trial picks for it.
    fn declared_bound(
        &self,
        state: &Map<String, Value>,
        language: &'static str,
        member: &str,
        maximum: Option<(f64, &str)>,
        effective: &Value,
        context: &Value,
    ) -> Result<Option<f64>, Failure> {
        if !state.contains_key(member) && !state.contains_key(&format!("{member}Path")) {
            return Ok(None);
        }
        self.threshold_member(state, language, member, maximum, effective, context)
            .map(Some)
    }

    /// How an inspection stage whose document is a LIST of documents is reported, for a
    /// list already held whole ([`Listed`]).
    fn listed(&self, documents: &[Value]) -> Option<String> {
        let mut listed = Listed::default();
        for document in documents {
            if !listed.push(&self.echo(document)) {
                return None;
            }
        }
        listed.reported()
    }

    /// The variables this walk has assigned, as the one JSON document `TestState`
    /// reports them through — `None` where nothing assigned any, so the member is
    /// absent rather than an empty object.
    pub(super) fn assigned_variables(&self) -> Option<String> {
        if self.variables.is_empty() {
            return None;
        }
        let variables: Map<String, Value> = self
            .variables
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        Some(Value::Object(variables).to_string())
    }

    /// The RAW result the state's own work produced: the document the result-side
    /// filters place, `None` for a state that produces no result of its own (its
    /// effective input is what `OutputPath` reads), or the failure it ended in.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn produce(
        &mut self,
        state: &Map<String, Value>,
        state_type: &str,
        language: &'static str,
        after_parameters: &Value,
        effective: &Value,
        context: &Value,
        mock: Option<&Mock>,
    ) -> Result<Option<Value>, Failure> {
        // The mock IS the outcome of the invocation it stands in for, so nothing is
        // invoked for it and the state's result is the one the request named.
        match mock {
            Some(Mock::Result(result)) => return Ok(Some(result.clone())),
            Some(Mock::Error(failure)) => return Err(failure.clone()),
            None => {}
        }
        match state_type {
            // "Parameters ... Used to create a collection of key-value pairs that
            // will be passed as input": it transforms the state's effective INPUT,
            // while `Result` is the state's RESULT — the rule the walk applies. A
            // JSONata `Pass` has no `Result`: what it puts out is its `Output`, so it
            // produces no result of its own.
            "Pass" => match language {
                JSONATA => Ok(None),
                _ => Ok(Some(
                    state
                        .get("Result")
                        .cloned()
                        .unwrap_or_else(|| after_parameters.clone()),
                )),
            },
            // A `Wait` state produces no result of its own. Its members are still
            // evaluated, so a malformed one is reported as the failure it is, but
            // nothing sleeps for the span it declares.
            "Wait" => {
                self.wait_duration(state, language, effective, context, Duration::ZERO)
                    .map_err(|failure| Failure {
                        // A diagnosis this module worded about the state's own
                        // expression already names the field it is written in, so it
                        // is carried exactly as raised — the rule the walk applies
                        // around every such diagnosis ([`diagnosed`]). Every other
                        // reason a `Wait`'s members could not be read names the state
                        // under test, which is the only name this trial has for it.
                        cause: failure.cause.clone().map(|why| {
                            match names_its_state(&why) {
                                true => why,
                                false => format!("{SINGLE_STATE_LABEL}: {why}"),
                            }
                        }),
                        ..failure
                    })?;
                Ok(None)
            }
            "Choice" | "Succeed" => Ok(None),
            // A `Fail` state ends with the error and cause it declares, either of
            // which ASL may instead read from the state's input through a `*Path`.
            "Fail" => {
                let error =
                    self.fail_member(state, language, "Error", "ErrorPath", effective, context)?;
                let cause =
                    self.fail_member(state, language, "Cause", "CausePath", effective, context)?;
                Err(Failure {
                    error,
                    cause,
                    ..Failure::default()
                })
            }
            // A `Task` state's own work is the integration call its `Resource` names,
            // and `TestState` "can test ... an Amazon Web Services service integration
            // request and response": the call is MADE, and the answer it comes back
            // with is the state's result ([`Interpreter::tried_task`]).
            "Task" => self.tried_task(state, language, after_parameters, effective, context),
            // Every remaining type's work is an invocation this process does not
            // make: an iteration over items, a set of branches. Without a mock to
            // stand in for it, nothing ran — which is what the state fails with,
            // rather than a synthesised result.
            other => Err(runtime(format!(
                "a '{other}' state's own work is an invocation this emulator does not make, and \
                 the request names no mock to stand in for it, so nothing was run for it"
            ))),
        }
    }

    /// The result the `Task` state under test's own work produced: its integration
    /// call, made and answered.
    ///
    /// "Using this API, you can test the following: ... An Amazon Web Services service
    /// integration request and response; An HTTP Task request and response" — so the
    /// call is really made, through the SAME seam an execution's `Task` state makes it
    /// through ([`super::super::integration::Tasks`]) and under the same bounds: the
    /// state's own `TimeoutSeconds`, the role the request named (which decides whether
    /// the call is made at all), and this trial's own work allowance.
    ///
    /// Three kinds of work are NOT done here, because each is answered from outside
    /// the call that asked and `TestState` "only supports the following when a mock is
    /// specified: Activity tasks, .sync or .waitForTaskToken service integration
    /// patterns": an activity's work belongs to a worker that polls for it, a
    /// run-a-job (`.sync`) task's outcome is the job's own end, and a callback
    /// (`.waitForTaskToken`) task's is whoever holds the token. Without a mock standing
    /// in for one of those outcomes, nothing ran — which is what such a state fails
    /// with, rather than a synthesised result.
    fn tried_task(
        &mut self,
        state: &Map<String, Value>,
        language: &'static str,
        request: &Value,
        effective: &Value,
        context: &Value,
    ) -> Result<Option<Value>, Failure> {
        let resource = task_resource(state);
        if super::super::names_an_activity(resource) {
            return Err(runtime(
                "a 'Task' state whose work is an activity's is done by a worker polling for it, \
                 which is an answer this call cannot wait for, and the request names no mock to \
                 stand in for it, so nothing was run for it"
                    .to_string(),
            ));
        }
        let call = super::super::integration::read(resource)
            .map_err(|why| runtime(format!("{SINGLE_STATE_LABEL}: {why}")))?;
        if call.job.is_some() || call.callback {
            return Err(runtime(format!(
                "{} is answered from outside the call that started it \u{2014} by the job it \
                 starts, or by whoever its task token went to \u{2014} which is an answer this \
                 call cannot wait for, and the request names no mock to stand in for it, so \
                 nothing was run for it",
                call.described()
            )));
        }
        // "TimeoutSeconds […] If the task runs longer than the specified seconds, this
        // state fails with a States.Timeout error name": the member bounds the WAIT for
        // the answer, read through the same reader the walk reads it with.
        let within = self
            .task_seconds(state, language, "TimeoutSeconds", effective, context)?
            .map(Duration::from_secs);
        // The call is made AS the role the request named, so what that role may do
        // decides whether it is made AT ALL — reported before the request goes
        // anywhere, exactly as it is for an execution's `Task` state.
        if let Some(refused) = self.tasks.authorize(&call, request) {
            return Err(super::reported(refused));
        }
        // And the trial's own work allowance: a run that has asked for more work than
        // one interpretation may do makes no call.
        if let Some(failure) = self.out_of_work() {
            return Err(failure);
        }
        // What Step Functions adds to a PUBLICATION's entries is the attribution of
        // the publication to the run that made it; this trial runs no execution, so
        // the attribution it carries is the empty one this walk holds, and every other
        // call is made with the document the state built, unchanged.
        let attributed = super::super::integration::publication_request(
            &call,
            request,
            &self.execution_arn,
            self.state_machine_arn(),
        );
        let called = attributed.as_ref().unwrap_or(request);
        let Some(((answered, _answered_text), _began)) =
            self.perform_call(&call, called, self.call_within(within), None)
        else {
            // Unreachable: only a turn that has SAMPLED nothing and may be walked again
            // leaves a call in flight, and this trial walks one state once.
            return Err(unwound());
        };
        // A publication the service SERVED but which rejected an entry did not do this
        // task's work, so it is read as the failure it is before the answer becomes a
        // result.
        let answered = answered.and_then(|answer| {
            match super::super::integration::rejected_entries(&call, &answer) {
                Some(failed) => Err(failed),
                None => Ok(answer),
            }
        });
        match answered {
            Ok(answer) => {
                let result = super::super::integration::reported_result(&call, &answer);
                // The result is a document the state carries, so it is measured
                // against the ceiling every state's document is measured against.
                measure_payload(&result, SINGLE_STATE_LABEL)?;
                Ok(Some(result))
            }
            Err(failed) => Err(super::reported(failed)),
        }
    }

    /// The result-side filters over a state's raw result — `ResultSelector`, the
    /// state's own `Assign`, `ResultPath` against the state's own raw input, then
    /// `OutputPath` — recording what the state carried after each one.
    pub(super) fn place_recorded(
        &mut self,
        state: &Map<String, Value>,
        state_type: &str,
        raw: &Value,
        result: Value,
        context: &Value,
        inspection: &mut Inspection,
    ) -> Result<Value, Failure> {
        inspection.result = Some(self.echo(&result));
        let with_selector = SELECTOR_STATE_TYPES.contains(&state_type);
        let selected = select_result(state, result, context, with_selector)?;
        // "The effective result after Step Functions applies the ResultSelector
        // filter": the stage is the state's result as the result-side data flow
        // RECEIVES it, so a state whose type has no such filter — or that declares
        // none — reports its raw result there rather than nothing at all.
        inspection.after_result_selector = Some(self.echo(&selected));
        // And the state's own `Assign` reads that same document, as it does in a walk
        // ([`Interpreter::produced`]).
        self.jsonpath_assign(state, &selected, context)?;
        let placed = path_result(state, raw, selected)?;
        inspection.after_result_path = Some(self.echo(&placed));
        self.output_value(state, placed, context)
    }

    /// What `TestState` reports for a state whose work failed: the attempt one of its
    /// `Retry` retriers still owes (RETRIABLE), the catcher that takes the failure
    /// over (CAUGHT_ERROR), or the failure itself (FAILED).
    ///
    /// The two are the state's OWN error handling, read exactly as the walk reads it:
    /// the first retrier whose `ErrorEquals` names the error decides, and `Catch` is
    /// consulted only once no retrier has an attempt left.
    ///
    /// A failure the request's own `mock` raised is matched by the NAME the request gave
    /// it ([`Failure::matched_by_mocked`]): nothing was invoked for the state, so the
    /// name is one the caller reported for the state's work rather than a closure of a
    /// task's clock this service observed.
    pub(super) fn classify(
        &mut self,
        test: &StateTest<'_>,
        language: &'static str,
        raw: &Value,
        context: &Value,
        failure: Failure,
        mut inspection: Inspection,
    ) -> Trial {
        let state = test.state;
        // Whether this is the failure the request's `mock` named, which decides how the
        // state's own handlers are matched against it.
        let mocked = mocked_failure(test.mock, &failure);
        // Which `Retry` entry answers for this error, whether or not it still has an
        // attempt left: "the array index of the Retry which handled the exception" is
        // what the trial reports for a failure the state's own error handling took
        // over, and a state with no retrier for the error has none to name.
        let retrier = retry_entries(state, "Retry")
            .iter()
            .enumerate()
            .filter_map(|(index, retrier)| retrier.as_object().map(|retrier| (index, retrier)))
            .find(|(_, retrier)| failure.matched_by_reported(retrier, mocked));
        let retry_index = retrier.map(|(index, _)| i32::try_from(index).unwrap_or(i32::MAX));
        if let Some((_, retrier)) = retrier {
            let max_attempts = retrier
                .get("MaxAttempts")
                .and_then(Value::as_u64)
                .unwrap_or(DEFAULT_RETRY_MAX_ATTEMPTS);
            if test.retries_taken < max_attempts {
                let mut trial = Trial::failed(inspection, failure);
                trial.status = TEST_STATUS_RETRIABLE;
                trial.retry_index = retry_index;
                trial.retry_backoff_seconds =
                    Some(retry_delay_seconds(retrier, test.retries_taken).round() as i32);
                return trial;
            }
        }
        for (index, catcher) in retry_entries(state, "Catch").iter().enumerate() {
            let Some(catcher) = catcher.as_object() else {
                continue;
            };
            if !failure.matched_by_reported(catcher, mocked) {
                continue;
            }
            let Some(next) = catcher.get("Next").and_then(Value::as_str) else {
                return Trial::failed(
                    inspection,
                    runtime("a 'Catch' catcher must carry a string 'Next'".to_string()),
                );
            };
            // "When a state reports an error and it matches a catcher, the state's
            // output is the error output", placed through the catcher's own
            // `ResultPath` — or, in JSONata, through its own `Output`, which is one
            // of the two places `$states.errorOutput` is in scope.
            let error_output = failure.payload();
            let placed = match self.input_value(state, raw, context) {
                Ok(effective) => match language {
                    JSONATA => {
                        self.jsonata_output(catcher, &effective, None, Some(&error_output), context)
                    }
                    // The catcher's own `Assign` reads the error output it was handed in
                    // this language too, as it does in the walk
                    // ([`Interpreter::catch_or_fail`]).
                    _ => match self.jsonpath_assign(catcher, &error_output, context) {
                        Ok(()) => {
                            self.caught_output(catcher, raw, error_output, context, &mut inspection)
                        }
                        Err(failure) => Err(failure),
                    },
                },
                Err(failure) => Err(failure),
            };
            let mut trial = Trial::failed(inspection, failure);
            trial.status = TEST_STATUS_CAUGHT_ERROR;
            // What the catcher's own filters could not produce is no output of the
            // state, and the error the state RAISED is still the error it raised: the
            // handler that took the failure over is what this answer is about, so the
            // output member is simply absent for a catcher whose `ResultPath` cannot be
            // applied to the state's input, and the error and the cause stay the ones
            // the state reported.
            trial.output = placed.ok().map(|output| self.echo(&output));
            trial.next_state = Some(next.to_string());
            trial.catch_index = Some(i32::try_from(index).unwrap_or(i32::MAX));
            // A caught failure that a retrier of the state answered for first reports
            // that retrier's position beside the catcher's own.
            trial.retry_index = retry_index;
            return trial;
        }
        // A failure the state's own `Retry` answered for names that retrier even where
        // the attempts it allows are spent and no catcher took the failure over:
        // `retryIndex` is "the array index of the Retry which handled the exception", so
        // the handler that answered for the error is reported, and how many attempts it
        // has left decides the STATUS rather than whether it answered. A failure no
        // retrier of the state matched was handled by nothing, and names none.
        let mut trial = Trial::failed(inspection, failure);
        trial.retry_index = retry_index;
        trial
    }

    /// The output a CATCHER puts out for the failure it took over, recording the
    /// document that catcher's `ResultPath` placed.
    ///
    /// "When a state reports an error and it matches a catcher, the state's output is
    /// the error output": the error output is the result such a state has, so the
    /// catcher's own `ResultPath` is the filter that places it — and the document the
    /// placement produced is "the effective result combined with the raw state input
    /// after Step Functions applies the ResultPath filter", which is the one
    /// result-side stage a caught failure has. The catcher's own `Assign` has already
    /// read the error output by the time this is reached, exactly as it has in the walk.
    fn caught_output(
        &self,
        catcher: &Map<String, Value>,
        raw: &Value,
        error_output: Value,
        context: &Value,
        inspection: &mut Inspection,
    ) -> Result<Value, Failure> {
        let selected = select_result(catcher, error_output, context, true)?;
        let placed = path_result(catcher, raw, selected)?;
        inspection.after_result_path = Some(self.echo(&placed));
        self.output_value(catcher, placed, context)
    }
}

/// The state type whose own work is an ITERATION over items, and so the only one with
/// per-iteration stages and bounds of its own to report.
const MAP_STATE_TYPE: &str = "Map";

/// Whether `failure` is the one the request's `mock` named, read by the error and the
/// cause the request wrote for it.
///
/// Nothing was invoked for a mocked failure, so what identifies it is the pair the
/// request stated for the state's work — the same reading the state's own `Retry` and
/// `Catch` are matched by ([`Interpreter::classify`]).
fn mocked_failure(mock: Option<&Mock>, failure: &Failure) -> bool {
    match mock {
        Some(Mock::Error(mocked)) => mocked.error == failure.error && mocked.cause == failure.cause,
        _ => false,
    }
}


/// What this operation answers a `stateConfiguration.mapIterationFailureCount` that
/// counts more failed iterations than the state under test has iterations.
///
/// RECORDED text, and a FIXED sentence: the figure the request sent and the number of
/// iterations the state's items make are both the caller's own, so the refusal states
/// the rule rather than either of them.
pub(super) const MAP_ITERATION_FAILURES_PAST_ITERATIONS: &str =
    "Map iteration failure count must be less than or equal to the number of Map iterations";

/// What this operation answers a `Map` state tested with a mocked result array that
/// holds a different number of results than the state has iterations.
///
/// RECORDED text, and a FIXED sentence: both arrays are the caller's own — the input
/// array the state iterates and the mocked result array standing in for what those
/// iterations produced — so the refusal states the rule rather than either size.
pub(super) const MOCK_RESULTS_NOT_ONE_PER_ITERATION: &str =
    "Input array does not equal the mocked result array's size";

/// How many results the request's `mock` stands in for, for a mocked RESULT that is an
/// ARRAY: the results of the iterations it stands in for, one element each.
///
/// `None` for a request with no mock and for a mocked result of any other type, neither
/// of which states a count of iterations at all.
fn mocked_results(mock: Option<&Mock>) -> Option<usize> {
    match mock? {
        Mock::Result(Value::Array(results)) => Some(results.len()),
        _ => None,
    }
}

/// `number` as the modelled 32-bit integer an inspection bound is reported through.
///
/// `InspectionData$maxConcurrency` and `$toleratedFailureCount` are integers of a
/// minimum of zero, while the members they report are figures a definition may write in
/// any numeric form, so what is reported is the figure held to what that integer
/// carries.
fn reported_bound(number: f64) -> i32 {
    number.clamp(0.0, f64::from(i32::MAX)) as i32
}

/// The text an inspection stage whose document is a LIST of documents is reported in:
/// each document as the walk reports it ([`Interpreter::echo`]), between brackets and
/// separated by `", "`.
///
/// RECORDED encoding: the per-iteration stages of a `Map` state report the LIST of
/// documents its iterations are handed, which is not the encoding one JSON array
/// holding them has.
///
/// It is built document by document, and stops at what the modelled member carries
/// ([`MAX_PAYLOAD_BYTES`], the `SensitiveData` maximum every stage leaves through): a
/// stage longer than that is no value of the member, so neither the text nor the work of
/// building it grows with how many items a caller's array holds past that point.
#[derive(Debug)]
struct Listed {
    reported: String,
    /// Whether the list is still inside what the member carries.
    within: bool,
}

impl Default for Listed {
    fn default() -> Self {
        Self {
            reported: String::from("["),
            within: true,
        }
    }
}

impl Listed {
    /// Add one document, as the text it is reported in; `false` once the list has
    /// reached what the member carries, after which nothing more is held.
    fn push(&mut self, document: &str) -> bool {
        if !self.within {
            return false;
        }
        if self.reported.len() > 1 {
            self.reported.push_str(", ");
        }
        self.reported.push_str(document);
        self.within = self.reported.len() <= MAX_PAYLOAD_BYTES;
        if !self.within {
            self.reported = String::new();
        }
        self.within
    }

    /// The whole list, or `None` for one past what the member carries.
    fn reported(mut self) -> Option<String> {
        if !self.within {
            return None;
        }
        self.reported.push(']');
        Some(self.reported)
    }
}

/// What bounds the `Map` state under test, and how many iterations its items make.
///
/// The two are read together because both are needed to judge the failed-iteration
/// count the request carries: how many iterations there are at all, and the threshold
/// the state tolerates among them.
#[derive(Debug, Clone)]
struct MapBounds {
    /// How many iterations the state's items make — batches for a state that declares
    /// an `ItemBatcher` — or `None` where they are not this state's own input to
    /// derive.
    iterations: Option<usize>,
    /// How many ITEMS the state iterates, which a batched state holds more of than it
    /// has iterations, and `None` where they are not this state's own input to derive.
    ///
    /// Held beside the iteration count because the two figures answer different
    /// questions: how many iterations there are is what a failed-iteration count is
    /// weighed against, and how many ITEMS there are is what a tolerated-failure SHARE is
    /// a share of ([`MapBounds::breached`]).
    items: Option<usize>,
    /// `ToleratedFailureCount` as the state resolved it.
    tolerated_count: f64,
    /// `ToleratedFailurePercentage` as the state resolved it.
    tolerated_percentage: f64,
    /// Whether the state has a tolerated-failure threshold at all.
    tolerant: bool,
}

impl MapBounds {
    /// The bounds of a state that is not a `Map`: no iterations, and no threshold.
    fn none() -> Self {
        Self {
            iterations: None,
            items: None,
            tolerated_count: 0.0,
            tolerated_percentage: 0.0,
            tolerant: false,
        }
    }

    /// The failure a `Map` state whose `failures` iterations went PAST the threshold it
    /// declared ends with, or `None` where the threshold still tolerates them.
    ///
    /// "ToleratedFailureCount [...] the maximum number of failed items" and
    /// "ToleratedFailurePercentage [...] the maximum percentage of failed items" are
    /// weighed exactly as an execution's Map Run weighs them
    /// ([`MapBounds::admits`]), so one `Map` state never reports its failure budget two
    /// ways.
    ///
    /// What the threshold's own error reports is a budget that was EXCEEDED, and the
    /// failure the request mocked for a state it attributes to NO state inside it is the
    /// state's own report of its invocation rather than a child's: a budget admitting no
    /// failed iteration at all is none for such a report to exceed, so a state whose
    /// threshold tolerates nothing — the figure zero, a share no item of this state fits
    /// inside, a member the definition never wrote — ends at the failure that report
    /// named, under its own error and cause, which is what a `Retry` and a `Catch` of the
    /// state are matched against. Only a state that was allowed to go ON past a failed
    /// iteration reports the BREACH of what allowed it.
    ///
    /// A failure `attributed` to a state INSIDE this one is a CHILD's
    /// ([`StateTest::error_caused_by_state`]), and a failed child is exactly what the
    /// budget is a budget of: the count is weighed against the threshold the state
    /// declares whatever that threshold is, so a state allowed no failed child at all has
    /// its budget exhausted by the first one. RECORDED.
    fn breached(&self, failures: Option<u64>, attributed: bool) -> Option<Failure> {
        let failures = failures.filter(|failures| *failures > 0)?;
        // The budget has to admit a failure before a report of the state's own can go past
        // it, and it has to not admit the ones the request counted.
        if !attributed && (!self.tolerant || !self.admits(1)) {
            return None;
        }
        if self.admits(failures) {
            return None;
        }
        Some(named(
            TOLERATED_FAILURE_ERROR,
            TOLERATED_FAILURE_CAUSE.to_string(),
        ))
    }

    /// Whether the thresholds this state declared tolerate `failures` failed iterations,
    /// read exactly as an execution's Map Run reads them
    /// ([`super::super::within_tolerated_failures`]).
    ///
    /// The SHARE is a share of the state's ITEMS — "the maximum percentage of failed
    /// items" — which a batched state holds more of than it has iterations, and which is
    /// the total an execution's run reads it off as well ([`super::map_items::item_total`]).
    fn admits(&self, failures: u64) -> bool {
        super::super::within_tolerated_failures(
            i64::try_from(failures).unwrap_or(i64::MAX),
            i64::try_from(self.items.unwrap_or(0)).unwrap_or(i64::MAX),
            self.tolerated_count as i64,
            self.tolerated_percentage,
        )
    }
}

/// `TestExecutionStatus`' `SUCCEEDED`: the state's work produced an output
/// (`smithy_query(query="shape",shape="TestExecutionStatus")` -> `CAUGHT_ERROR |
/// FAILED | RETRIABLE | SUCCEEDED`).
pub const TEST_STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// `TestExecutionStatus`' `FAILED`: the state failed, and neither a `Retry` nor a
/// `Catch` of its own answers for the error it failed with.
pub const TEST_STATUS_FAILED: &str = "FAILED";

/// `TestExecutionStatus`' `RETRIABLE`: the state failed with an error one of its
/// `Retry` retriers matches and still has attempts left for, so the state machine
/// would re-run it.
pub const TEST_STATUS_RETRIABLE: &str = "RETRIABLE";

/// `TestExecutionStatus`' `CAUGHT_ERROR`: the state failed and one of its `Catch`
/// catchers took the failure over, so the execution continues at that catcher's
/// `Next` with the error output.
pub const TEST_STATUS_CAUGHT_ERROR: &str = "CAUGHT_ERROR";

/// The state types whose `Parameters` member is a payload template over the state's
/// effective INPUT (see [`executable_members`]); the other types declare no such
/// member, so no `afterParameters` stage exists for them.
const TEMPLATED_STATE_TYPES: &[&str] = &["Map", "Parallel", "Pass", "Task"];

/// The state types whose `ResultSelector` member is a payload template over the
/// state's raw RESULT. `Pass` is absent: the Amazon States Language gives it a
/// `Result`, not a `ResultSelector`.
const SELECTOR_STATE_TYPES: &[&str] = &["Map", "Parallel", "Task"];

/// The state types whose own work is an INVOCATION — a service integration, an
/// iteration over items, a set of branches — rather than a function of the state's
/// data alone.
///
/// "TestState only supports the following when a mock is specified: Activity tasks,
/// .sync or .waitForTaskToken service integration patterns, Parallel, or Map states":
/// a state of one of these types is tested through its mocked outcome, and the
/// operation refuses to test a `Map` or a `Parallel` without one.
pub const INVOKING_STATE_TYPES: &[&str] = &["Map", "Parallel", "Task"];

/// A mocked outcome for the state under test: "A JSON object that contains a mocked
/// `result` or `errorOutput`", which stands in for the invocation the state would
/// otherwise make. Nothing is invoked for a mocked state; what the mock names IS the
/// state's result or failure, and the state's own data flow is applied to it.
#[derive(Debug, Clone)]
pub enum Mock {
    /// `mock.result`: "A JSON string containing the mocked result of the state
    /// invocation."
    Result(Value),
    /// `mock.errorOutput`: "the mocked response is returned as a JSON object that
    /// contains an `error` and `cause` field."
    Error(Failure),
}

/// What `TestState` reports about one state's data processing: the document the state
/// carried after each filter of the Amazon States Language's data flow.
///
/// A stage a state has no member for is left unreported rather than repeated, and the
/// result-side stages exist only for a state that produces a result of its own.
#[derive(Debug, Clone, Default)]
pub struct Inspection {
    /// "The raw state input", as the caller wrote it.
    pub input: Option<String>,
    /// "The input after Step Functions applies the InputPath filter."
    pub after_input_path: Option<String>,
    /// "The effective input after Step Functions applies the Parameters filter."
    pub after_parameters: Option<String>,
    /// "The input after Step Functions applies an Arguments filter. This event will
    /// only be present when QueryLanguage for the state machine or individual states
    /// is set to JSONata" — the JSONata-mode member the other language's
    /// `afterParameters` corresponds to.
    pub after_arguments: Option<String>,
    /// "JSON string that contains the set of workflow variables after execution of
    /// the state", for a state that assigned any: the `Assign` of a JSONata state is
    /// what writes them.
    pub variables: Option<String>,
    /// "The state's raw result."
    pub result: Option<String>,
    /// "The effective result after Step Functions applies the ResultSelector filter."
    pub after_result_selector: Option<String>,
    /// "The effective result combined with the raw state input after Step Functions
    /// applies the ResultPath filter."
    pub after_result_path: Option<String>,
    /// "The effective input after the ItemsPath filter is applied. Not populated when
    /// the QueryLanguage is JSONata."
    pub after_items_path: Option<String>,
    /// "An array containing the inputs for each Map iteration, transformed by the
    /// ItemSelector specified in a Map state."
    pub after_item_selector: Option<String>,
    /// "The effective input after the ItemBatcher filter is applied in a Map state",
    /// for a state that declares one: the batches its iterations are handed.
    pub after_item_batcher: Option<String>,
    /// "The effective input after the ItemsPointer filter is applied in a Map state",
    /// for a state whose `ItemReader` declares one: the array that pointer selected
    /// inside the document its dataset is.
    pub after_items_pointer: Option<String>,
    /// "The max concurrency of the Map state", as the state resolved it, for a state
    /// that declares the bound.
    pub max_concurrency: Option<i32>,
    /// "The tolerated failure threshold for a Map state as defined in number of Map
    /// state iterations", as the state resolved it, for a state that declares it.
    pub tolerated_failure_count: Option<i32>,
    /// "The tolerated failure threshold for a Map state as defined in percentage of
    /// Map state iterations", as the state resolved it, for a state that declares it.
    pub tolerated_failure_percentage: Option<f32>,
}

/// What one state, tested by itself, produced.
#[derive(Debug, Clone)]
pub struct Trial {
    /// One of [`TEST_STATUS_SUCCEEDED`], [`TEST_STATUS_FAILED`],
    /// [`TEST_STATUS_RETRIABLE`] and [`TEST_STATUS_CAUGHT_ERROR`].
    pub status: &'static str,
    pub output: Option<String>,
    /// Where the state transitions to. "If you haven't defined a next state in your
    /// definition or if the execution of the state fails, this field doesn't contain
    /// a value."
    pub next_state: Option<String>,
    pub error: Option<String>,
    pub cause: Option<String>,
    pub inspection: Inspection,
    /// The position in `Retry` of the retrier that answers for the failure, and how
    /// long that retrier waits before the attempt a [`TEST_STATUS_RETRIABLE`] failure
    /// owes.
    pub retry_index: Option<i32>,
    pub retry_backoff_seconds: Option<i32>,
    /// The position in `Catch` of the catcher that took a
    /// [`TEST_STATUS_CAUGHT_ERROR`] failure over.
    pub catch_index: Option<i32>,
    /// The request the trial could not be run for at all, as the sentence the
    /// operation refuses it with.
    ///
    /// A member of the request judged against the STATE under test — a figure that
    /// describes more iterations than the state has — is a defect of the request
    /// rather than an outcome of the state, so it is answered as the operation's own
    /// refusal and nothing of this trial is reported.
    pub refused: Option<String>,
}

impl Trial {
    /// The trial of a state that produced `output`.
    fn succeeded(output: Option<String>, next_state: Option<String>, inspection: Inspection) -> Self {
        Self {
            status: TEST_STATUS_SUCCEEDED,
            output,
            next_state,
            error: None,
            cause: None,
            inspection,
            retry_index: None,
            retry_backoff_seconds: None,
            catch_index: None,
            refused: None,
        }
    }

    /// The trial of a state that failed with nothing of its own to answer for it.
    ///
    /// `error` and `cause` leave through the modelled `SensitiveError` (0..256) and
    /// `SensitiveCause` (0..32768) shapes, so they are bounded exactly as an
    /// execution's are: a name past its maximum is TRIMMED where it is reported
    /// ([`trimmed_error`]), since what the state raised is what the caller has to see,
    /// while an over-long cause keeps the error name and is clipped to what the service
    /// reports.
    ///
    /// This is the reporting boundary of the single-state trial, so a quota sentence
    /// raised with no producer named ([`UNNAMED_PRODUCER`]) names the state under test
    /// here, exactly as an execution's own state names itself in it ([`diagnosed`]).
    fn failed(inspection: Inspection, failure: Failure) -> Self {
        let Failure { error, cause, .. } = produced_by_state(SINGLE_STATE_LABEL, failure);
        Self {
            status: TEST_STATUS_FAILED,
            output: None,
            next_state: None,
            error: error.as_deref().map(trimmed_error),
            cause: cause.map(clip_cause),
            inspection,
            retry_index: None,
            retry_backoff_seconds: None,
            catch_index: None,
            refused: None,
        }
    }

    /// The trial a request the operation REFUSES reports: nothing of the state, and
    /// the sentence the request is refused with ([`Trial::refused`]).
    fn refusal(inspection: Inspection, message: String) -> Self {
        Self {
            refused: Some(message),
            ..Self::succeeded(None, None, inspection)
        }
    }
}
