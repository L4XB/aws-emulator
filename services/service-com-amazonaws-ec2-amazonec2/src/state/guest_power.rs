// SPDX-License-Identifier: CC0-1.0

//! How one instance's GUEST powers its own machine down or restarts it: the programs an
//! operating system halts itself with, the kernel's magic SysRq trigger, and the request they
//! leave for the instance's own lifecycle to act on.
//!
//! # Why a guest needs this
//!
//! "Indicates whether an instance stops or terminates when you initiate shutdown from the
//! instance" (`InstanceAttribute$InstanceInitiatedShutdownBehavior`): the attribute names what
//! EC2 does when the SHUTDOWN comes from inside the machine rather than from an API call, so
//! something inside the machine has to be able to start one. A guest whose `poweroff` does
//! nothing leaves that attribute with nothing to act on, and a client waiting for the instance
//! to settle waits for a move no program could ask for.
//!
//! # What is real here
//!
//! The programs are programs OF THE GUEST, performed by the same bounded, in-process shell
//! session the guest's own boot script and a delivered command run in
//! ([`super::guest_console`], [`super::guest_commands`]): each one reads its own invocation,
//! records what the machine was asked to do, and writes what such a program writes — nothing.
//! Nothing here starts a process, reaches a host path or opens a socket, and no instance moves
//! from this module: what a program leaves is a REQUEST on the machine's own init record
//! ([`super::GuestRuntime::power_request`]), which the store applies to the instance once the
//! session is over ([`super::ComAmazonawsEc2Amazonec2State::apply_guest_power_request`]) — the
//! way every other thing a guest's program does reaches the store.
//!
//! Two surfaces ask for it, and both are the machine's own:
//!
//! * the INIT system's programs — `shutdown`, `halt`, `poweroff`, `reboot`, the init control
//!   program's own power verbs and `init`/`telinit` with a run level — which is how a script
//!   written for any Linux distribution powers the machine off ([`power_programs`]);
//! * the kernel's MAGIC SYSRQ trigger, `/proc/sysrq-trigger`, whose documented keys include
//!   `o` ("will shut your system off") and `b` ("will immediately reboot the system"), which a
//!   script that wants the machine to go down without asking the init system writes to
//!   ([`power_write_sink`]).
//!
//! A form neither surface performs — a shutdown scheduled for a LATER time, a run level that
//! is not a power state, a SysRq key that is no power key — leaves no request at all, so
//! nothing moves for a command this emulator did not carry out.

use ::std::sync::Arc;
use ::std::time::SystemTime;

use ::service_common::posix_shell_session::{EnvironmentPrograms, ProgramFiles, ProgramOutcome};
use ::service_common::posix_shell_volume::{FileWrites, FileWritten};

use super::guest_services::GuestServices;

/// What a program of the guest asked the machine itself to do.
///
/// Not a modelled shape: what a client reads is the INSTANCE's state afterwards, which is what
/// [`super::ComAmazonawsEc2Amazonec2State::apply_guest_power_request`] derives from this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestPowerRequest {
    /// The machine was asked to stop running — `poweroff`, `halt`, `shutdown -h now`, SysRq
    /// `o`. What the INSTANCE then does is its own
    /// `InstanceInitiatedShutdownBehavior`.
    PowerOff,
    /// The machine was asked to restart — `reboot`, `shutdown -r now`, `init 6`, SysRq `b`:
    /// the operating system comes up again and the instance stays where it is.
    Restart,
}

/// The status one of these programs exits with when the machine took the request: zero, which
/// is what `poweroff` run by root answers before the machine goes down.
const SUCCESS: i32 = 0;

/// The file the kernel takes a MAGIC SYSRQ key through: "echo … > /proc/sysrq-trigger"
/// (the kernel's SysRq documentation), which is how a program asks the machine to go down
/// without the init system.
pub const GUEST_SYSRQ_TRIGGER_PATH: &str = "/proc/sysrq-trigger";

/// The SysRq key that powers the machine off: "`o` - Will shut your system off (if configured
/// and supported)."
const SYSRQ_POWER_OFF: char = 'o';

/// The SysRq key that restarts it: "`b` - Will immediately reboot the system without syncing
/// or unmounting your disks."
const SYSRQ_RESTART: char = 'b';

/// The run level a machine is POWERED OFF in, as `init`/`telinit` name it: "runlevel 0 is used
/// to halt the system".
const RUN_LEVEL_POWER_OFF: &str = "0";

