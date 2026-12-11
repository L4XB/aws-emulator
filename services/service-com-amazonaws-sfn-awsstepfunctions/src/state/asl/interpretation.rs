// SPDX-License-Identifier: CC0-1.0

//! Where one walk of a definition BEGINS and what it reports: the entry point every
//! other module of this interpretation is driven through.
//!
//! One concern of the interpreter, held in one file. The states themselves are walked
//! beside this ([`super::walk`], [`super::frame`], [`super::map_items`]); what lives here
//! is the one function that builds the interpreter, places the walk in the history it
//! appends to, and turns what the walk reached into the [`Run`] the store records —
//! including the work the execution handed over and is still waiting at.

use super::*;

/// One walk of `definition`, and whether the reply [`Entry::Reply`] carries was
/// applied in it.
///
/// `entry` is where the walk begins: at `StartAt`, at the state a reply answers, or at
/// the step a redrive continues from.
///
/// `elapsed` is the span the execution had already spent before this walk's first
/// state, which a definition-level `TimeoutSeconds` counts.
///
/// `first_event_id` is the id the first event this walk records carries
/// ([`Interpreter::first_event_id`]).
///
/// `parks_at_waits` is whether a `Wait` state whose span is still ahead SUSPENDS this
/// walk ([`ParkedWait`]): an asynchronous run reports an execution that is running, so
/// what is still ahead of it happens later, while a SYNCHRONOUS one answers the whole
/// outcome in its own call and waits the spans out there
/// ([`super::super::MAX_SYNCHRONOUS_RUN_DURATION`]).
#[allow(clippy::too_many_arguments)]
pub(super) fn interpret(
    definition: &str,
    input: &str,
    start: SystemTime,
    context: &Context,
    entry: Entry,
    elapsed: Duration,
    first_event_id: i64,
    settle: Duration,
    parks_at_waits: bool,
    tasks: &dyn Tasks,
) -> (Run, bool) {
    // The `Wait` state this walk is CONTINUING from, whose own span is behind the
    // execution rather than ahead of it ([`Entry::AfterWait`]).
    let elapsed_wait = match &entry {
        Entry::AfterWait(state_name, ..) => Some(state_name.clone()),
        _ => None,
    };
    // The work this walk may do, installed for the thread it runs on and restored when
    // it ends: every primitive the walk reaches charges what it spends to this, and
    // what runs on this thread afterwards is metered by its own allowance
    // ([`work_meter`]).
    let _allowance = WorkAllowance::of(MAX_INTERPRET_WORK);
    let document: Value = match serde_json::from_str(definition) {
        Ok(document) => document,
        Err(why) => {
            return (
                failed(
                    Vec::new(),
                    Duration::ZERO,
                    runtime(format!(
                        "the state machine definition is not valid JSON: {}",
                        crate::state::json_parse_diagnostic(definition, &why)
                    )),
                ),
                false,
            );
        }
    };
    let (Some(start_at), Some(states)) = (
        document.get("StartAt").and_then(Value::as_str),
        document.get("States").and_then(Value::as_object),
    ) else {
        return (
            failed(
                Vec::new(),
                Duration::ZERO,
                runtime(
                    "the state machine definition carries no 'StartAt' and 'States' pair"
                        .to_string(),
                ),
            ),
            false,
        );
    };
    // The query language the definition is written in, which every state inherits
    // unless it declares one of its own: both of the languages `QueryLanguage`
    // selects between are evaluated ([`super::super::jsonata`] for JSONata), so a definition
    // declaring either is RUN. A value that is neither is no query language the
    // language defines, which `validate` refuses at create time and the walk reports
    // here for a definition stored before it did.
    let language = match declared_language(document.get("QueryLanguage")) {
        Ok(Some(declared)) => declared,
        Ok(None) => JSONPATH,
        Err(why) => {
            return (
                failed(Vec::new(), Duration::ZERO, runtime(why)),
                false,
            );
        }
    };
    let input_value: Value = match serde_json::from_str(input) {
        Ok(value) => value,
        Err(why) => {
            return (
                failed(
                    Vec::new(),
                    Duration::ZERO,
                    runtime(format!(
                        "the execution input is not valid JSON: {}",
                        crate::state::json_parse_diagnostic(input, &why)
                    )),
                ),
                false,
            );
        }
    };

    // A walk that CONTINUES an execution begins at the state whose task the reply
    // answers, or at the step a redrive continues from, with the raw input that state
    // was entered with; one that is an attempt of its own begins at `StartAt` with the
    // execution's input. A state the definition no longer declares — the state machine
    // an execution started through an unqualified ARN has been updated since — is no
    // step to continue from, so such a walk is an attempt of its own.
    //
    // And where a walk CONTINUES an execution, the entry of the state it continues at
    // is one event the preserved history already holds ([`ContinuedEntry`]); a walk
    // that is an attempt of its own records every entry it makes, so it continues
    // nothing.
    let (reply, job_reply, callback_reply, resume_frames, start_at, first_input, continued_entry) =
        match entry {
            // A task of a `Parallel` BRANCH is answered one level in, exactly as a job
            // started there is: the walk re-enters the concurrent states the stored task
            // names, outermost first, and the frames are what it picks up at each of them
            // ([`ParkedFrame`]).
            Entry::Reply(reply, state_input) => {
                let frames = reply.frames.clone();
                let entered = reply.entered_event_id.map(ContinuedEntry::replayed);
                let (start_at, first_input) = match frames.first() {
                    Some(frame) => (frame.state_name.clone(), frame.state_input.clone()),
                    None => (reply.state_name.clone(), state_input),
                };
                (
                    Some(reply),
                    None,
                    None,
                    frames,
                    start_at,
                    first_input,
                    entered,
                )
            }
            // A job the task of a `Parallel` BRANCH started is answered one level in:
            // the walk re-enters the concurrent states the parked record names, outermost
            // first, and the frames are what it picks up at each of them
            // ([`ParkedFrame`]).
            Entry::Job(reply, state_input) => {
                let frames = reply.frames.clone();
                let entered = reply.entered_event_id.map(ContinuedEntry::replayed);
                match frames.first() {
                    Some(frame) => {
                        let state_name = frame.state_name.clone();
                        let state_input = frame.state_input.clone();
                        (
                            None,
                            Some(reply),
                            None,
                            frames,
                            state_name,
                            state_input,
                            entered,
                        )
                    }
                    None => {
                        let state_name = reply.state_name.clone();
                        (
                            None,
                            Some(reply),
                            None,
                            Vec::new(),
                            state_name,
                            state_input,
                            entered,
                        )
                    }
                }
            }
            Entry::Callback(reply, state_input) => {
                let frames = reply.frames.clone();
                let entered = reply.entered_event_id.map(ContinuedEntry::replayed);
                let (start_at, first_input) = match frames.first() {
                    Some(frame) => (frame.state_name.clone(), frame.state_input.clone()),
                    None => (reply.state_name.clone(), state_input),
                };
                (
                    None,
                    None,
                    Some(reply),
                    frames,
                    start_at,
                    first_input,
                    entered,
                )
            }
            Entry::At(state_name, state_input, entered) if states.contains_key(&state_name) => (
                None,
                None,
                None,
                Vec::new(),
                state_name,
                state_input,
                entered.map(ContinuedEntry::rerun),
            ),
            // The `Wait` state whose wait has run out is entered again exactly as the
            // step above is; that its wait is spent is carried by `elapsed_wait` below.
            Entry::AfterWait(state_name, state_input, entered)
                if states.contains_key(&state_name) =>
            {
                (
                    None,
                    None,
                    None,
                    Vec::new(),
                    state_name,
                    state_input,
                    entered.map(ContinuedEntry::rerun),
                )
            }
            // A walk that begins at `StartAt` enters that state itself, whatever record
            // sent it here: there is no preserved entry of it to name.
            Entry::At(..) | Entry::AfterWait(..) | Entry::Start => (
                None,
                None,
                None,
                Vec::new(),
                start_at.to_string(),
                input_value.clone(),
                None,
            ),
        };

    // The work this execution had ALREADY handed over before this walk, as the record
    // that sent the walk here carries it: whichever of the three answers this is, the
    // concurrent units still waiting at those tasks are not run — and their work is not
    // handed over — a second time ([`OutstandingWork`]). A walk that is an attempt of
    // its own has handed nothing over yet.
    let outstanding = match (&reply, &job_reply, &callback_reply) {
        (Some(reply), _, _) => reply.outstanding.clone(),
        (_, Some(reply), _) => reply.outstanding.clone(),
        (_, _, Some(reply)) => reply.outstanding.clone(),
        _ => Vec::new(),
    };

    // The documents this walk was GIVEN as text, each with the bytes it is reported
    // in: the caller's own input, and every document the definition itself writes
    // ([`Supplied`]). The input is remembered LAST, so a document the caller sent and
    // the definition also writes is reported in the caller's own bytes.
    let mut supplied = Supplied::default();
    supplied.definition(definition, 0);
    supplied.supplied(input);
    let mut interpreter = Interpreter {
        // The quota is the EXECUTION's, so a walk that continues one is held to what
        // its history has not recorded yet: the id the first event of this walk carries
        // is one past the events already in it, and one more is kept for the event the
        // history ENDS on ([`TERMINAL_EVENT_RESERVE`]).
        events_left: MAX_HISTORY_EVENTS
            .saturating_sub(
                usize::try_from(first_event_id.saturating_sub(FIRST_EVENT_ID))
                    .unwrap_or(usize::MAX),
            )
            .saturating_sub(TERMINAL_EVENT_RESERVE),
        // This walk is the EXECUTION's own, so the events it records are its history.
        unheld: None,
        held: Vec::new(),
        depth: 0,
        call_wait_left: MAX_CALL_WAIT_DURATION,
        // What is left of a definition-level `TimeoutSeconds` for this walk: the span
        // the execution had already spent counts towards it, so what remains is what
        // this walk's own offsets are judged against — both as it goes and once it is
        // done (below).
        timeout_left: definition_timeout(&document).map(|timeout| timeout.saturating_sub(elapsed)),
        timed_out: false,
        retry_count: 0,
        // Where the walk's clock stands before any state is reached: the offset every
        // instant it reports is measured from ([`Interpreter::clock_offset`]) is the one
        // the states themselves carry, which begins at none.
        clock_offset: elapsed,
        // And what those offsets stand ON: the span the execution had already been
        // charged when this walk's first state was reached, which is none for an attempt
        // of its own and the span already spent for a walk that CONTINUES an execution.
        clock_base: elapsed,
        steps: Vec::new(),
        first_event_id,
        start,
        settle,
        base_context: context.value(&input_value, start),
        tasks,
        waiting: Vec::new(),
        parked: None,
        parked_wait: None,
        // And nothing of this walk's own `Map` states has suspended where it begins.
        parked_map_run: None,
        suspended_item: None,
        parks_at_waits,
        elapsed_wait,
        abandoned: Vec::new(),
        aborted_task: Vec::new(),
        // Nothing the walk reached was already outstanding where it begins, and the walk
        // is inside no concurrent unit yet.
        refreshed: Vec::new(),
        outstanding,
        inside: Vec::new(),
        // Nothing has failed beside this walk: it is the execution's own, not a branch
        // of a `Parallel` state.
        cancel_after: None,
        // The concurrent states this walk has to re-enter to reach the state a job's
        // outcome answers; empty for every other walk.
        resume_frames,
        map_depth: 0,
        map_runs: Vec::new(),
        map_runs_entered: 0,
        map_runs_entered_by_label: BTreeMap::new(),
        reply,
        job_reply,
        callback_reply,
        resumed_attempts: None,
        attempts_spent: Vec::new(),
        resumed: None,
        // A child execution's ARN is minted in the state machine's OWN region, from
        // the state machine's own ARN, so it agrees with the parent execution's
        // however the request that started it was signed.
        machine_name: context.state_machine_name.clone(),
        region: super::super::arn_region(&context.state_machine_arn),
        // The state machine this walk runs, as its own record is addressed by: the ARN
        // the execution carries, which no nested state list moves.
        machine_arn: context.state_machine_arn.clone(),
        // The execution this walk runs, which the `taskToken` a callback task's call
        // carries names ([`Interpreter::fresh_task_token`]).
        execution_arn: context.execution_arn.clone(),
        child_counter: 0,
        express: context.express,
        // Set by the walk, if a state of the definition fails.
        failed_at: None,
        // The query language the definition declares, which a state inherits unless
        // it declares one of its own.
        language,
        // A run has assigned nothing where it starts.
        variables: BTreeMap::new(),
        assigned: BTreeMap::new(),
        // The execution's own input, as the caller wrote it: a state's data that IS
        // that document is echoed in the caller's bytes rather than re-encoded.
        supplied: supplied.clone(),
        // The entry the preserved history already holds for the state this walk
        // continues at, which that state's own diagnoses name.
        continued_entry,
        // Decided when that entry is taken, for the state that takes it.
        skipping_entry: false,
        // Read off the entry of the state being run ([`Interpreter::step`]).
        entered_at: FIRST_EVENT_ID,
        // Nothing has been started or unwound where a walk begins ([`map_items`]).
        started: None,
        probing: None,
        unwinding: false,
    };
    // And the same documents for the diagnoses this walk's own expressions word, which
    // quote the document they could not be applied to ([`GivenDocuments`]).
    let _given = GivenDocuments::of(&supplied);
    let branch = interpreter.walk(
        states,
        &start_at,
        first_input,
        Duration::ZERO,
        &Scope::default(),
    );
    let mut waiting = std::mem::take(&mut interpreter.waiting);
    let mut parked = interpreter.parked.take();
    let mut parked_wait = interpreter.parked_wait.take();
    let mut parked_map_run = interpreter.parked_map_run.take();
    let mut aborted_task = std::mem::take(&mut interpreter.aborted_task);
    // The work this execution had already handed over that the walk reached again and
    // left exactly where it was ([`Run::refreshed`]).
    let refreshed = std::mem::take(&mut interpreter.refreshed);
    let abandoned = std::mem::take(&mut interpreter.abandoned);
    // Whether the walk STOPPED at the definition's own timeout rather than reaching an
    // outcome of its own, which the reporting below answers for.
    let stopped_at_timeout = interpreter.timed_out;
    let mut steps = interpreter.steps;
    // One execution's Map Runs are reported "in the order their states were entered",
    // which is the position each one carries. A nested Distributed Map inside another's
    // items finishes first, so the list is built in finish order and put in entry order
    // HERE, once nothing can prune it any more.
    let mut entered = interpreter.map_runs;
    entered.sort_by_key(|(entered, _)| *entered);
    let mut map_runs: Vec<StartedMapRun> =
        entered.into_iter().map(|(_, map_run)| map_run).collect();
    let mut end = branch.end;
    // A walk that applied a reply reports only what FOLLOWS it: the steps the replying
    // state writes before the reply is placed are the ones the call that scheduled the
    // task already recorded.
    let resumed = interpreter.resumed;
    if let Some(resumed) = resumed {
        steps.drain(..resumed.index.min(steps.len()));
        for step in &mut steps {
            step.after = step.after.saturating_sub(resumed.at);
        }
        map_runs.retain(|map_run| map_run.started_at >= resumed.at);
        for map_run in &mut map_runs {
            map_run.started_at = map_run.started_at.saturating_sub(resumed.at);
            map_run.stopped_at = map_run.stopped_at.saturating_sub(resumed.at);
            for item in &mut map_run.items {
                item.started_at = item.started_at.saturating_sub(resumed.at);
                item.finished_at = item.finished_at.saturating_sub(resumed.at);
            }
            for child in &mut map_run.children {
                child.started_at = child.started_at.saturating_sub(resumed.at);
                child.finished_at = child.finished_at.saturating_sub(resumed.at);
                if let Some(waiting) = child.waiting.as_mut() {
                    waiting.at = waiting.at.saturating_sub(resumed.at);
                }
            }
        }
        for waiting in &mut waiting {
            waiting.at = waiting.at.saturating_sub(resumed.at);
        }
        if let Some(parked) = parked.as_mut() {
            parked.at = parked.at.saturating_sub(resumed.at);
        }
        if let Some(parked_wait) = parked_wait.as_mut() {
            parked_wait.at = parked_wait.at.saturating_sub(resumed.at);
        }
        if let Some(parked_map_run) = parked_map_run.as_mut() {
            parked_map_run.at = parked_map_run.at.saturating_sub(resumed.at);
        }
        for aborted in &mut aborted_task {
            aborted.at = aborted.at.saturating_sub(resumed.at);
        }
        end = end.saturating_sub(resumed.at);
    }
    let applied = resumed.is_some();

    // A definition-level `TimeoutSeconds` bounds the whole execution: a run that got
    // past it ended TIMED_OUT at the timeout, whatever it went on to compute. The span
    // an execution had already spent before this walk — the time a task it was
    // suspended at stayed outstanding, say — counts towards it, so what is left of the
    // timeout for THIS walk is what its own offsets are judged against.
    if let Some(timeout) = definition_timeout(&document) {
        let remaining = timeout.saturating_sub(elapsed);
        if end > remaining || stopped_at_timeout {
            let kept = steps
                .into_iter()
                .filter(|step| step.after <= remaining)
                .collect();
            // A Map Run the walk only reached past the timeout never started, exactly
            // as the events past it never happened; one that had started stopped WHEN
            // THE EXECUTION DID, so its own stop cannot be later than the timeout.
            let kept_map_runs = map_runs
                .into_iter()
                .filter(|map_run| map_run.started_at <= remaining)
                .map(|mut map_run| {
                    map_run.stopped_at = map_run.stopped_at.min(remaining);
                    // An item whose iteration would only have finished past the
                    // timeout never finished: the execution ended first, so the Map
                    // Run never counted it.
                    map_run.items.retain(|item| item.finished_at <= remaining);
                    // And the child execution that item ran as never finished
                    // either, for the same reason.
                    map_run
                        .children
                        .retain(|child| child.finished_at <= remaining);
                    // A Map Run whose items were still being worked on ENDED with the
                    // execution around it: its own allowance ran out, so the run was
                    // stopped rather than reaching the status its items would have
                    // produced, and the child that was waiting at an activity task is
                    // not reported as started — the execution ended before any worker
                    // could be handed that task.
                    if map_run.suspended {
                        map_run.status = super::super::MAP_RUN_STATUS_ABORTED;
                        map_run.suspended = false;
                        map_run.children.retain(|child| child.waiting.is_none());
                    }
                    map_run
                })
                .collect();
            let mut timed_out = terminal(
                kept,
                remaining,
                super::super::EVENT_EXECUTION_TIMED_OUT,
                super::super::EXECUTION_STATUS_TIMED_OUT,
                None,
                // RECORDED: a machine-level timeout reports the STATUS and nothing
                // else — no `error` and no `cause` — unlike the task-level
                // `TimeoutSeconds`, which fails its state with [`TIMEOUT_ERROR`]. What
                // ran out is the execution's own allowance rather than anything a state
                // did, so there is no failure to name.
                None,
                None,
            )
            .with_map_runs(kept_map_runs);
            // The EVENT the execution ends on names the bound that ended it, though:
            // "executionTimedOutEventDetails" carries the error of the closure, which is
            // the name the language gives an execution that ran past its own allowance
            // ([`TIMEOUT_ERROR`]) — the one a `Catch` or a `Retry` of that closure names.
            if let Some(ended) = timed_out.steps.last_mut() {
                ended.details.error = Some(TIMEOUT_ERROR.to_string());
            }
            // The execution ended at the timeout, so a job it had started is waited
            // for by nothing: it is the caller's to stop, like a job a failed state
            // abandoned.
            timed_out.abandoned = abandoned;
            timed_out.abandoned.extend(parked);
            return (timed_out, applied);
        }
    }

    // An execution that SUSPENDED reached no outcome: the walk stopped at an activity
    // task, and what happens next is a worker's reply, it parked at the job a
    // run-a-job integration started, and what happens next is that job finishing, it
    // parked at a `Wait` state, and what happens next is that wait running out, or it
    // suspended at a `Map` state whose items are not done, and what happens next is
    // that Map Run finishing them. So the run reports what it is waiting for and no
    // terminal event is written. Two checks come FIRST, so a run that cannot reach it is
    // not reported as waiting for it: the definition-level timeout above, which a run's
    // own `Wait` states can already have spent, and the branch's outcome, which is a
    // FAILURE where the document the task would carry outgrew what a state may produce.
    if branch.outcome.is_ok()
        && (!waiting.is_empty()
            || !refreshed.is_empty()
            || parked.is_some()
            || parked_wait.is_some()
            || parked_map_run.is_some())
    {
        return (
            Run {
                status: super::super::EXECUTION_STATUS_RUNNING,
                output: None,
                error: None,
                cause: None,
                // A run that is WAITING has failed at nothing, so no state has worded a
                // diagnosis of its own.
                diagnosed: None,
                steps,
                elapsed: end,
                waiting,
                refreshed,
                parked,
                parked_wait,
                parked_map_run,
                abandoned,
                // A run still waiting at its tasks has nothing to report as aborted:
                // nothing has failed around them.
                aborted_task: Vec::new(),
                map_runs,
                // A run that is WAITING failed at nothing: what happens next is a
                // worker's reply, the job finishing, the wait running out or the Map
                // Run finishing its items.
                stopped_at: None,
            },
            applied,
        );
    }

    // A walk that reached an OUTCOME of its own is waiting for no Map Run's items: a
    // run whose children this walk left waiting at activity tasks ended with the
    // execution around it, so it is reported as the run that was stopped rather than as
    // one still working, and no task is queued for a child nothing waits at.
    let mut map_runs = map_runs;
    for map_run in &mut map_runs {
        if map_run.suspended {
            map_run.status = super::super::MAP_RUN_STATUS_ABORTED;
            map_run.suspended = false;
            map_run.children.retain(|child| child.waiting.is_none());
        }
    }
    let mut run = match branch.outcome {
        // A state's input and output is a JSON DOCUMENT: the document the run ended
        // with is reported as [`echoed_payload`] reports every document this module
        // answers — the caller's own BYTES when no state transformed what they wrote,
        // and the encoding the walk produced it in when the definition built it.
        Ok(value) => {
            succeeded(steps, end, echoed_payload(&value, &supplied)).with_map_runs(map_runs)
        }
        Err(failure) => failed(steps, end, failure).with_map_runs(map_runs),
    };
    // The unsuccessful step this walk stopped at, for the redrive that continues the
    // execution from it.
    run.stopped_at = interpreter.failed_at;
    // A job the walk started and then abandoned — and the one it had parked at, where
    // the execution went on to fail anyway — is the caller's to STOP: the task that
    // started it will never finish, so the job it started is not left running behind
    // it.
    run.abandoned = abandoned;
    run.abandoned.extend(parked);
    // And the task a sibling branch's failure stopped was already queued under its
    // activity: the walk reports it beside its own outcome, so a worker polling that
    // activity is handed the task the state really scheduled.
    run.aborted_task = aborted_task;
    (run, applied)
}