/// The run level it is RESTARTED in: "runlevel 6 is used to reboot the system".
const RUN_LEVEL_RESTART: &str = "6";

/// The programs a guest powers its own machine down or restarts with, for a session that runs
/// a program of that guest.
///
/// `services` is the machine's own init record, which is where the request a program leaves is
/// kept until the store applies it ([`GuestServices::request_power`]).
#[must_use]
pub fn power_programs(services: &GuestServices) -> Box<dyn EnvironmentPrograms> {
    Box::new(PowerPrograms {
        services: services.clone(),
    })
}

/// Where a write to the machine's filesystem is read as a MAGIC SYSRQ key, reporting every
/// write on to `inner` as well — the sink the storage of the machine already had, if it had
/// one ([`super::guest_disk_io::storage_write_sink`]).
///
/// One sink per tree, so the two readings of a write — the I/O it is on the root volume, and
/// the SysRq key a write to [`GUEST_SYSRQ_TRIGGER_PATH`] is — are composed here rather than
/// one of them displacing the other.
#[must_use]
pub fn power_write_sink(
    services: &GuestServices,
    inner: Option<Arc<dyn FileWrites>>,
) -> Arc<dyn FileWrites> {
    Arc::new(PowerWrites {
        services: services.clone(),
        inner,
    })
}

/// The power programs of one machine's guest: the init record the request is left on.
#[derive(Debug)]
struct PowerPrograms {
    /// The machine's own init record ([`GuestServices`]).
    services: GuestServices,
}

impl EnvironmentPrograms for PowerPrograms {
    /// The init system's own power programs, under every name a machine invokes them by.
    ///
    /// A program named by its absolute path is the same program, as a shell resolving a name on
    /// `PATH` finds, so the name is read without its directories. An invocation this emulator
    /// carries nothing out of — a shutdown scheduled for a later time, a run level that is no
    /// power state, a verb of the init control program that is no power verb — answers `None`,
    /// which the session reports as a command it could not run rather than as a machine that
    /// went down.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let _ = files;
        let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let requested = requested_by(program_name(name), &words)?;
        self.services.request_power(requested);
        Some(ProgramOutcome {
            status: SUCCESS,
            output: Vec::new(),
        })
    }
}

/// The sink [`power_write_sink`] hands over.
#[derive(Debug)]
struct PowerWrites {
    /// The machine's own init record, which the key a write carries is left on.
    services: GuestServices,
    /// The other reading of the same write, if the tree had one.
    inner: Option<Arc<dyn FileWrites>>,
}

impl FileWrites for PowerWrites {
    /// One write the machine's filesystem took, read for a magic SysRq key and reported on.
    fn wrote(&self, written: &FileWritten<'_>) {
        if written.path == GUEST_SYSRQ_TRIGGER_PATH {
            if let Some(requested) = sysrq_request(written.contents) {
                self.services.request_power(requested);
            }
        }
        if let Some(inner) = &self.inner {
            inner.wrote(written);
        }
    }

    /// A removal carries no key, so it asks the machine for nothing; it is still reported on.
    fn removed(&self, path: &str) {
        if let Some(inner) = &self.inner {
            inner.removed(path);
        }
    }
}

/// The name a command invoked, without the directories a path to it carries: `/sbin/poweroff`
/// is `poweroff`, exactly as a shell resolving `poweroff` on `PATH` finds that program.
fn program_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// What the magic SysRq key `contents` carries asks of the machine, or `None` for bytes that
/// are no power key.
///
/// The kernel takes ONE key, so the first character of what was written is the key and the line
/// terminator a shell's `echo` adds is no part of it.
fn sysrq_request(contents: &[u8]) -> Option<GuestPowerRequest> {
    let text = ::std::str::from_utf8(contents).ok()?;
    match text.trim().chars().next()? {
        SYSRQ_POWER_OFF => Some(GuestPowerRequest::PowerOff),
        SYSRQ_RESTART => Some(GuestPowerRequest::Restart),
        // Every other documented key — a sync, a signal to the processes, a dump of the
        // machine's own state — asks for no power change, so the write leaves no request.
        _ => None,
    }
}

/// What the invocation of `program` with `words` asks of the machine, or `None` for one this
/// emulator carries nothing out of.
///
/// Each program's own default is the one its manual states: `shutdown` and `poweroff` power the
/// machine off, `reboot` restarts it, `halt` stops it running — which is the same request a
/// machine of this emulator takes, there being no state in which an EC2 instance's operating
/// system has stopped and the instance goes on running.
fn requested_by(program: &str, words: &[&str]) -> Option<GuestPowerRequest> {
    match program {
        SHUTDOWN_PROGRAM => shutdown_request(words),
        POWER_OFF_PROGRAM | HALT_PROGRAM => action_named(words, GuestPowerRequest::PowerOff),
        RESTART_PROGRAM => action_named(words, GuestPowerRequest::Restart),
        INIT_PROGRAM | INIT_TELL_PROGRAM => match operand(words)? {
            RUN_LEVEL_POWER_OFF => Some(GuestPowerRequest::PowerOff),
            RUN_LEVEL_RESTART => Some(GuestPowerRequest::Restart),
            // Every other run level leaves the machine running, so it asks for no power
            // change at all — and this emulator carries none of those levels out.
            _ => None,
        },
        INIT_CONTROL_PROGRAM => match operand(words)? {
            INIT_CONTROL_POWER_OFF | INIT_CONTROL_HALT => Some(GuestPowerRequest::PowerOff),
            INIT_CONTROL_RESTART => Some(GuestPowerRequest::Restart),
            // Every other verb of the init control program is about a UNIT of the machine,
            // which is the init record's own ([`super::guest_services`]) and not this
            // module's.
            _ => None,
        },
        _ => None,
    }
}

/// What a `shutdown` invocation asks of the machine, or `None` for one this emulator carries
/// nothing out of.
///
/// The ACTION is the option the invocation carries — `-H`/`--halt`, `-P`/`--poweroff`,
/// `-r`/`--reboot`, and `-h`, which "equivalent to --poweroff" — and powering the machine off
/// where it carries none, which is `shutdown`'s own default. `-c` cancels a shutdown and `-k`
/// "only send[s] warnings", so neither takes the machine down.
///
/// The TIME has to be NOW: a shutdown scheduled for a later time is one the machine carries out
/// then, and this emulator holds no such appointment — so `now` and `+0` are carried out and
/// every other time is a form it performs nothing of, rather than a machine going down at an
/// instant nobody asked for. An invocation carrying NO time is one of those: "if the time
/// argument is omitted, `+1` is implied", which is a minute away and not now.
///
/// The time is the FIRST operand that is no option; every operand after it is the WALL message
/// ("an optional wall message to all users"), which changes only what the machine's users are
/// told, so `shutdown -h now "going down"` is the same immediate power-off as `shutdown -h now`.
fn shutdown_request(words: &[&str]) -> Option<GuestPowerRequest> {
    let mut action = GuestPowerRequest::PowerOff;
    for word in words {
        match *word {
            "-H" | "--halt" | "-h" | "-P" | "--poweroff" | "-p" => {
                action = GuestPowerRequest::PowerOff;
            }
            "-r" | "--reboot" | "-R" => action = GuestPowerRequest::Restart,
            // A cancelled shutdown, and one that only warns, take the machine nowhere.
            "-c" | "--cancel" | "-k" => return None,
            // The options that change only what the machine's users are TOLD leave the
            // action alone.
            "--no-wall" | "-f" | "-F" | "--force" => {}
            word if word.starts_with('-') => return None,
            // The operands are done being options: the first of them is the TIME and the rest
            // are the wall message, so the action is carried out exactly when that time is now.
            _ => break,
        }
    }
    let time = operand(words)?;
    IMMEDIATE_TIMES.contains(&time).then_some(action)
}

/// What an invocation of `poweroff`, `halt` or `reboot` asks of the machine: its own default
/// `fallback`, unless an option names one of the other two — each of those programs takes
/// `--poweroff`, `--halt` and `--reboot` and does what the named one does.
///
/// An option none of them has is a form this emulator performs nothing of, so the machine goes
/// nowhere for it.
fn action_named(words: &[&str], fallback: GuestPowerRequest) -> Option<GuestPowerRequest> {
    let mut action = fallback;
    for word in words {
        match *word {
            "-p" | "--poweroff" | "-H" | "--halt" => action = GuestPowerRequest::PowerOff,
            "--reboot" => action = GuestPowerRequest::Restart,
            // The options that change only HOW the machine goes down — whether the shutdown
            // is recorded, whether the filesystems are flushed first, whether the init system
            // is asked — leave WHERE it goes alone.
            "-f" | "--force" | "-n" | "--no-sync" | "-w" | "--wtmp-only" | "-d"
            | "--no-wtmp" | "-i" | "--no-wall" => {}
            word if word.starts_with('-') => return None,
            // These programs take no operand of their own.
            _ => return None,
        }
    }
    Some(action)
}

/// The first word of an invocation that is no option, which is the operand these programs take
/// — a run level, or a verb of the init control program.
fn operand<'words>(words: &[&'words str]) -> Option<&'words str> {
    words.iter().copied().find(|word| !word.starts_with('-'))
}

/// The times a `shutdown` is carried out AT ONCE: "the special value `now` is equivalent to
/// `+0`".
const IMMEDIATE_TIMES: [&str; 2] = ["now", "+0"];

/// The program that takes the machine down after telling whoever is logged in: `shutdown`.
const SHUTDOWN_PROGRAM: &str = "shutdown";

/// The program that powers it off.
const POWER_OFF_PROGRAM: &str = "poweroff";

/// The program that stops it running.
const HALT_PROGRAM: &str = "halt";

/// The program that restarts it.
const RESTART_PROGRAM: &str = "reboot";

/// The init system's own programs, which take a RUN LEVEL to go to.
const INIT_PROGRAM: &str = "init";
const INIT_TELL_PROGRAM: &str = "telinit";

/// The init system's CONTROL program, whose power verbs are the three below — the same program
/// whose UNIT verbs the machine's init record answers ([`super::guest_services`]).
const INIT_CONTROL_PROGRAM: &str = "systemctl";
const INIT_CONTROL_POWER_OFF: &str = "poweroff";
const INIT_CONTROL_HALT: &str = "halt";
const INIT_CONTROL_RESTART: &str = "reboot";

impl super::ComAmazonawsEc2Amazonec2State {
    /// Carry out the power request a program of the guest of the instance `instance_id` names
    /// left, as of `at` — and do nothing at all for an instance whose guest asked for none.
    ///
    /// The ONE place a guest-initiated shutdown reaches the instance, called by each path that
    /// keeps what a session of that guest left
    /// ([`super::ComAmazonawsEc2Amazonec2State::commit_instance_guest_run`] for a delivered
    /// script, [`super::ComAmazonawsEc2Amazonec2State::record_instance_boot`] for the boot's
    /// own user-data program), so the machine goes to the same place whichever of its programs
    /// asked:
    ///
    /// * a machine asked to POWER OFF follows the instance's own
    ///   `InstanceInitiatedShutdownBehavior`: "indicates whether an instance stops or
    ///   terminates when you initiate shutdown from the instance"
    ///   (`InstanceAttribute$InstanceInitiatedShutdownBehavior`, whose catalog is
    ///   [`crate::ops::types::SHUTDOWN_BEHAVIOR_VALUES`]) — `terminate` takes it to
    ///   `terminated` and `stop`, the default, leaves it `stopped` and startable again. Either
    ///   move is recorded the way the API's own is: the transient state now and the terminal
    ///   one one [`super::TRANSITION_DELAY`] later, so a caller reading straight after the halt
    ///   still sees the instance going down. The `StateReason` is the class this shutdown was
    ///   ([`super::INSTANCE_STATE_REASON_INSTANCE_INITIATED_SHUTDOWN`]), which is what tells it
    ///   from one an API call asked for — while `StateTransitionReason` stays the one wording
    ///   the model documents for a state change of this surface ("User initiated [date]",
    ///   `smithy_query(query="doc",shape="DescribeInstancesRequest",member="Filters")`, which
    ///   names no other form), the user here having initiated it from inside the machine;
    /// * a machine asked to RESTART reboots: the operating system comes up again and the
    ///   instance stays where it is, which is the write `RebootInstances` performs
    ///   ([`super::ComAmazonawsEc2Amazonec2State::queue_instance_reboot`]).
    ///
    /// Each move goes through the crate's one writer of it
    /// ([`super::ComAmazonawsEc2Amazonec2State::begin_instance_termination_for`],
    /// [`super::ComAmazonawsEc2Amazonec2State::begin_instance_stop_for`]), so a shutdown the
    /// guest started and one an API call asked for leave records differing in nothing but that
    /// reason.
    ///
    /// What this does NOT do is publish the state-change notifications `StopInstances` and
    /// `TerminateInstances` publish: those are sent through the request context of the call
    /// that made the move, and the paths this writer is called from have none — the clock
    /// materialising a boot, and a command committed for a guest. The move itself is recorded in
    /// the store, so every read of the instance reports it.
    ///
    /// The request is TAKEN as it is applied, so one halt moves one instance once however many
    /// times this is called, and a machine whose instance is already going down takes neither
    /// move: an instance that is not `running` has no operating system left to shut down.
    pub(super) fn apply_guest_power_request(&mut self, instance_id: &str, at: SystemTime) {
        let Some(instance) = self.instances.get_mut(instance_id) else {
            return;
        };
        let Some(requested) = instance.guest_runtime.power_request.take() else {
            return;
        };
        // The machine's own program runs while the instance is `running`, so a request from one
        // that is anywhere else belongs to a machine that has already gone: nothing is owed for
        // it. The request has already been TAKEN above, so such a request is dropped rather
        // than kept for later — which is what an instance that has left `running` wants: its
        // operating system is down, and the move the halt asked for has either been made by
        // whatever took it down or is no longer one it can make.
        if instance.state != super::InstanceStateName::Running {
            return;
        }
        let terminates = instance.detail.instance_initiated_shutdown_behavior
            == SHUTDOWN_BEHAVIOR_TERMINATE;
        match requested {
            GuestPowerRequest::Restart => {
                self.queue_instance_reboot(instance_id, at);
            }
            GuestPowerRequest::PowerOff if terminates => {
                self.begin_instance_termination_for(
                    instance_id,
                    at,
                    super::INSTANCE_STATE_REASON_INSTANCE_INITIATED_SHUTDOWN,
                    super::INSTANCE_STATE_REASON_MESSAGE_INSTANCE_INITIATED_SHUTDOWN,
                );
            }
            GuestPowerRequest::PowerOff => {
                self.begin_instance_stop_for(
                    instance_id,
                    at,
                    super::INSTANCE_STATE_REASON_INSTANCE_INITIATED_SHUTDOWN,
                    super::INSTANCE_STATE_REASON_MESSAGE_INSTANCE_INITIATED_SHUTDOWN,
                );
            }
        }
    }
}

/// The `InstanceInitiatedShutdownBehavior` that TERMINATES the instance: the `terminate` member
/// of the catalog that member takes (`crate::ops::types::SHUTDOWN_BEHAVIOR_VALUES`, whose other
/// member is the `stop` this emulator defaults to, [`super::DEFAULT_SHUTDOWN_BEHAVIOR`]).
const SHUTDOWN_BEHAVIOR_TERMINATE: &str = "terminate";

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree that holds nothing: these programs reach no file, so what they ask of the machine
    /// cannot depend on one.
    #[derive(Debug)]
    struct NoFiles;

    impl ProgramFiles for NoFiles {
        fn read(&self, _path: &str) -> Option<String> {
            None
        }

        fn write(&mut self, _path: &str, _contents: &str) -> bool {
            false
        }

        fn remove(&mut self, _path: &str) -> bool {
            false
        }
    }

    /// RULE: a program of the guest that takes the machine down leaves exactly the request its
    /// own manual states, under every name and path it is invoked by; a form this emulator
    /// carries nothing out of leaves none.
    #[test]
    fn the_power_programs_leave_the_request_their_invocation_names() {
        // (case, the name a script invoked, the words it carried, what the machine was asked)
        let rows: [(&str, &str, &[&str], Option<GuestPowerRequest>); 20] = [
            (
                "poweroff by name",
                "poweroff",
                &[],
                Some(GuestPowerRequest::PowerOff),
            ),
            (
                "poweroff by path",
                "/sbin/poweroff",
                &[],
                Some(GuestPowerRequest::PowerOff),
            ),
            ("halt", "halt", &[], Some(GuestPowerRequest::PowerOff)),
            (
                "halt, powering off",
                "halt",
                &["-p"],
                Some(GuestPowerRequest::PowerOff),
            ),
            ("reboot", "reboot", &[], Some(GuestPowerRequest::Restart)),
            (
                "reboot asked to power off instead",
                "reboot",
                &["--poweroff"],
                Some(GuestPowerRequest::PowerOff),
            ),
            (
                "shutdown with no option at all",
                "shutdown",
                &["now"],
                Some(GuestPowerRequest::PowerOff),
            ),
            (
                "shutdown -h now",
                "shutdown",
                &["-h", "now"],
                Some(GuestPowerRequest::PowerOff),
            ),
            (
                "shutdown -P +0",
                "shutdown",
                &["-P", "+0"],
                Some(GuestPowerRequest::PowerOff),
            ),
            (
                "shutdown -r now",
                "shutdown",
                &["-r", "now"],
                Some(GuestPowerRequest::Restart),
            ),
            ("a cancelled shutdown", "shutdown", &["-c"], None),
            ("a shutdown that only warns", "shutdown", &["-k", "now"], None),
            ("a shutdown for a later time", "shutdown", &["-h", "+5"], None),
            (
                "a shutdown with a wall message after the time",
                "shutdown",
                &["-h", "now", "going down for maintenance"],
                Some(GuestPowerRequest::PowerOff),
            ),
            ("a shutdown with no time at all", "shutdown", &["-h"], None),
            (
                "the init system's own power verb",
                "systemctl",
                &["poweroff"],
                Some(GuestPowerRequest::PowerOff),
            ),
            (
                "the init system's restart verb",
                "systemctl",
                &["reboot"],
                Some(GuestPowerRequest::Restart),
            ),
            ("a unit verb, which is not this module's", "systemctl", &["start", "sshd"], None),
            (
                "the run level that halts the machine",
                "init",
                &["0"],
                Some(GuestPowerRequest::PowerOff),
            ),
            ("a run level that leaves it running", "telinit", &["3"], None),
        ];
        for (case, name, words, asked) in rows {
            let services = GuestServices::default();
            let programs = power_programs(&services);
            let arguments: Vec<String> = words.iter().map(|word| (*word).to_string()).collect();
            let answered = programs.run(name, &arguments, &mut NoFiles);
            assert_eq!(
                answered.is_some(),
                asked.is_some(),
                "case {case:?}: expected performed == {}, got {answered:?}",
                asked.is_some()
            );
            if let Some(outcome) = answered {
                assert_eq!(
                    outcome.status, SUCCESS,
                    "case {case:?}: a request the machine took is a program that succeeded, got \
                     {outcome:?}"
                );
            }
            let left = services.taken().power_request;
            assert_eq!(
                left, asked,
                "case {case:?}: expected the request {asked:?}, got {left:?}"
            );
        }
    }

    /// RULE: a magic SysRq key written to the kernel's own trigger asks the machine for exactly
    /// what the kernel documents for that key, and a write of anything else asks it for nothing
    /// — while every write is still reported to the sink the tree already had.
    #[test]
    fn a_magic_sysrq_key_asks_the_machine_for_what_the_kernel_documents() {
        // (case, the path written, the bytes written, what the machine was asked)
        let rows: [(&str, &str, &str, Option<GuestPowerRequest>); 6] = [
            (
                "the key that powers it off",
                GUEST_SYSRQ_TRIGGER_PATH,
                "o\n",
                Some(GuestPowerRequest::PowerOff),
            ),
            (
                "the key that restarts it",
                GUEST_SYSRQ_TRIGGER_PATH,
                "b\n",
                Some(GuestPowerRequest::Restart),
            ),
            (
                "a key that is no power key",
                GUEST_SYSRQ_TRIGGER_PATH,
                "s\n",
                None,
            ),
            ("no key at all", GUEST_SYSRQ_TRIGGER_PATH, "\n", None),
            (
                "the same key written to another file",
                "/tmp/sysrq-trigger",
                "o\n",
                None,
            ),
            ("a file of the machine's own storage", "/tmp/payload", "o", None),
        ];
        for (case, path, contents, asked) in rows {
            let services = GuestServices::default();
            let seen = Arc::new(CountedWrites::default());
            let sink = power_write_sink(&services, Some(seen.clone()));
            sink.wrote(&FileWritten {
                path,
                contents: contents.as_bytes(),
                owner: None,
                mode: None,
                written_at: ::std::time::SystemTime::now(),
            });
            let left = services.taken().power_request;
            assert_eq!(
                left, asked,
                "case {case:?}: expected the request {asked:?}, got {left:?}"
            );
            let reported = seen.writes.lock().unwrap_or_else(|held| held.into_inner()).len();
            assert_eq!(
                reported, 1,
                "case {case:?}: expected the write to reach the sink the tree already had, got \
                 {reported} write(s)"
            );
        }
    }

    /// A sink that only counts what it was told, so the composition above can be asserted on.
    #[derive(Debug, Default)]
    struct CountedWrites {
        writes: ::std::sync::Mutex<Vec<String>>,
    }

    impl FileWrites for CountedWrites {
        fn wrote(&self, written: &FileWritten<'_>) {
            self.writes
                .lock()
                .unwrap_or_else(|held| held.into_inner())
                .push(written.path.to_string());
        }

        fn removed(&self, _path: &str) {}
    }
}
