// SPDX-License-Identifier: CC0-1.0

//! The in-memory TREE a bounded shell session reads and writes, for the emulated services
//! whose caller-supplied program is a program of a GUEST.
//!
//! # Why a session needs one
//!
//! A program that runs on a machine writes to that machine: a boot script keeps a counter
//! on the root volume, writes a line to the console device and reads an identity the kernel
//! publishes. A session with nowhere to read or write cannot perform one of those lines at
//! all, so the service that holds the machine (an EC2 instance and its volumes) hands the
//! session this tree, which is the WHOLE of what its commands can reach. There is no host
//! path behind it: every entry is one this process holds in memory, every one of them was
//! put here by the service that owns the machine, and nothing here opens, resolves or lists
//! a path of the host.
//!
//! # What it holds
//!
//! * FILES the program may read and write, which is what the machine's own storage is —
//!   the caller takes them back out ([`ShellVolume::stored_files`]) and keeps them beside
//!   the machine, so what one run wrote the next run reads;
//! * SEALED files, which the service seeded and a program may only READ: the values a
//!   kernel or an agent publishes to a guest rather than values the guest chose;
//! * SEALED DIRECTORIES ([`ShellVolume::seal_directory`]), which are the same statement about
//!   a whole subtree: a filesystem mounted READ-ONLY, where nothing under the root may be
//!   written, created or removed however deep it lies;
//! * DEVICES, which a program may only WRITE: a sink that keeps the lines written to it
//!   ([`ShellVolume::device_lines`], which is how a console gets what a boot script wrote)
//!   or one that discards them, the way `/dev/null` does;
//! * the CHARACTER DEVICES every machine publishes, which a program READS and which answer
//!   the bytes they YIELD rather than anything the tree keeps at their path — its random
//!   source ([`RANDOM_DEVICES`], drawn from [`RANDOM_ALPHABET`]) and [`ZERO_DEVICE`] — to
//!   whichever utility is doing the reading, bounded by [`MAX_DEVICE_READ_BYTES`] for a read
//!   that names no count;
//! * DIRECTORIES, so a write to a path whose directory the machine does not have fails the
//!   way it fails on a machine rather than silently inventing the tree.
//!
//! # What a listing of it reports
//!
//! A program asks what the tree HOLDS as well as what is in a file: a long listing names
//! what each entry is, how many bytes it holds and when it was last written
//! ([`ShellVolume::facts`]), and a listing of a directory names the entries directly under
//! it ([`ShellVolume::entry_names`]). Those are facts of the tree itself — the entry's own
//! kind, the bytes it holds and the instant a write of it happened — so they are kept here
//! beside the contents rather than computed by whoever reports them; how a caller WORDS a
//! listing is the caller's, because the form belongs to the utility it stands for.
//!
//! # What is MOUNTED into it
//!
//! Not everything a program reaches through this tree is the machine's own storage: a
//! filesystem of ANOTHER component — a network filesystem whose files are held beside the
//! resource that owns them — is MOUNTED at a directory of this tree
//! ([`ShellVolume::mount`]), and from then on every path under that directory is a path of
//! that filesystem instead. The mounted tree is SHARED, not copied: what a program on one
//! machine writes under the mount point, a program on another machine that mounted the same
//! filesystem reads under its own, which is the whole of what mounting one is for. Taking it
//! away again ([`ShellVolume::unmount`]) leaves the directory it was mounted over exactly as
//! it was, and leaves the filesystem's own files with whoever holds them: they were never
//! this machine's storage, so they are not among the files the caller keeps beside the
//! machine ([`ShellVolume::stored_files`]).
//!
//! What a mount REPORTS about itself — the filesystem type a listing of the mounts names, the
//! type a statfs of a path on it names, what was mounted and with which options
//! ([`MountFacts`]) — is the mounting component's to state, and is kept beside the mount so
//! the programs that ask about it (a guest's `findmnt`, its `stat -f`) answer out of the one
//! mount table rather than out of a second notion of what is mounted where.
//!
//! # What the guest SENDS rather than stores
//!
//! One family of paths a program writes is not storage at all: a shell opens a socket for a
//! redirection to `/dev/udp/<host>/<port>` ([`DATAGRAM_PATH_PREFIX`]), which is how a program
//! inside a machine hands a datagram to something listening in it without a transfer program.
//! A tree given a SINK for those addresses ([`ShellVolume::with_datagram_sink`]) hands such a
//! write to it — the machine's own network stack, held by whoever owns the machine — instead of
//! keeping a file at that path, and the sink decides what, if anything, receives it. A tree
//! given none keeps the write as what it is to this tree: a path like any other.
//!
//! The other family is the CONNECTION one: a shell opens a stream socket for a redirection to
//! `/dev/tcp/<host>/<port>` ([`STREAM_PATH_PREFIX`]), which is how a program inside a machine
//! asks whether something at an address accepts a connection at all — the form every
//! `>/dev/tcp/<host>/<port>` reachability probe is written in. A tree given a sink for those
//! addresses ([`ShellVolume::with_stream_sink`]) asks it whether the connection is made:
//! redirecting to such a path succeeds exactly when it is, which is what the probe branches on,
//! and the path holds no file either way.
//!
//! # What a write to the tree is REPORTED to
//!
//! A filesystem whose whole premise is that a file written into it becomes something else —
//! an object of a bucket behind it — has to learn about the write as it happens. A tree given
//! a sink for its writes ([`ShellVolume::with_file_write_sink`]) reports every write and every
//! removal of one of its OWN files to it ([`FileWrites`]), after the tree has taken it, so the
//! component that holds the filesystem records what the program wrote without a second notion
//! of what the tree holds. A tree given none reports nothing, which is every tree that is only
//! storage.
//!
//! # Bounds
//!
//! Every write is bounded by [`VolumeLimits`], held here rather than in the program's
//! reach: how many files the tree holds and how many bytes they come to, how long one path
//! may be, and how many lines and bytes one device keeps. Beside those, the holder of a
//! filesystem may state how deeply its directories NEST below a path of it
//! ([`ShellVolume::bound_nesting_under`]), which is the capacity a filesystem reaches by
//! nesting rather than by bytes. A create refused because a bound is reached is refused for
//! want of ROOM ([`ShellVolume::has_no_room_for_directory`]), which is not the same answer as
//! a path that is not there. A write past a bound does not
//! happen and is reported as the failure it is, so a caller-supplied program cannot grow
//! this process without a stated ceiling. A write that lands in a MOUNTED filesystem is
//! bounded by that filesystem's own limits, held by whoever holds its files.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

/// The most BYTES one component of a path may carry — the `NAME_MAX` every filesystem these
/// trees stand for publishes.
///
/// A FILESYSTEM fact rather than a bound of this emulator's: a name is counted in bytes, not in
/// characters, so a name of 128 two-byte characters is past it while one of 255 ASCII characters
/// is not, and an operation naming a longer component does not happen at all — the
/// `ENAMETOOLONG` a kernel answers ([`super::posix_shell_files::FileRefusal::NameTooLong`]).
/// The limit is per COMPONENT: a path may be far longer than this, which is what
/// [`VolumeLimits::path_bytes`] bounds.
pub const MAX_NAME_BYTES: usize = 255;

/// The most BYTES a whole PATH may carry — the `PATH_MAX` of the filesystems these trees stand
/// for.
///
/// The other half of what `ENAMETOOLONG` is answered for: "the length of a pathname exceeds
/// `PATH_MAX`, or a pathname component is longer than `NAME_MAX`" (POSIX, `errno`). A path past
/// it is one no filesystem resolves, so no operation on it happens at all — which is also what
/// bounds the ancestors a `mkdir -p` of a caller-written path walks.
pub const MAX_PATH_BYTES: usize = 4096;

/// Whether every component of `path` is inside [`MAX_NAME_BYTES`].
///
/// One reading for every caller — the trees below and the sessions that work over them — so a
/// name one of them accepts is not a name another refuses.
#[must_use]
pub fn name_within_the_limit(path: &str) -> bool {
    path.split('/')
        .all(|component| component.len() <= MAX_NAME_BYTES)
}

/// Whether `path` is one a filesystem resolves at all: its own length inside
/// [`MAX_PATH_BYTES`] and every component of it inside [`MAX_NAME_BYTES`].
#[must_use]
pub fn path_within_the_limits(path: &str) -> bool {
    path.len() <= MAX_PATH_BYTES && name_within_the_limit(path)
}

/// How much one volume may hold. Every field is the EMULATOR's number: the programs are
/// caller-supplied text, so what one of them can store is bounded here.
#[derive(Debug, Clone, Copy)]
pub struct VolumeLimits {
    /// How many files the tree holds at once, sealed ones included.
    pub files: usize,
    /// How many bytes those files' paths and contents come to at once.
    pub bytes: usize,
    /// The longest path this tree accepts.
    pub path_bytes: usize,
    /// How many directories the tree holds at once.
    pub directories: usize,
    /// How many lines ONE device keeps. Past it a write is refused rather than kept.
    pub device_lines: usize,
    /// How many bytes ONE line written to a device may carry. A longer line is truncated on
    /// a character boundary, so what the program wrote is still reported.
    pub device_line_bytes: usize,
}

impl Default for VolumeLimits {
    /// Bounds far above any boot script a guest carries and far below what would cost this
    /// process anything noticeable.
    fn default() -> Self {
        Self {
            files: 256,
            bytes: 256 * 1024,
            path_bytes: 1024,
            directories: 256,
            device_lines: 512,
            device_line_bytes: 4 * 1024,
        }
    }
}

/// The prefix of the paths a shell opens a UDP socket for rather than a file: a redirection to
/// `/dev/udp/<host>/<port>` sends what it writes to that address, which is how a program in a
/// machine hands a datagram to something listening in it with no transfer program at all.
pub const DATAGRAM_PATH_PREFIX: &str = "/dev/udp/";

/// The address the resolved `path` names, for a path under [`DATAGRAM_PATH_PREFIX`] that names
/// a host and a port — and `None` for every other path, including one under that prefix whose
/// last segment is no port number at all, and one naming a destination the machine's own
/// network carries nothing to ([`carried_destination`]).
#[must_use]
pub fn datagram_address(path: &str) -> Option<(String, u16)> {
    let (host, port) = path.strip_prefix(DATAGRAM_PATH_PREFIX)?.split_once('/')?;
    if host.is_empty() || port.contains('/') {
        return None;
    }
    carried_destination(host, port.parse().ok()?)
}

/// The prefix of the paths a shell opens a STREAM socket for rather than a file: a redirection
/// to `/dev/tcp/<host>/<port>` opens a connection to that address, which is how a program in a
/// machine asks whether something there accepts one.
pub const STREAM_PATH_PREFIX: &str = "/dev/tcp/";

/// How many bytes ONE write to a datagram address hands the stack behind it.
///
/// The emulator's own bound, not a limit of the protocol: what a program of a machine writes is
/// caller-supplied text, so how much of it one write can hand another component is bounded here.
/// Far above the one line every documented "send a value from inside the instance" invocation
/// carries, and below the largest payload a single datagram is ever written with.
const MAX_DATAGRAM_BYTES: usize = 64 * 1024;

/// The address the resolved `path` names, for a path under [`STREAM_PATH_PREFIX`] that names a
/// host and a port — and `None` for every other path, including one under that prefix whose
/// last segment is no port number at all, and one naming a destination the machine's own
/// network carries nothing to ([`carried_destination`]).
#[must_use]
pub fn stream_address(path: &str) -> Option<(String, u16)> {
    let (host, port) = path.strip_prefix(STREAM_PATH_PREFIX)?.split_once('/')?;
    if host.is_empty() || port.contains('/') {
        return None;
    }
    carried_destination(host, port.parse().ok()?)
}

/// The destination `host` and `port` name, for the destinations a machine's own network carries
/// anything to at all — and `None` for every other, which leaves the redirection naming them a
/// FILE of this tree rather than an address.
///
/// The bound is this module's, stated here rather than left to whichever stack a tree was given:
/// what a program of a machine writes is text the caller supplied, so the destinations a path of
/// it can name have to be decided where the path is read. Denied here, before any stack is
/// asked:
///
/// * the LINK-LOCAL blocks (`169.254.0.0/16` and `fe80::/10`), which is where the address a
///   machine reads its own identity and its role's credentials at lies — reached inside a guest
///   through the metadata client its own programs are given, never as a socket a redirection
///   opens;
/// * every address that names no single host to carry anything to: the unspecified address, the
///   broadcast address, a multicast group, and the blocks reserved for documentation and
///   benchmarking;
/// * a port of ZERO, which names no service at all.
///
/// What is left is the machine's own loopback and the addresses of the account's own network,
/// which is the whole of what the stack behind these paths carries: that stack is the emulator's
/// own in-process network ([`StreamSink`], [`DatagramSink`] — "nothing here opens a socket,
/// resolves a name or reaches the host"), it answers out of the account's own interfaces, and
/// no socket of this host is opened for any destination, permitted or not.
///
/// A host is therefore either a NAME of the account's own network, which the stack resolves out
/// of its own interfaces, or an ADDRESS, which is held to the rule above. A host written as
/// digits alone — in any of the forms an address can be written in that are not the dotted-quad
/// or colon-hexadecimal ones ([`::std::net::IpAddr`] reads), such as a bare 32-bit number or
/// octal octets — is an ADDRESS this rule cannot read rather than a name: a host name "cannot
/// consist of all numeric values" (RFC 1123 §2.1), so it is denied too, and the denials above
/// cannot be reached by writing the same address another way.
#[must_use]
pub fn carried_destination(host: &str, port: u16) -> Option<(String, u16)> {
    if port == 0 {
        return None;
    }
    let named = host.trim().trim_start_matches('[').trim_end_matches(']');
    if named.is_empty() {
        return None;
    }
    match named.parse::<::std::net::IpAddr>() {
        Ok(address) => {
            if !carries_to(address) {
                return None;
            }
        }
        // Not an address this rule can read: a NAME carries alphabetic characters, and a host
        // that carries none is an address written in a form this rule does not read.
        Err(_) => {
            if !named.chars().any(|character| character.is_ascii_alphabetic()) {
                return None;
            }
        }
    }
    Some((host.to_string(), port))
}

/// Whether the account's own network carries anything to `address` ([`carried_destination`]).
fn carries_to(address: ::std::net::IpAddr) -> bool {
    match address {
        ::std::net::IpAddr::V4(address) => {
            !address.is_link_local()
                && !address.is_unspecified()
                && !address.is_broadcast()
                && !address.is_multicast()
                && !address.is_documentation()
                // The benchmarking block (198.18.0.0/15), which names no host either.
                && !matches!(address.octets(), [198, 18..=19, _, _])
        }
        ::std::net::IpAddr::V6(address) => {
            // `fe80::/10`, the whole link-local block and not just its first segment.
            let link_local = address.segments().first().is_some_and(
                |first| first & 0xffc0 == 0xfe80,
            );
            !link_local && !address.is_unspecified() && !address.is_multicast()
        }
    }
}

/// Whether a CONNECTION a program of this machine opens is made: the machine's own network
/// stack, held by whoever owns the machine.
///
/// A tree is given one so that a redirection to `/dev/tcp/<host>/<port>` is a connection rather
/// than a file ([`STREAM_PATH_PREFIX`]). The implementation answers out of state its own holder
/// keeps — which address of the account is there, what the filters between the two admit, and
/// what is listening at the port — and nothing here opens a socket, resolves a name or reaches
/// the host: a connection this process decides travels inside it.
///
/// That is the CONTRACT, not an observation: an implementation MUST answer out of the
/// emulator's own records, and MUST NOT open a socket of this host, ask this host's resolver or
/// reach any destination outside this process. A caller that needs a real connection does not
/// belong here.
pub trait StreamSink: ::std::fmt::Debug + Send + Sync {
    /// Whether a connection to `port` at `host` is made, which is what the redirection opening
    /// it succeeds or fails by.
    fn connect(&self, host: &str, port: u16) -> bool;
}

/// Where a datagram a program of this machine SENDS goes: the machine's own network stack,
/// held by whoever owns the machine.
///
/// A tree is given one so that a write to `/dev/udp/<host>/<port>` is a send rather than a file
/// ([`DATAGRAM_PATH_PREFIX`]). The implementation answers out of state its own holder keeps —
/// which of the machine's own programs is listening on that port — and nothing here opens a
/// socket, resolves a name or reaches the host: a datagram this process delivers travels inside
/// it, and one nothing is listening for is dropped, which is what a datagram sent to a port
/// nothing listens on does.
///
/// That is the CONTRACT, not an observation: an implementation MUST deliver out of the
/// emulator's own records, and MUST NOT open a socket of this host, ask this host's resolver or
/// send anything outside this process.
pub trait DatagramSink: ::std::fmt::Debug + Send + Sync {
    /// Take the datagram `payload` addressed to `port` at `host`, answering whether the SEND
    /// happened — `false` being what the command performing it reports as its own failure.
    ///
    /// A send to a port nothing listens on still happened: the datagram was handed to the
    /// stack, which is why delivery is not what this answers.
    fn send(&self, host: &str, port: u16, payload: &str) -> bool;
}

/// ONE write a program made to a tree, as the component that HOLDS that tree is told about
/// it ([`FileWrites`]).
///
/// Everything a filesystem records about a file it just took: the path inside itself, the
/// bytes that path holds NOW (an append reports the whole file, not the part appended), who
/// the entry belongs to and the permissions it carries for an entry a caller stated them for
/// ([`ShellVolume::set_owner`], [`ShellVolume::set_mode`]), and the instant the write
/// happened — which is the instant the tree recorded for the entry, not one computed
/// afterwards.
#[derive(Debug, Clone, Copy)]
pub struct FileWritten<'a> {
    /// The path inside the tree that was written, resolved.
    pub path: &'a str,
    /// What that path holds now.
    pub contents: &'a [u8],
    /// Who the entry belongs to, as `(uid, gid)`, for an entry a caller stated an owner for.
    pub owner: Option<(i64, i64)>,
    /// The permission bits the entry carries, for an entry a caller stated them for.
    pub mode: Option<u32>,
    /// When the write happened.
    pub written_at: SystemTime,
}

/// Where a write that lands in a tree is REPORTED: the component that holds the filesystem,
/// for a filesystem whose premise is that a write into it is also something else.
///
/// A tree is given one ([`ShellVolume::with_file_write_sink`]) so that the component holding
/// it learns of a write as the program makes it, rather than by re-reading the tree later and
/// guessing what changed. The implementation records the write wherever that component's own
/// state belongs; nothing here opens a socket, starts a process or reaches a host path, and
/// what it answers is nothing at all — the tree has already taken the write, and a sink that
/// could refuse one would make the file's contents and what was recorded for it disagree.
///
/// It is told about the WRITES and REMOVALS of the tree's OWN files, and about nothing else: a
/// path that lies in a filesystem MOUNTED into this tree is that filesystem's, and is reported
/// to ITS sink; a later change of an entry's owner or permissions alone
/// ([`ShellVolume::set_owner`], [`ShellVolume::set_mode`]) is not a write of the file and is
/// not reported.
pub trait FileWrites: ::std::fmt::Debug + Send + Sync {
    /// Take the write `written`, which the tree has already made.
    fn wrote(&self, written: &FileWritten<'_>);

    /// Take the removal of the file at `path`, which the tree has already made.
    fn removed(&self, path: &str);
}

/// Where the BYTES one of the machine's BLOCK DEVICES come from: the component that holds the
/// storage behind that device.
///
/// A tree is given one ([`ShellVolume::with_block_device_bytes`]) because a block device of a
/// machine is not a file of its filesystem: what it holds lives wherever the component owning the
/// storage keeps it — an attached volume's own bytes — and a program of the guest reads the device
/// with whatever utility it likes (`cat`, `head`, a digest, a copy), not only with the one that
/// knows about that component. Without this, every utility but that one reads such a device as an
/// empty file, which is a device presenting none of the bytes something just wrote to it.
///
/// What the implementation answers is read out of its own state and bounded by it — a device can
/// be far larger than anything this process would materialise — and nothing here opens a device,
/// starts a process or reaches a host path.
pub trait BlockDeviceBytes: ::std::fmt::Debug + Send + Sync {
    /// The bytes the block device at the resolved `path` holds, as a read of the device from its
    /// start answers them — `None` for a path that is no block device of this machine, which is
    /// then whatever else the tree holds there.
    fn device_bytes(&self, path: &str) -> Option<Vec<u8>>;
}

/// What one DEVICE of the tree does with the lines written to it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Device {
    /// Keep them, up to the volume's bounds — a console, whose whole purpose is that
    /// something reads back what was written to it.
    Keep(Vec<String>),
    /// Discard them, which is the whole of what the null device does.
    Discard,
}

/// What one entry of a tree IS — which is the first thing a long listing of it reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A regular file: something with contents a program reads and writes.
    File,
    /// A directory: something that holds the names of the entries under it.
    Directory,
    /// A device, which a program writes to rather than keeps bytes in.
    Device,
}

/// One entry of a tree as a long listing reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryFacts {
    /// What the entry is.
    pub kind: EntryKind,
    /// How many bytes it holds: a file's contents, and for a directory the names it holds,
    /// which is what a directory's own bytes are.
    pub size: usize,
    /// When this entry was last written — a write of the entry itself, and for a directory
    /// the creation or removal of something under it, which is what changes a directory.
    pub modified: SystemTime,
}
/// What a MOUNTED filesystem reports about itself, as the programs that ask about the mounts
/// of a machine report it.
///
/// Every field is the MOUNTING component's statement about the filesystem it mounted, kept
/// beside the mount so a guest's `findmnt` and its `stat -f` answer out of the one mount
/// table: the type a mount listing names a filesystem by, the type a statfs of a path on it
/// names (the two differ — a network filesystem mounted as `nfs4` is a `nfs` filesystem to
/// statfs), what was mounted, and the options it was mounted with as the command wrote them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountFacts {
    /// The filesystem TYPE a listing of the mounts reports — `findmnt`'s own `FSTYPE`.
    pub file_system_type: String,
    /// The type a statfs of a path on this filesystem reports — `stat -f`'s own `%T`.
    pub statfs_type: String,
    /// WHAT was mounted, as the mounting command's first operand named it — `findmnt`'s own
    /// `SOURCE`.
    pub source: String,
    /// The options the filesystem was mounted with, as the command wrote them —
    /// `findmnt`'s own `OPTIONS`.
    pub options: String,
}

/// A tree ANOTHER component holds, as a volume mounts it: the files themselves, the path
/// INSIDE them the mount point shows, and what the mount reports about itself.
///
/// The files are shared rather than copied — that is what makes a mount the thing data is
/// handed over through — so two machines that mount the same filesystem reach one tree, and a
/// lock an earlier panic poisoned is taken rather than propagated: a filesystem outlives the
/// program that was writing to it.
#[derive(Debug, Clone)]
pub struct MountedTree {
    /// The one tree the mounted filesystem holds.
    files: Arc<Mutex<ShellVolume>>,
    /// The path inside that tree the mount point shows, resolved — the whole filesystem for
    /// a mount of its root, and a directory of it for a mount rooted deeper.
    root: String,
    /// What the mount reports about itself.
    facts: MountFacts,
}

impl MountedTree {
    /// The mount of `files` rooted at `root` inside them, reporting `facts` — `None` for a
    /// root that is not an absolute path at all.
    #[must_use]
    pub fn new(files: Arc<Mutex<ShellVolume>>, root: &str, facts: MountFacts) -> Option<Self> {
        Some(Self {
            files,
            root: resolved_path(root)?,
            facts,
        })
    }

    /// What this mount reports about itself.
    #[must_use]
    pub fn facts(&self) -> &MountFacts {
        &self.facts
    }

    /// Whether the mounted filesystem is one this tree can mount AT ALL, and holds the
    /// directory this mount is rooted at — what makes it something to mount: a filesystem that
    /// holds nothing there would show an empty tree at the mount point rather than the
    /// directory the mount names, and one that already MOUNTS something itself would make the
    /// mount a chain rather than one filesystem at one directory.
    ///
    /// Asked WITHOUT waiting for the mounted tree's lock ([`Self::unlocked_files`]): a caller
    /// that may already HOLD that lock — the filesystem being mounted is the one being mounted
    /// INTO, or one reached through it — asks this form, because a lock of this kind is not
    /// reentrant and waiting for it would wedge the thread for good. A filesystem something
    /// else is working on at this instant is answered the same way, and the command that asked
    /// for the mount reports the failure as its own. A caller that cannot be holding the lock
    /// asks [`Self::can_be_mounted_waiting`] instead, which waits for it.
    #[must_use]
    pub fn can_be_mounted(&self) -> bool {
        self.can_be_mounted_with(false)
    }

    /// [`Self::can_be_mounted`] for a caller that holds NO lock of this filesystem, so the
    /// question WAITS for it rather than being answered "no" because another client of the
    /// filesystem was reading or writing at that instant — see [`ShellVolume::mount_waiting`],
    /// which is the mount this form belongs to.
    #[must_use]
    pub fn can_be_mounted_waiting(&self) -> bool {
        self.can_be_mounted_with(true)
    }

    /// [`Self::can_be_mounted`] as the two mount forms ask it
    /// ([`ShellVolume::mount`], [`ShellVolume::mount_waiting`]): `waiting` says whether this
    /// filesystem's own lock may be WAITED for, which a caller that cannot be holding it
    /// already asks.
    #[must_use]
    fn can_be_mounted_with(&self, waiting: bool) -> bool {
        let held = if waiting {
            Some(self.files())
        } else {
            self.unlocked_files()
        };
        held.is_some_and(|files| files.mounts.is_empty() && files.is_directory(&self.root))
    }

    /// The mounted tree, with a lock poisoned by an earlier panic taken rather than
    /// propagated.
    ///
    /// LOCK ORDER: the mounting tree is held before the mounted one, never the other way
    /// round, and a mounted tree carries no mounts of its own ([`Self::can_be_mounted`]) — so
    /// delegating one path operation takes exactly these two locks and no third.
    fn files(&self) -> MutexGuard<'_, ShellVolume> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// [`Self::files`] for a caller that must not WAIT for that lock, answering `None` when
    /// something holds it at this instant — which is what makes a mount of a filesystem into
    /// itself a refusal instead of a thread that never returns.
    fn unlocked_files(&self) -> Option<MutexGuard<'_, ShellVolume>> {
        match self.files.try_lock() {
            Ok(files) => Some(files),
            Err(::std::sync::TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(::std::sync::TryLockError::WouldBlock) => None,
        }
    }
}

/// ONE filesystem mounted into a tree, as that tree holds it.
#[derive(Debug, Clone)]
struct Mount {
    /// The directory of the mounting tree the filesystem is mounted at, resolved.
    point: String,
    /// The filesystem mounted there.
    tree: MountedTree,
}

impl Mount {
    /// Whether the resolved `path` lies in this mount — the mount point itself, or anything
    /// under it. Only a SEPARATOR after the mount point puts a path inside it: `/datax` is
    /// not inside the mount at `/data`.
    fn holds(&self, path: &str) -> bool {
        match path.strip_prefix(self.point.as_str()) {
            Some("") => true,
            Some(under) => under.starts_with('/'),
            None => false,
        }
    }

    /// The path INSIDE the mounted filesystem that the resolved `path` names.
    fn source_of(&self, path: &str) -> String {
        let relative = path
            .strip_prefix(self.point.as_str())
            .unwrap_or_default()
            .trim_start_matches('/');
        if relative.is_empty() {
            return self.tree.root.clone();
        }
        if self.tree.root.ends_with('/') {
            return format!("{}{relative}", self.tree.root);
        }
        format!("{}/{relative}", self.tree.root)
    }
}

/// The tree one session's commands read and write. See the module docs.
#[derive(Debug, Clone)]
pub struct ShellVolume {
    /// The files a program may read and write, by absolute path. A file is BYTES: a program
    /// writing text writes its encoding, and one writing bytes that are no text at all writes
    /// exactly those ([`ShellVolume::write_bytes`]).
    files: BTreeMap<String, Vec<u8>>,
    /// Who each entry of [`Self::files`] and [`Self::directories`] BELONGS TO, as
    /// `(uid, gid)`, for the entries a caller stated an owner for
    /// ([`ShellVolume::set_owner`]) — the identity that created it, which is what a listing
    /// of it reports. An entry nobody stated an owner for belongs to whoever the caller
    /// reporting it says its entries belong to.
    owners: BTreeMap<String, (i64, i64)>,
    /// The PERMISSIONS each entry carries, for the entries a caller stated them for
    /// ([`ShellVolume::set_mode`]) — the mode it was created with or last changed to. An
    /// entry nobody stated a mode for carries whatever the caller reporting it says its
    /// entries carry.
    modes: BTreeMap<String, u32>,
    /// The paths of [`Self::files`] entries a program may only READ.
    sealed: BTreeSet<String>,
    /// The roots of the subtrees a program may only READ ([`Self::seal_directory`]): every
    /// path at or under one of them is read-only, whether or not this tree holds anything
    /// there yet.
    sealed_roots: BTreeSet<String>,
    /// The directories the tree has, by absolute path, always including the root.
    directories: BTreeSet<String>,
    /// How many levels of directories the filesystem at each of these paths holds BELOW that
    /// path, for the paths whose holder stated a bound ([`ShellVolume::bound_nesting_under`]):
    /// what a filesystem whose capacity is reached by NESTING rather than by bytes holds.
    nesting_bounds: BTreeMap<String, usize>,
    /// The devices the tree has, by absolute path.
    devices: BTreeMap<String, Device>,
    /// When each entry of the tree was last written, by absolute path — what
    /// [`EntryFacts::modified`] reports. An entry is recorded here as it is written, so the
    /// instant is the one the write happened at rather than one computed afterwards.
    modified: BTreeMap<String, SystemTime>,
    /// How many bytes the files come to, kept as they are written rather than recomputed.
    held_bytes: usize,
    /// The paths that are NAMES OF ONE FILE, by the number that file is identified by: a HARD
    /// LINK is a second name for one file ([`ShellVolume::link`]), so the names of one file
    /// carry one number and report how many of them there are, and taking one name away leaves
    /// the others with the file.
    ///
    /// A path that is not in here is a file of ONE name, whose number follows from the path
    /// itself ([`ShellVolume::inode_of`]).
    links: BTreeMap<String, u64>,
    /// The next number a [`ShellVolume::link`] hands out, counted up from one so that two
    /// files of this tree never carry the same.
    next_link_number: u64,
    /// The filesystems of other components mounted into this tree, DEEPEST mount point
    /// first, so a path lands in the deepest mount that holds it — which is how a mount
    /// inside another mount's directory shadows it.
    mounts: Vec<Mount>,
    /// Where a write to one of the machine's datagram addresses goes, for a tree whose owner
    /// gave it one ([`ShellVolume::with_datagram_sink`]).
    datagrams: Option<Arc<dyn DatagramSink>>,
    /// Whether a connection to one of the machine's stream addresses is made, for a tree whose
    /// owner gave it one ([`ShellVolume::with_stream_sink`]).
    streams: Option<Arc<dyn StreamSink>>,
    /// Where a write to one of this tree's OWN files is reported, for a tree whose owner gave
    /// it one ([`ShellVolume::with_file_write_sink`]).
    writes: Option<Arc<dyn FileWrites>>,
    /// Where the bytes of the machine's BLOCK DEVICES come from, for a tree whose owner gave it
    /// one ([`ShellVolume::with_block_device_bytes`]).
    block_devices: Option<Arc<dyn BlockDeviceBytes>>,
    /// How many bytes ONE COUNTED read of a character device of this tree may materialise
    /// ([`ShellVolume::read_bytes_up_to`]), which is [`MAX_DEVICE_READ_BYTES`] unless the
    /// component holding the tree stated another ([`ShellVolume::reading_devices_up_to`]).
    device_read_bytes: usize,
    limits: VolumeLimits,
}

impl Default for ShellVolume {
    fn default() -> Self {
        Self::new(VolumeLimits::default())
    }
}

/// The directory every tree has, which every absolute path is resolved against.
pub const ROOT: &str = "/";

/// Where the kernel publishes the MOUNT TABLE of a machine: "/proc/mounts … is a list of all
/// filesystems currently mounted" (`proc(5)`), reached under the process's own directory as
/// well, which is where that path really leads.
pub const MOUNT_TABLE_PATH: &str = "/proc/mounts";

/// See [`MOUNT_TABLE_PATH`].
pub const PROCESS_MOUNT_TABLE_PATH: &str = "/proc/self/mounts";

/// Where it publishes the DETAILED table beside it: "/proc/[pid]/mountinfo … contains
/// information about mount points in the process's mount namespace" (`proc(5)`), whose row
/// carries the path inside the filesystem the mount point shows as well as the filesystem's
/// type — which is how a program tells a mount of a filesystem from a bind mount of a
/// directory.
pub const DETAILED_MOUNT_TABLE_PATH: &str = "/proc/self/mountinfo";

/// The first mount id a row of that detailed table carries, which is also the parent id every
/// row names: the mounts of this tree are mounts of the machine's own root filesystem.
const MOUNT_TABLE_FIRST_ID: usize = 1;

/// Where the numbers of files of ONE NAME lie ([`ShellVolume::inode_of`]): the top half of the
/// range, so a number derived from a path can never be one a hard link handed out.
const SINGLE_NAME_NUMBERS: u64 = 0x8000_0000_0000_0000;

/// What a filesystem did about a [`ShellVolume::link`] — the link, or the refusal that stopped
/// it, each of which the caller reports as the operating system reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkOutcome {
    /// The new name is a name of the file now.
    Linked,
    /// Nothing is held at the path the link was to be made FROM.
    Absent,
    /// Something is held at the path the link was to be made AT already.
    Exists,
    /// A directory, which is no file to make another name for.
    IsADirectory,
    /// The two names are names in two different filesystems.
    CrossDevice,
    /// The filesystem the link would be made in is mounted read-only.
    ReadOnly,
    /// The filesystem has no room left for another name.
    NoSpace,
    /// A path this tree does not accept at all.
    Refused,
}

/// `path` with the empty, `.` and `..` segments a path may carry resolved, as a process
/// resolves an ABSOLUTE path — and `None` for a path that is not absolute at all, which a
/// caller resolves against its own working directory first.
///
/// `..` above the root resolves to the root, as it does on a machine, which is also what keeps
/// a path under a mount point from climbing out of what is mounted there.
///
/// The one reading of that rule in this workspace: [`ShellVolume::resolve`] is this with the
/// tree's own path bound applied, and a caller that has to resolve a path BEFORE it knows
/// which tree holds it calls this.
#[must_use]
pub fn resolved_path(path: &str) -> Option<String> {
    if !path.starts_with('/') {
        return None;
    }
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            named => segments.push(named),
        }
    }
    if segments.is_empty() {
        return Some(ROOT.to_string());
    }
    Some(format!("/{}", segments.join("/")))
}

/// The paths a read answers RANDOM bytes from: the two the kernel publishes a machine's random
/// source at, which is where a program that needs an unpredictable value reads one.
pub const RANDOM_DEVICES: [&str; 2] = ["/dev/urandom", "/dev/random"];

/// The path a read answers ZERO bytes from: "a read from `/dev/zero` returns as many bytes
/// containing the value zero as were requested".
pub const ZERO_DEVICE: &str = "/dev/zero";

/// The bytes a machine's random source yields, as the characters they are written with.
///
/// A session's streams and files carry TEXT (see the module docs), so the random source of a
/// machine of this emulator yields PRINTABLE bytes: a value a program draws from it is one its
/// own storage holds and a pipeline carries unchanged, which is what a program composing an
/// identifier out of those bytes depends on.
pub const RANDOM_ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// How many bytes ONE read of a character device that answers WITHOUT END materialises.
///
/// THIS NUMBER IS THE EMULATOR'S: such a device has no size, so a read of it that names no
/// count — `cat /dev/urandom` — would otherwise ask this process for bytes without end. A
/// reader that names a count (`od -N`, `head -c`) takes what it asked for out of this, and one
/// that does not is answered a SHORT read, which is what a reader of a device gets at the end
/// of it.
///
/// Its size is what a COUNTED read of such a device asks for: "a read from `/dev/zero` returns
/// as many bytes containing the value zero as were requested", and the block a program
/// generates from one is the block it then writes — a line of output, the payload of a
/// transfer — so the ceiling is set above the longest line a log driver of this emulator
/// delivers (a CloudWatch Logs event carries 262118 bytes of message) and below what one stage
/// of a session's pipeline materialises, so a pipeline reading a device stays inside the
/// session's own bounds rather than being refused by them.
pub const MAX_DEVICE_READ_BYTES: usize = 512 * 1024;

/// `wanted` random bytes, drawn from the alphabet a tree's random source yields
/// ([`RANDOM_ALPHABET`]).
///
/// The bytes themselves come from the maintained generator, so two reads of the random source
/// answer different bytes; what they are written WITH is that alphabet.
#[must_use]
pub fn random_device_bytes(wanted: usize) -> Vec<u8> {
    let mut drawn = vec![0_u8; wanted];
    ::rand::RngCore::fill_bytes(&mut ::rand::rng(), &mut drawn);
    for byte in &mut drawn {
        let index = usize::from(*byte) % RANDOM_ALPHABET.len();
        *byte = RANDOM_ALPHABET[index];
    }
    drawn
}

/// The bytes a read of the character device at the resolved `path` answers, and `None` for a
/// path that is no such device — which is then whatever else the tree holds there.
fn character_device_bytes(path: &str) -> Option<Vec<u8>> {
    character_device_bytes_of(path, MAX_DEVICE_READ_BYTES)
}

/// [`character_device_bytes`] in the extent the reader asked for: `wanted` bytes of what the
/// device at `path` yields.
fn character_device_bytes_of(path: &str, wanted: usize) -> Option<Vec<u8>> {
    if RANDOM_DEVICES.contains(&path) {
        return Some(random_device_bytes(wanted));
    }
    if path == ZERO_DEVICE {
        return Some(vec![0_u8; wanted]);
    }
    None
}

/// The directory the resolved `path` lies in, and `None` for a path with no directory above
/// it — the ROOT itself, which lies in no directory.
#[must_use]
pub fn parent_path(path: &str) -> Option<String> {
    let (parent, _) = path.trim_end_matches('/').rsplit_once('/')?;
    if parent.is_empty() {
        return Some(ROOT.to_string());
    }
    Some(parent.to_string())
}

impl ShellVolume {
    /// An empty tree — the root directory and nothing else — bounded by `limits`.
    #[must_use]
    pub fn new(limits: VolumeLimits) -> Self {
        Self {
            files: BTreeMap::new(),
            owners: BTreeMap::new(),
            modes: BTreeMap::new(),
            sealed: BTreeSet::new(),
            sealed_roots: BTreeSet::new(),
            directories: BTreeSet::from([ROOT.to_string()]),
            nesting_bounds: BTreeMap::new(),
            devices: BTreeMap::new(),
            modified: BTreeMap::from([(ROOT.to_string(), SystemTime::now())]),
            held_bytes: 0,
            links: BTreeMap::new(),
            next_link_number: 1,
            mounts: Vec::new(),
            datagrams: None,
            streams: None,
            writes: None,
            block_devices: None,
            device_read_bytes: MAX_DEVICE_READ_BYTES,
            limits,
        }
    }

    /// The same tree, where one COUNTED read of a character device may materialise `bytes` of
    /// what that device yields ([`Self::read_bytes_up_to`]) rather than the
    /// [`MAX_DEVICE_READ_BYTES`] every tree answers one with by default.
    ///
    /// The component holding the tree is the one that knows what a read of it may cost: a
    /// session whose ANSWER may carry a large block is one whose commands may read a block that
    /// size out of a device.
    #[must_use]
    pub fn reading_devices_up_to(mut self, bytes: usize) -> Self {
        self.device_read_bytes = bytes;
        self
    }

    /// How many bytes ONE counted read of a character device of this tree may materialise: the
    /// figure its owner stated ([`Self::reading_devices_up_to`]), else
    /// [`MAX_DEVICE_READ_BYTES`].
    ///
    /// What a caller that weighs such a read BEFORE asking for it reads — the count is the
    /// program's own text, so the session holding this tree clamps it against this figure
    /// rather than handing it on as written
    /// ([`crate::posix_shell_session::ShellSession::read_path_bytes_up_to`]).
    #[must_use]
    pub fn device_read_ceiling(&self) -> usize {
        self.device_read_bytes
    }

    /// The same tree, with `sink` as where a write to one of its own files is reported
    /// ([`FileWrites`]) — so the component holding the filesystem records what a program
    /// wrote as it writes it.
    #[must_use]
    pub fn with_file_write_sink(mut self, sink: Arc<dyn FileWrites>) -> Self {
        self.writes = Some(sink);
        self
    }

    /// The same tree, with `sink` as where a write to one of the machine's datagram addresses
    /// goes ([`DatagramSink`]) — so such a write is a SEND rather than a file of this tree.
    #[must_use]
    pub fn with_datagram_sink(mut self, sink: Arc<dyn DatagramSink>) -> Self {
        self.datagrams = Some(sink);
        self
    }

    /// The same tree, with `sink` as what decides whether a CONNECTION to one of the machine's
    /// stream addresses is made ([`StreamSink`], [`STREAM_PATH_PREFIX`]) — so a redirection to
    /// one succeeds exactly when the connection is made, and keeps no file either way.
    #[must_use]
    pub fn with_stream_sink(mut self, sink: Arc<dyn StreamSink>) -> Self {
        self.streams = Some(sink);
        self
    }

    /// The same tree, with `bytes` as where the bytes of the machine's BLOCK DEVICES come from
    /// ([`BlockDeviceBytes`]) — so a READ of one answers what the storage behind it holds, with
    /// whatever utility the program reads it.
    #[must_use]
    pub fn with_block_device_bytes(mut self, bytes: Arc<dyn BlockDeviceBytes>) -> Self {
        self.block_devices = Some(bytes);
        self
    }

    /// Mount `tree` at `path`, so every path under it is a path of that filesystem from now
    /// on — what mounting a filesystem onto a directory of a machine does.
    ///
    /// `false` is a mount that did not happen, which the command performing it reports as its
    /// own failure: a path this tree does not accept, a path it holds no DIRECTORY of its own
    /// at (a filesystem is mounted over a directory, and one inside another mount is not this
    /// tree's to mount over), a point something is already mounted at, and a filesystem that
    /// is not one this tree can mount — one that does not hold the directory the mount would
    /// be rooted at, one that already mounts something itself, and this tree itself or any
    /// tree reached through it ([`MountedTree::can_be_mounted`], which is also what keeps one
    /// path operation to two locks and makes a mount of a filesystem into itself a refusal
    /// rather than a thread that never returns).
    pub fn mount(&mut self, path: &str, tree: MountedTree) -> bool {
        self.mounted(path, tree, false)
    }

    /// [`Self::mount`] for a caller that holds NO lock of the filesystem being mounted — a tree
    /// it owns outright, into which another component's filesystem is mounted — so the mount
    /// WAITS for that filesystem instead of being refused because another client of it was
    /// reading or writing at that instant.
    ///
    /// That difference is the whole of it: a shared filesystem is shared, so something else is
    /// using it exactly when a mount is a mount worth making, and a mount refused for that
    /// reason would make mounting a busy file system fail at random. The refusal
    /// [`Self::mount`] keeps is for the caller that may already HOLD the lock — a tree being
    /// mounted into itself — where waiting would be a thread that never returns.
    pub fn mount_waiting(&mut self, path: &str, tree: MountedTree) -> bool {
        self.mounted(path, tree, true)
    }

    /// The two forms above, with `waiting` saying whether the mounted filesystem's own lock may
    /// be WAITED for.
    fn mounted(&mut self, path: &str, tree: MountedTree, waiting: bool) -> bool {
        let Some(point) = self.resolve(path) else {
            return false;
        };
        if !self.directories.contains(&point) {
            return false;
        }
        if self.mounts.iter().any(|mount| mount.point == point) {
            return false;
        }
        if !tree.can_be_mounted_with(waiting) {
            return false;
        }
        self.mounts.push(Mount { point, tree });
        // Deepest first: a path is matched against the deepest mount that holds it.
        self.mounts.sort_by(|left, right| {
            right
                .point
                .len()
                .cmp(&left.point.len())
                .then_with(|| left.point.cmp(&right.point))
        });
        self.publish_mount_table();
        true
    }

    /// Take the filesystem mounted AT `path` away again, answering whether one was mounted
    /// there — `false` being what a command unmounting a path nothing is mounted at reports.
    ///
    /// The directory the filesystem was mounted over is left exactly as it was, and the
    /// filesystem's own files are left with whoever holds them.
    pub fn unmount(&mut self, path: &str) -> bool {
        let Some(point) = self.resolve(path) else {
            return false;
        };
        let held = self.mounts.len();
        self.mounts.retain(|mount| mount.point != point);
        let unmounted = self.mounts.len() < held;
        if unmounted {
            self.publish_mount_table();
        }
        unmounted
    }

    /// Publish this tree's MOUNT TABLE where the kernel publishes one
    /// ([`MOUNT_TABLE_PATHS`]), so a program reads which filesystem a path is on the way every
    /// program reads it.
    ///
    /// "/proc/mounts … is a list of all filesystems currently mounted" (`proc(5)`), one row per
    /// filesystem: what was mounted, where, its type, the options it was mounted with, and the
    /// two numbers the kernel closes a row with. It is rewritten at the two moments the table
    /// changes — a mount and an unmount — so a program that mounts a filesystem and then asks
    /// what it mounted reads the mount it just made.
    ///
    /// A table the component holding this tree PUBLISHED itself is left exactly as it is: such a
    /// table is sealed, and what that component states about its own filesystems is more than
    /// this tree knows. Only the filesystems MOUNTED INTO this tree are rows here — the storage
    /// the tree itself is is the machine's own fact, held by whoever owns the machine.
    fn publish_mount_table(&mut self) {
        let mut rendered = String::new();
        let mut detailed = String::new();
        for (ordinal, mount) in self.mounts.iter().enumerate() {
            let facts = mount.tree.facts();
            rendered.push_str(&format!(
                "{} {} {} {} 0 0\n",
                facts.source, mount.point, facts.file_system_type, facts.options
            ));
            // The DETAILED table's own row: its two ids, the device it is on, the path INSIDE
            // the filesystem the mount point shows — which is what tells a mount of a whole
            // filesystem from one rooted deeper — the mount point, the options, the separator,
            // then the type, what was mounted and the options again.
            let number = ordinal.saturating_add(MOUNT_TABLE_FIRST_ID);
            detailed.push_str(&format!(
                "{number} {MOUNT_TABLE_FIRST_ID} 0:{number} {} {} {} - {} {} {}\n",
                mount.tree.root,
                mount.point,
                facts.options,
                facts.file_system_type,
                facts.source,
                facts.options,
            ));
        }
        for (path, contents) in [
            (MOUNT_TABLE_PATH, &rendered),
            (PROCESS_MOUNT_TABLE_PATH, &rendered),
            (DETAILED_MOUNT_TABLE_PATH, &detailed),
        ] {
            if self.sealed.contains(path) {
                continue;
            }
            if let Some(parent) = Self::parent_of(path) {
                self.make_directories(&parent);
            }
            self.write_resolved(path, contents.as_bytes(), false);
        }
    }

    /// What is mounted AT `path` exactly, and `None` for a path that is not a mount point of
    /// this tree — what a listing of the mounts answers for a path it was given.
    #[must_use]
    pub fn mount_facts(&self, path: &str) -> Option<&MountFacts> {
        let resolved = self.resolve(path)?;
        self.mounts
            .iter()
            .find(|mount| mount.point == resolved)
            .map(|mount| mount.tree.facts())
    }

    /// EVERY filesystem mounted into this tree, as `(mount point, what that mount reports)`,
    /// in the order the mounts are held in — deepest mount point first.
    ///
    /// What a component that has to reach a mounted filesystem THROUGH ITS OWNER asks: the
    /// mount point says where a path of it lies, and what the mount reports says what was
    /// mounted there, which is how the owner of the filesystem resolves it back.
    #[must_use]
    pub fn mounted_file_systems(&self) -> Vec<(String, MountFacts)> {
        self.mounts
            .iter()
            .map(|mount| (mount.point.clone(), mount.tree.facts().clone()))
            .collect()
    }

    /// What filesystem the resolved `path` lies ON — the deepest mount holding it — and
    /// `None` for a path on the tree's own storage, whose filesystem is the machine's and not
    /// something mounted into it.
    #[must_use]
    pub fn file_system_facts(&self, path: &str) -> Option<&MountFacts> {
        let resolved = self.resolve(path)?;
        self.mounts
            .iter()
            .find(|mount| mount.holds(&resolved))
            .map(|mount| mount.tree.facts())
    }

    /// Read the tree the resolved `path` lies in, when that is a MOUNTED filesystem rather
    /// than this tree's own storage — with the path inside that filesystem.
    ///
    /// LOCK ORDER: the mounted tree's lock is taken while this tree's caller holds whatever it
    /// holds, and a mounted tree carries no mounts of its own ([`MountedTree::can_be_mounted`]),
    /// so this takes exactly one further lock and never a third.
    fn in_mount<T>(&self, resolved: &str, read: impl FnOnce(&ShellVolume, &str) -> T) -> Option<T> {
        let mount = self.mounts.iter().find(|mount| mount.holds(resolved))?;
        let inside = mount.source_of(resolved);
        let files = mount.tree.files();
        Some(read(&files, &inside))
    }

    /// [`Self::in_mount`] for a change of that filesystem. It takes `&self`: what is being
    /// changed is the MOUNTED tree, which is shared and reached through its own lock, and not
    /// this tree.
    fn in_mount_mut<T>(
        &self,
        resolved: &str,
        write: impl FnOnce(&mut ShellVolume, &str) -> T,
    ) -> Option<T> {
        let mount = self.mounts.iter().find(|mount| mount.holds(resolved))?;
        let inside = mount.source_of(resolved);
        let mut files = mount.tree.files();
        Some(write(&mut files, &inside))
    }

    /// `path` as this tree resolves it: absolute, with the empty, `.` and `..` segments a
    /// path may carry resolved ([`resolved_path`]), or `None` for a path this tree does not
    /// accept — a relative one (a session has no working directory of its own), one past
    /// [`VolumeLimits::path_bytes`], or one whose own NAME is past what a filesystem holds
    /// ([`MAX_NAME_BYTES`]).
    #[must_use]
    pub fn resolve(&self, path: &str) -> Option<String> {
        if path.len() > self.limits.path_bytes || !name_within_the_limit(path) {
            return None;
        }
        resolved_path(path)
    }

    /// The directory `path` lies in, or `None` for the root itself.
    fn parent_of(path: &str) -> Option<String> {
        parent_path(path)
    }

    /// Seed a file a program may read and WRITE, with the directories above it — what the
    /// machine's storage already held when this run started.
    ///
    /// `false` when the tree is at its bounds and the file was not seeded.
    ///
    /// A seed is the MACHINE's own storage and is MOUNT-BLIND, as the devices below are: the
    /// file is put in this tree, so a path that lies under a mount point is shadowed by what
    /// is mounted there, exactly as the machine's own file under a mount point is on a machine.
    /// A service seeds before a program runs and mounts happen while it runs, so the two do
    /// not meet in practice.
    pub fn put_file(&mut self, path: &str, contents: &str) -> bool {
        let Some(resolved) = self.resolve(path) else {
            return false;
        };
        self.make_directories_of(&resolved);
        self.write_resolved(&resolved, contents.as_bytes(), false)
    }

    /// Seed a file a program may only READ: a value the machine publishes to its guest
    /// rather than one the guest chose. A write to it fails the way a write to a read-only
    /// file fails.
    ///
    /// `false` when the tree is at its bounds and the file was not seeded. Mount-blind, for
    /// the reason [`Self::put_file`] states.
    pub fn seal_file(&mut self, path: &str, contents: &str) -> bool {
        let Some(resolved) = self.resolve(path) else {
            return false;
        };
        self.make_directories_of(&resolved);
        if !self.write_resolved(&resolved, contents.as_bytes(), false) {
            return false;
        }
        self.sealed.insert(resolved);
        true
    }

    /// Seal the DIRECTORY `path` and everything under it: a filesystem the machine mounted
    /// READ-ONLY, where a program may read what is there and write nothing at all.
    ///
    /// It is the subtree form of [`Self::seal_file`], and it is a statement about PATHS rather
    /// than about the entries the tree holds now: a write, a creation, a removal and a
    /// directory made at or under `path` all fail the way they fail on a read-only filesystem
    /// ([`Self::is_read_only`]), including at a path this tree holds nothing at. The SERVICE's
    /// own seeding is not a program's write and goes on reaching it ([`Self::put_file`],
    /// [`Self::seal_file`]), which is what lets a caller seal the root first and then seed
    /// what the read-only filesystem carries.
    pub fn seal_directory(&mut self, path: &str) {
        if let Some(resolved) = self.resolve(path) {
            self.make_directories_in(&resolved);
            self.sealed_roots.insert(resolved);
        }
    }

    /// State that the filesystem at `path` holds directories at most `levels` deep BELOW
    /// `path` itself, which is the nesting its capacity comes to: a directory deeper than that
    /// is not created, and the create is refused for want of room
    /// ([`Self::has_no_room_for_directory`]) rather than as a path that is not there.
    ///
    /// A statement about PATHS, as [`Self::seal_directory`] is: it holds for everything under
    /// `path` whether or not this tree holds anything there yet, and the DEEPEST bound a path
    /// lies under is the one that bounds it — so a filesystem whose directory carries another
    /// bounded one keeps its own. Bounding the root bounds the whole tree.
    pub fn bound_nesting_under(&mut self, path: &str, levels: usize) {
        if let Some(resolved) = self.resolve(path) {
            self.nesting_bounds.insert(resolved, levels);
        }
    }

    /// Whether the resolved `path` nests deeper than the filesystem it lies in holds
    /// ([`Self::bound_nesting_under`]) — `false` for a path under no stated bound at all.
    fn past_the_nesting_bound(&self, resolved: &str) -> bool {
        let under_the_bound = |root: &str| format!("{}/", root.trim_end_matches('/'));
        let Some((root, levels)) = self
            .nesting_bounds
            .iter()
            .filter(|(root, _)| resolved.starts_with(&under_the_bound(root)))
            .max_by_key(|(root, _)| root.len())
        else {
            return false;
        };
        let below = resolved
            .strip_prefix(&under_the_bound(root))
            .unwrap_or_default();
        below
            .split('/')
            .filter(|segment| !segment.is_empty())
            .count()
            > *levels
    }

    /// The directories this tree would have to make for the resolved `path` to be one of its
    /// directories — the components of it it does not hold yet, shallowest first — and `None`
    /// where one of those components is a FILE or a DEVICE of this tree, which is nothing to
    /// make a directory of and no want of room either.
    fn directories_missing_for(&self, resolved: &str) -> Option<Vec<String>> {
        let mut built = String::new();
        let mut missing: Vec<String> = Vec::new();
        for segment in resolved.split('/').filter(|segment| !segment.is_empty()) {
            built.push('/');
            built.push_str(segment);
            if self.files.contains_key(&built) || self.devices.contains_key(&built) {
                return None;
            }
            if !self.directories.contains(&built) {
                missing.push(built.clone());
            }
        }
        Some(missing)
    }

    /// Whether this tree has NO ROOM for the directory `path`: making it would take the tree
    /// past how many directories it holds at once ([`VolumeLimits::directories`]), or `path`
    /// nests deeper than the filesystem it lies in holds ([`Self::bound_nesting_under`]).
    ///
    /// The `ENOSPC` of it, and the question the utility that failed to make the directory asks
    /// to word its own diagnostic: a create a filesystem refuses because it has no room is not
    /// a create of a path that is not there, so the two are reported differently — a caller
    /// cannot tell a storage limit from a mistyped parent otherwise.
    #[must_use]
    pub fn has_no_room_for_directory(&self, path: &str) -> bool {
        let Some(resolved) = self.resolve(path) else {
            return false;
        };
        if let Some(answer) = self.in_mount(&resolved, |files, inside| {
            files.has_no_room_for_directory(inside)
        }) {
            return answer;
        }
        if self.past_the_nesting_bound(&resolved) {
            return true;
        }
        let Some(missing) = self.directories_missing_for(&resolved) else {
            return false;
        };
        !missing.is_empty()
            && self
                .directories
                .len()
                .saturating_add(missing.len())
                > self.limits.directories
    }

    /// Whether `path` is one a program may not write: a sealed FILE, or a path at or under a
    /// sealed DIRECTORY ([`Self::seal_directory`]).
    ///
    /// What the utility performing the write reports it as — the read-only filesystem it is,
    /// rather than a path that is not there.
    #[must_use]
    pub fn is_read_only(&self, path: &str) -> bool {
        let Some(resolved) = self.resolve(path) else {
            return false;
        };
        if self.sealed.contains(&resolved) {
            return true;
        }
        self.sealed_roots.iter().any(|root| {
            resolved == *root || resolved.starts_with(&format!("{}/", root.trim_end_matches('/')))
        })
    }

    /// Add a device that KEEPS what is written to it, so the caller reads those lines back
    /// ([`Self::device_lines`]).
    pub fn add_keeping_device(&mut self, path: &str) {
        if let Some(resolved) = self.resolve(path) {
            self.make_directories_of(&resolved);
            self.devices.insert(resolved.clone(), Device::Keep(Vec::new()));
            self.record_written(&resolved);
        }
    }

    /// Add a device that DISCARDS what is written to it, which is the whole of what the
    /// null device does. Reading one answers nothing, as reading it does on a machine.
    pub fn add_discarding_device(&mut self, path: &str) {
        if let Some(resolved) = self.resolve(path) {
            self.make_directories_of(&resolved);
            self.devices.insert(resolved.clone(), Device::Discard);
            self.record_written(&resolved);
        }
    }

    /// Make `path` a directory, with every directory above it — `mkdir -p`'s whole effect.
    ///
    /// `false` when the tree is at [`VolumeLimits::directories`], when the path nests deeper
    /// than the filesystem it lies in holds ([`Self::bound_nesting_under`]), when a FILE
    /// already holds one of those paths, which is what makes the command fail rather than
    /// replace it, or when the path is one a program may not write ([`Self::is_read_only`]).
    pub fn make_directories(&mut self, path: &str) -> bool {
        if self.is_read_only(path) {
            return false;
        }
        self.make_directories_in(path)
    }

    /// [`Self::make_directories`] as the SERVICE's own seeding performs it, which a sealed
    /// subtree does not stand in the way of: the read-only filesystem's own directories are
    /// made by whoever mounted it.
    fn make_directories_in(&mut self, path: &str) -> bool {
        let Some(resolved) = self.resolve(path) else {
            return false;
        };
        if let Some(made) = self.in_mount_mut(&resolved, |files, inside| {
            files.make_directories(inside)
        }) {
            return made;
        }
        // The nesting the filesystem this path lies in holds: a directory below that is one it
        // has no room for, so it is not made at all.
        if self.past_the_nesting_bound(&resolved) {
            return false;
        }
        let Some(made) = self.directories_missing_for(&resolved) else {
            return false;
        };
        if self.directories.len().saturating_add(made.len()) > self.limits.directories {
            return false;
        }
        for directory in &made {
            self.record_written(directory);
        }
        self.directories.extend(made);
        true
    }

    /// Record `path` as written NOW, which is what [`EntryFacts::modified`] reports for it.
    fn record_written(&mut self, path: &str) {
        self.modified.insert(path.to_string(), SystemTime::now());
    }

    /// Record the directory `path` lies in as written, which is what creating or removing
    /// something under a directory does to that directory.
    fn record_parent_written(&mut self, path: &str) {
        if let Some(parent) = Self::parent_of(path) {
            if self.directories.contains(&parent) {
                self.record_written(&parent);
            }
        }
    }

    /// The directories above `path`, made as far as the bounds allow. Used where a seed the
    /// SERVICE performs implies them: a machine that has the file has the directories.
    fn make_directories_of(&mut self, path: &str) {
        if let Some(parent) = Self::parent_of(path) {
            let _ = self.make_directories_in(&parent);
        }
    }

    /// What reading `path` answers: a file's contents as TEXT, a sealed file's contents, or
    /// the empty text a discarding device answers — and `None` for a path the tree does not
    /// hold, a directory, or a device whose lines are kept (a console is written, not read).
    ///
    /// A file holds BYTES, so a file whose bytes are no text at all reads as the text they
    /// decode to with the replacement character where they do not: a caller that means to read
    /// the file ITSELF reads [`Self::read_bytes`].
    ///
    /// A path inside a MOUNTED filesystem is read out of that filesystem, which is where its
    /// files are.
    #[must_use]
    pub fn read(&self, path: &str) -> Option<String> {
        self.read_bytes(path)
            .map(|contents| String::from_utf8_lossy(&contents).into_owned())
    }

    /// [`Self::read_bytes`] for a reader that states how many bytes of the file it will take:
    /// `wanted` is that count.
    ///
    /// It differs for one kind of path only — a character DEVICE, which has no size and answers
    /// as many bytes as a read asks it for ("a read from `/dev/zero` returns as many bytes
    /// containing the value zero as were requested"): such a read answers exactly `wanted`
    /// bytes, up to [`VolumeLimits::device_read_bytes`], instead of the block a reader that
    /// states no count is answered. Every other path reads exactly as [`Self::read_bytes`]
    /// reads it, because a FILE's own bytes are all there are of it.
    #[must_use]
    pub fn read_bytes_up_to(&self, path: &str, wanted: usize) -> Option<Vec<u8>> {
        let resolved = self.resolve(path)?;
        if self.mounts.iter().all(|mount| !mount.holds(&resolved)) {
            if let Some(bytes) =
                character_device_bytes_of(&resolved, wanted.min(self.device_read_bytes))
            {
                return Some(bytes);
            }
        }
        self.read_bytes(path)
    }

    /// The BYTES the file at `path` holds, which is the file itself — `None` for the paths
    /// [`Self::read`] answers `None` for.
    #[must_use]
    pub fn read_bytes(&self, path: &str) -> Option<Vec<u8>> {
        let resolved = self.resolve(path)?;
        if let Some(read) = self.in_mount(&resolved, |files, inside| files.read_bytes(inside)) {
            return read;
        }
        if let Some(Device::Discard) = self.devices.get(&resolved) {
            return Some(Vec::new());
        }
        // A READ of one of the CHARACTER DEVICES every tree publishes answers the bytes that
        // device YIELDS, whichever utility is doing the reading
        // ([`character_device_bytes`]): a device only the one utility that knows about it can
        // read is a device presenting none of what it yields to all the others, which is the
        // same rule [`BlockDeviceBytes`] states for a block device.
        if let Some(bytes) = character_device_bytes(&resolved) {
            return Some(bytes);
        }
        // A READ of one of the machine's STREAM addresses is a connection too — the form
        // `</dev/tcp/<host>/<port>` a probe is written in — so it answers the bytes a stream
        // nothing has sent on carries, which is none of them, exactly when the connection is
        // made, and nothing at all when it is not. The connection is the emulator's own
        // in-process network's, over the destinations [`carried_destination`] admits
        // ([`StreamSink`]).
        if let Some(sink) = self.streams.as_ref() {
            if let Some((host, port)) = stream_address(&resolved) {
                return sink.connect(&host, port).then(Vec::new);
            }
        }
        // A BLOCK DEVICE of the machine holds what the component owning its storage holds, and
        // not what this tree keeps at the path the device is published at: asked before the
        // tree's own files, so every utility that reads a path reads the device's own bytes.
        if let Some(bytes) = self
            .block_devices
            .as_ref()
            .and_then(|devices| devices.device_bytes(&resolved))
        {
            return Some(bytes);
        }
        self.files.get(&resolved).cloned()
    }

    /// Who the entry at `path` BELONGS TO, as `(uid, gid)`, for an entry a caller stated an
    /// owner for ([`Self::set_owner`]) — and `None` for one nobody did, whose owner is
    /// whatever the caller reporting it says its entries belong to.
    #[must_use]
    pub fn owner_of(&self, path: &str) -> Option<(i64, i64)> {
        let resolved = self.resolve(path)?;
        if let Some(owner) = self.in_mount(&resolved, |files, inside| files.owner_of(inside)) {
            return owner;
        }
        self.owners.get(&resolved).copied()
    }

    /// Record that the entry at `path` belongs to `uid` and `gid`, as the identity that
    /// CREATED it does on a filesystem: the owner travels with the entry, so every client that
    /// reads it afterwards reports the same one.
    ///
    /// `false` for a path this tree holds no entry at. An entry that goes takes its owner with
    /// it.
    pub fn set_owner(&mut self, path: &str, uid: i64, gid: i64) -> bool {
        let Some(resolved) = self.resolve(path) else {
            return false;
        };
        if let Some(set) = self.in_mount_mut(&resolved, |files, inside| {
            files.set_owner(inside, uid, gid)
        }) {
            return set;
        }
        if !self.files.contains_key(&resolved) && !self.directories.contains(&resolved) {
            return false;
        }
        self.owners.insert(resolved, (uid, gid));
        true
    }

    /// The PERMISSIONS the entry at `path` carries, for an entry a caller stated them for
    /// ([`Self::set_mode`]) — and `None` for one nobody did.
    #[must_use]
    pub fn mode_of(&self, path: &str) -> Option<u32> {
        let resolved = self.resolve(path)?;
        if let Some(mode) = self.in_mount(&resolved, |files, inside| files.mode_of(inside)) {
            return mode;
        }
        self.modes.get(&resolved).copied()
    }

    /// Record the permissions the entry at `path` carries — the mode it was created with, or
    /// the one a later change set. Like the owner, the mode travels with the entry.
    ///
    /// `false` for a path this tree holds no entry at.
    pub fn set_mode(&mut self, path: &str, mode: u32) -> bool {
        let Some(resolved) = self.resolve(path) else {
            return false;
        };
        if let Some(set) = self.in_mount_mut(&resolved, |files, inside| files.set_mode(inside, mode))
        {
            return set;
        }
        if !self.files.contains_key(&resolved) && !self.directories.contains(&resolved) {
            return false;
        }
        self.modes.insert(resolved, mode);
        true
    }

    /// Whether the tree holds anything at `path` at all — a file, a directory or a device.
    #[must_use]
    pub fn exists(&self, path: &str) -> bool {
        self.resolve(path).is_some_and(|resolved| {
            if let Some(holds) = self.in_mount(&resolved, |files, inside| files.exists(inside)) {
                return holds;
            }
            self.files.contains_key(&resolved)
                || self.directories.contains(&resolved)
                || self.devices.contains_key(&resolved)
        })
    }

    /// Whether `path` is a file of the tree (sealed or not).
    #[must_use]
    pub fn is_file(&self, path: &str) -> bool {
        self.resolve(path).is_some_and(|resolved| {
            if let Some(is_file) = self.in_mount(&resolved, |files, inside| files.is_file(inside)) {
                return is_file;
            }
            self.files.contains_key(&resolved)
        })
    }

    /// Whether `path` is a directory of the tree.
    #[must_use]
    pub fn is_directory(&self, path: &str) -> bool {
        self.resolve(path).is_some_and(|resolved| {
            if let Some(is_directory) =
                self.in_mount(&resolved, |files, inside| files.is_directory(inside))
            {
                return is_directory;
            }
            self.directories.contains(&resolved)
        })
    }

    /// Write `contents` at `path`, replacing what is there or APPENDING to it.
    ///
    /// `false` is a write that did not happen, which is what the command performing it
    /// reports as its own failure: a path this tree does not accept, a sealed file, a path
    /// under a sealed directory ([`Self::seal_directory`]), a
    /// directory, a path whose directory the tree does not have, or a write past
    /// [`VolumeLimits::files`] or [`VolumeLimits::bytes`]. A device takes the write as the
    /// lines it was given, up to [`VolumeLimits::device_lines`].
    pub fn write(&mut self, path: &str, contents: &str, append: bool) -> bool {
        self.write_bytes(path, contents.as_bytes(), append)
    }

    /// [`Self::write`] of BYTES, which is what a file holds: a program writing bytes that are
    /// no text at all writes exactly those, and a later read of the file answers them
    /// ([`Self::read_bytes`]).
    pub fn write_bytes(&mut self, path: &str, contents: &[u8], append: bool) -> bool {
        let Some(resolved) = self.resolve(path) else {
            return false;
        };
        if self.is_read_only(&resolved) {
            return false;
        }
        // A path inside a MOUNTED filesystem is written to that filesystem, under its own
        // bounds, which is what makes the write one another client of it reads.
        if let Some(wrote) = self.in_mount_mut(&resolved, |files, inside| {
            files.write_bytes(inside, contents, append)
        }) {
            return wrote;
        }
        // A write to one of the machine's DATAGRAM addresses is a send rather than storage
        // ([`DATAGRAM_PATH_PREFIX`]): it is handed to the machine's own network stack, and this
        // tree keeps no file at that path. A tree whose owner gave it no stack keeps the write
        // as the file it is here.
        //
        // That stack is the emulator's OWN in-process network and never this host's
        // ([`DatagramSink`], whose contract is that an implementation opens no socket, asks no
        // resolver of this host and reaches nothing outside this process): what it carries are
        // the addresses of the account's own interfaces, so a destination the account does not
        // hold receives nothing. The destinations a path may name at all are decided before the
        // stack is asked ([`carried_destination`]), and the bytes one write hands it are
        // bounded below.
        if let Some(sink) = self.datagrams.clone() {
            if let Some((host, port)) = datagram_address(&resolved) {
                // A datagram carries the TEXT of those bytes, which is what the stack this
                // tree was given takes — and no more of them than one datagram carries
                // ([`MAX_DATAGRAM_BYTES`]), so what one write hands that stack is bounded
                // whatever the program wrote.
                if contents.len() > MAX_DATAGRAM_BYTES {
                    return false;
                }
                return sink.send(&host, port, &String::from_utf8_lossy(contents));
            }
        }
        // A write to one of the machine's STREAM addresses is a CONNECTION rather than storage
        // ([`STREAM_PATH_PREFIX`]): what the write answers is whether the connection was made,
        // which is what the redirection opening it succeeds or fails by, and this tree keeps no
        // file at that path either way. The connection is one the emulator's own in-process
        // network decides and nothing this host dials ([`StreamSink`], same contract as above),
        // over the destinations [`carried_destination`] admits.
        if let Some(sink) = self.streams.clone() {
            if let Some((host, port)) = stream_address(&resolved) {
                return sink.connect(&host, port);
            }
        }
        if self.sealed.contains(&resolved) || self.directories.contains(&resolved) {
            return false;
        }
        if self.devices.contains_key(&resolved) {
            // A device takes LINES, so what is written to one is the text of those bytes.
            let written = String::from_utf8_lossy(contents).into_owned();
            return self.write_device(&resolved, &written);
        }
        // A machine will not create a file in a directory it does not have.
        if Self::parent_of(&resolved).is_some_and(|parent| !self.directories.contains(&parent)) {
            return false;
        }
        if !self.write_resolved(&resolved, contents, append) {
            return false;
        }
        // A write through ONE name of a hard link is a write to the FILE, so every other name
        // of it reads what was written ([`Self::link`]).
        self.mirror_to_other_names(&resolved);
        // The write the tree has just taken, reported to whoever holds this filesystem — a
        // PROGRAM's write, which is what such a component learns about: the files the service
        // itself seeds into the tree ([`Self::put_file`], [`Self::seal_file`]) are its own
        // already.
        self.report_written(&resolved);
        true
    }

    /// Copy what the file at `resolved` holds onto the OTHER names of that same file, so a
    /// write through one name is what a read through any of them answers.
    fn mirror_to_other_names(&mut self, resolved: &str) {
        let others = self.other_names_of(resolved);
        if others.is_empty() {
            return;
        }
        let Some(contents) = self.files.get(resolved).cloned() else {
            return;
        };
        for name in others {
            self.write_resolved(&name, &contents, false);
        }
    }

    /// Report the write of `resolved` to the tree's sink, for a tree whose owner gave it one.
    ///
    /// The bytes reported are the ones the path holds NOW, so an append reports the whole
    /// file; the owner, the mode and the instant are the ones the tree recorded for the entry.
    fn report_written(&self, resolved: &str) {
        let Some(sink) = self.writes.as_ref() else {
            return;
        };
        let Some(contents) = self.files.get(resolved) else {
            return;
        };
        sink.wrote(&FileWritten {
            path: resolved,
            contents,
            owner: self.owners.get(resolved).copied(),
            mode: self.modes.get(resolved).copied(),
            written_at: self
                .modified
                .get(resolved)
                .copied()
                .unwrap_or(SystemTime::UNIX_EPOCH),
        });
    }

    /// [`Self::write`] once the path is resolved and known to name a file.
    fn write_resolved(&mut self, resolved: &str, contents: &[u8], append: bool) -> bool {
        let held = self.files.get(resolved);
        if held.is_none() && self.files.len() >= self.limits.files {
            return false;
        }
        let kept = held.map_or(0, Vec::len);
        let addition = if append {
            contents.len()
        } else {
            contents.len().saturating_sub(kept)
        };
        let path_bytes = if held.is_none() { resolved.len() } else { 0 };
        let would_hold = if append {
            self.held_bytes.saturating_add(addition)
        } else {
            self.held_bytes
                .saturating_sub(kept)
                .saturating_add(contents.len())
        }
        .saturating_add(path_bytes);
        if would_hold > self.limits.bytes {
            return false;
        }
        self.held_bytes = would_hold;
        let created = held.is_none();
        match self.files.get_mut(resolved) {
            Some(file) if append => file.extend_from_slice(contents),
            Some(file) => *file = contents.to_vec(),
            None => {
                self.files.insert(resolved.to_string(), contents.to_vec());
            }
        }
        self.record_written(resolved);
        if created {
            self.record_parent_written(resolved);
        }
        true
    }

    /// Write to a DEVICE: one line per line of `contents`, kept or discarded as the device
    /// says. A line past [`VolumeLimits::device_line_bytes`] is truncated on a character
    /// boundary; a write past [`VolumeLimits::device_lines`] does not happen.
    fn write_device(&mut self, resolved: &str, contents: &str) -> bool {
        let limits = self.limits;
        let Some(device) = self.devices.get_mut(resolved) else {
            return false;
        };
        let Device::Keep(lines) = device else {
            return true;
        };
        // The device takes whole lines: a write with no newline of its own is still one
        // line, which is what a console shows for it.
        let written: Vec<&str> = contents.split_inclusive('\n').collect();
        if lines.len().saturating_add(written.len()) > limits.device_lines {
            return false;
        }
        for line in written {
            let mut line = line.trim_end_matches('\n').to_string();
            if line.len() > limits.device_line_bytes {
                let mut cut = limits.device_line_bytes;
                while cut > 0 && !line.is_char_boundary(cut) {
                    cut -= 1;
                }
                line.truncate(cut);
            }
            lines.push(line);
        }
        self.record_written(resolved);
        true
    }

    /// Remove the file at `path`, answering whether there was one to remove. A sealed file,
    /// a directory and a device are not removed: a program does not take away what the
    /// machine published to it.
    pub fn remove_file(&mut self, path: &str) -> bool {
        let Some(resolved) = self.resolve(path) else {
            return false;
        };
        if self.is_read_only(&resolved) {
            return false;
        }
        if let Some(removed) = self.in_mount_mut(&resolved, |files, inside| {
            files.remove_file(inside)
        }) {
            return removed;
        }
        if self.sealed.contains(&resolved) {
            return false;
        }
        match self.files.remove(&resolved) {
            Some(contents) => {
                self.held_bytes = self
                    .held_bytes
                    .saturating_sub(contents.len().saturating_add(resolved.len()));
                self.modified.remove(&resolved);
                self.owners.remove(&resolved);
                self.modes.remove(&resolved);
                // One NAME of the file is gone: the others keep the file, which is what
                // unlinking one of a hard link's names does ([`Self::link`]).
                self.forget_link(&resolved);
                self.record_parent_written(&resolved);
                // The removal the tree has just made, reported to whoever holds this
                // filesystem, exactly as a write is ([`Self::report_written`]).
                if let Some(sink) = self.writes.as_ref() {
                    sink.removed(&resolved);
                }
                true
            }
            None => false,
        }
    }

    /// Make `new` another NAME for the file `existing` names — a HARD LINK — answering what the
    /// filesystem did about it.
    ///
    /// "The link() function shall create a new link (directory entry) for the existing file"
    /// (POSIX.1 `link`), so afterwards both names are names of ONE file: both report the same
    /// number ([`Self::inode_of`]) and a link count of two ([`Self::link_count`]), a write
    /// through either is what the other reads, and taking one away leaves the other with the
    /// file. The refusals are the filesystem's own: a name already held, a source that is no
    /// file of this tree, a directory, and a path this tree will not take a file at.
    pub fn link(&mut self, existing: &str, new: &str) -> LinkOutcome {
        let (Some(from), Some(to)) = (self.resolve(existing), self.resolve(new)) else {
            return LinkOutcome::Refused;
        };
        if self.is_read_only(&to) {
            return LinkOutcome::ReadOnly;
        }
        // A link across filesystems is not a link at all: both names have to be names in the
        // SAME filesystem, so a pair this tree holds in one mount is that filesystem's own
        // link to make and a pair spanning two is refused.
        let from_mount = self.mount_point_of(&from);
        let to_mount = self.mount_point_of(&to);
        if from_mount != to_mount {
            return LinkOutcome::CrossDevice;
        }
        // The pair lies inside a MOUNTED filesystem: the link is that filesystem's own to
        // make, between the two paths inside it the two names resolve to.
        let to_inside = self.mount_relative(&to, to_mount.as_deref());
        if let Some(made) = self.in_mount_mut(&from, |files, inside| files.link(inside, &to_inside))
        {
            return made;
        }
        if self.directories.contains(&from) {
            return LinkOutcome::IsADirectory;
        }
        if self.exists(&to) {
            return LinkOutcome::Exists;
        }
        let Some(contents) = self.files.get(&from).cloned() else {
            return LinkOutcome::Absent;
        };
        if Self::parent_of(&to).is_some_and(|parent| !self.directories.contains(&parent)) {
            return LinkOutcome::Absent;
        }
        if !self.write_resolved(&to, &contents, false) {
            return LinkOutcome::NoSpace;
        }
        // The two names now carry ONE number, so a reading of either reports one file.
        let number = match self.links.get(&from) {
            Some(held) => *held,
            None => {
                let minted = self.next_link_number;
                self.next_link_number = self.next_link_number.saturating_add(1);
                self.links.insert(from.clone(), minted);
                minted
            }
        };
        self.links.insert(to.clone(), number);
        if let Some(owner) = self.owners.get(&from).copied() {
            self.owners.insert(to.clone(), owner);
        }
        if let Some(mode) = self.modes.get(&from).copied() {
            self.modes.insert(to.clone(), mode);
        }
        self.report_written(&to);
        LinkOutcome::Linked
    }

    /// The number the file at `path` is identified by — what a reading of it reports as the
    /// file's own identity, so two names of ONE file report the same number and two files never
    /// do.
    ///
    /// The names of a hard link carry the number the link was made under
    /// ([`Self::link`]); a file of one name carries one derived from that path, in a range of
    /// its own, so it is the same number at every reading of it without the tree having to keep
    /// one for every file it holds.
    #[must_use]
    pub fn inode_of(&self, path: &str) -> u64 {
        let Some(resolved) = self.resolve(path) else {
            return 0;
        };
        if let Some(number) = self
            .in_mount(&resolved, |files, inside| files.inode_of(inside))
        {
            return number;
        }
        if let Some(held) = self.links.get(&resolved) {
            return *held;
        }
        // Mixed through the ONE stable mixing this crate has ([`crate::stable_hex_id`], SHA-256
        // from the maintained digest crate), held in the range above the numbers a link hands
        // out so the two can never meet.
        let digits = crate::stable_hex_id(&[resolved.as_str()]);
        let hashed = u64::from_str_radix(&digits, 16).unwrap_or_default();
        SINGLE_NAME_NUMBERS | (hashed % SINGLE_NAME_NUMBERS)
    }

    /// How many NAMES the file at `path` has — `st_nlink`, which is one for a file nothing has
    /// linked and one more for every hard link made to it.
    #[must_use]
    pub fn link_count(&self, path: &str) -> usize {
        let Some(resolved) = self.resolve(path) else {
            return 0;
        };
        if let Some(count) = self
            .in_mount(&resolved, |files, inside| files.link_count(inside))
        {
            return count;
        }
        match self.links.get(&resolved) {
            Some(number) => self.links.values().filter(|held| *held == number).count(),
            None => usize::from(self.exists(&resolved)),
        }
    }

    /// Take `resolved` out of the link group it was in, dropping a group that is down to one
    /// name: a file of one name carries no group at all ([`Self::inode_of`]).
    fn forget_link(&mut self, resolved: &str) {
        let Some(number) = self.links.remove(resolved) else {
            return;
        };
        let left: Vec<String> = self
            .links
            .iter()
            .filter(|(_, held)| **held == number)
            .map(|(path, _)| path.clone())
            .collect();
        if left.len() <= 1 {
            for path in left {
                self.links.remove(&path);
            }
        }
    }

    /// The names of the file at `resolved` OTHER than `resolved` itself — the other names of
    /// its hard link, which a write through this one is a write to as well.
    fn other_names_of(&self, resolved: &str) -> Vec<String> {
        let Some(number) = self.links.get(resolved) else {
            return Vec::new();
        };
        self.links
            .iter()
            .filter(|(path, held)| *held == number && path.as_str() != resolved)
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// The mount point of the filesystem the resolved `path` lies on, and `None` for a path on
    /// this tree's own storage.
    fn mount_point_of(&self, path: &str) -> Option<String> {
        self.mounts
            .iter()
            .find(|mount| mount.holds(path))
            .map(|mount| mount.point.clone())
    }

    /// The path INSIDE the filesystem mounted at `point` that the resolved `path` names, for a
    /// caller that has already resolved both — `path` itself where there is no mount.
    fn mount_relative(&self, path: &str, point: Option<&str>) -> String {
        let Some(point) = point else {
            return path.to_string();
        };
        match self.mounts.iter().find(|mount| mount.point == point) {
            Some(mount) => mount.source_of(path),
            None => path.to_string(),
        }
    }

    /// Remove everything at or under `path` — the file it names, or the whole SUBTREE under
    /// the directory it names, directories included — answering whether anything was removed.
    ///
    /// The sibling of [`Self::make_directories`]: that one makes a chain of directories, this
    /// one takes a whole tree away, which is what a recursive removal does on a machine.
    ///
    /// What a program may NOT remove keeps itself and the directories above it: a sealed file,
    /// a device, and anything under a read-only filesystem ([`Self::is_read_only`]) stay, and
    /// so does every directory still holding one of them — so this never reports a removal it
    /// did not make. The ROOT is the tree itself rather than an entry of it, and is never
    /// removed.
    pub fn remove_tree(&mut self, path: &str) -> bool {
        let Some(resolved) = self.resolve(path) else {
            return false;
        };
        if self.is_read_only(&resolved) {
            return false;
        }
        if let Some(removed) = self.in_mount_mut(&resolved, |files, inside| {
            files.remove_tree(inside)
        }) {
            return removed;
        }
        if resolved == ROOT {
            return false;
        }
        let under = format!("{resolved}/");
        let held: Vec<String> = self
            .files
            .keys()
            .filter(|path| path.as_str() == resolved || path.starts_with(under.as_str()))
            .cloned()
            .collect();
        let mut removed = false;
        for file in held {
            removed |= self.remove_file(&file);
        }
        // DEEPEST first, so a directory is weighed only once the ones under it have gone.
        let directories: Vec<String> = self
            .directories
            .iter()
            .filter(|path| path.as_str() == resolved || path.starts_with(under.as_str()))
            .cloned()
            .rev()
            .collect();
        for directory in directories {
            if self.holds_anything_under(&directory) {
                continue;
            }
            self.directories.remove(&directory);
            self.modified.remove(&directory);
            self.owners.remove(&directory);
            self.modes.remove(&directory);
            removed = true;
        }
        self.record_parent_written(&resolved);
        removed
    }

    /// Whether anything of this tree lies under the directory `resolved`, which is what keeps
    /// that directory from going away with the subtree around it.
    fn holds_anything_under(&self, resolved: &str) -> bool {
        let under = format!("{resolved}/");
        let holds = |path: &String| path.starts_with(under.as_str());
        self.files.keys().any(holds)
            || self.devices.keys().any(holds)
            || self.directories.iter().any(holds)
    }

    /// What the tree holds at `path`, as a long listing of it reports that entry — and
    /// `None` for a path the tree holds nothing at.
    ///
    /// A FILE's size is the bytes it holds. A DIRECTORY holds the names of the entries under
    /// it, so its size is the bytes those names come to. A DEVICE keeps no bytes of its own,
    /// so its size is none.
    #[must_use]
    pub fn facts(&self, path: &str) -> Option<EntryFacts> {
        let resolved = self.resolve(path)?;
        if let Some(facts) = self.in_mount(&resolved, |files, inside| files.facts(inside)) {
            return facts;
        }
        let (kind, size) = if let Some(contents) = self.files.get(&resolved) {
            (EntryKind::File, contents.len())
        } else if self.directories.contains(&resolved) {
            let held = self
                .entry_names(&resolved)
                .iter()
                .map(|name| name.len())
                .sum();
            (EntryKind::Directory, held)
        } else if self.devices.contains_key(&resolved) {
            (EntryKind::Device, 0)
        } else {
            return None;
        };
        Some(EntryFacts {
            kind,
            size,
            // An entry the tree holds was written when it was put there; a tree whose entry
            // predates this record reports the start of the clock's own epoch rather than an
            // instant nothing happened at.
            modified: self
                .modified
                .get(&resolved)
                .copied()
                .unwrap_or(SystemTime::UNIX_EPOCH),
        })
    }

    /// The names of the entries directly under the DIRECTORY `path`, sorted — what a listing
    /// of a directory names. Empty for a path that is not a directory of this tree.
    #[must_use]
    pub fn entry_names(&self, path: &str) -> Vec<String> {
        let Some(resolved) = self.resolve(path) else {
            return Vec::new();
        };
        if let Some(names) = self.in_mount(&resolved, |files, inside| files.entry_names(inside)) {
            return names;
        }
        if !self.directories.contains(&resolved) {
            return Vec::new();
        }
        let under = if resolved == ROOT {
            ROOT.to_string()
        } else {
            format!("{resolved}/")
        };
        let mut names: Vec<String> = Vec::new();
        let held = self
            .files
            .keys()
            .chain(self.directories.iter())
            .chain(self.devices.keys());
        for entry in held {
            let Some(relative) = entry.strip_prefix(under.as_str()) else {
                continue;
            };
            // Only what lies DIRECTLY under the directory is an entry of it: a deeper path
            // names the directory between them instead.
            let name = relative.split('/').next().unwrap_or(relative);
            if !name.is_empty() && !names.iter().any(|held| held == name) {
                names.push(name.to_string());
            }
        }
        names.sort();
        names
    }

    /// The lines written to the device at `path`, in the order they were written — empty for
    /// a path that is not a keeping device.
    #[must_use]
    pub fn device_lines(&self, path: &str) -> &[String] {
        match self.resolve(path).and_then(|resolved| {
            self.devices.get(&resolved).map(|device| match device {
                Device::Keep(lines) => lines.as_slice(),
                Device::Discard => &[],
            })
        }) {
            Some(lines) => lines,
            None => &[],
        }
    }

    /// The files a program may write, as `(path, contents)` — what the caller keeps beside
    /// the machine so the next run of a program on it reads what this one wrote. The sealed
    /// files are left out: they are the service's own seed, not the machine's storage.
    ///
    /// A file holds BYTES, and these are the ones that are TEXT: a file whose bytes are no
    /// text at all is not among them, because what the callers of this keep beside a machine
    /// is the text its programs wrote. A caller that means EVERY file the tree holds reads
    /// [`Self::stored_bytes`].
    pub fn stored_files(&self) -> impl Iterator<Item = (&str, &str)> {
        self.stored_bytes()
            .filter_map(|(path, contents)| Some((path, ::std::str::from_utf8(contents).ok()?)))
    }

    /// Every file a program may write, as `(path, bytes)` — [`Self::stored_files`] without the
    /// reading that they are text, for a caller that means the files themselves (how many
    /// bytes a filesystem holds, whatever is in them).
    pub fn stored_bytes(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.files
            .iter()
            .filter(|(path, _)| !self.sealed.contains(*path))
            .map(|(path, contents)| (path.as_str(), contents.as_slice()))
    }

    /// The DIRECTORIES this tree holds, by absolute path, the root included — the other half
    /// of what a caller keeps beside the machine ([`Self::stored_files`]), so the next run of
    /// a program on it finds the directories this one made and a path under one of them
    /// resolves.
    ///
    /// A directory holds no bytes of its own, so what is kept is the path alone.
    pub fn stored_directories(&self) -> impl Iterator<Item = &str> {
        self.directories.iter().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        name_within_the_limit, EntryKind, LinkOutcome, ShellVolume, VolumeLimits, MAX_NAME_BYTES,
        ROOT, ZERO_DEVICE,
    };

    /// RULE: one component of a path may carry up to `NAME_MAX` BYTES — not characters — and a
    /// tree takes no path with a longer component at all.
    ///
    /// The rows span what the rule generalises over: the unit the length is counted in (ASCII,
    /// two-byte and four-byte characters), the published bound and one byte past it, and where
    /// in the path the long component sits.
    #[test]
    fn a_name_is_bounded_in_bytes_and_a_longer_one_is_taken_nowhere() {
        // (case, the path, whether every component of it is inside the bound)
        let rows: Vec<(String, String, bool)> = vec![
            (
                "the published bound in ASCII".to_string(),
                format!("/{}", "a".repeat(MAX_NAME_BYTES)),
                true,
            ),
            (
                "one ASCII byte past it".to_string(),
                format!("/{}", "a".repeat(MAX_NAME_BYTES + 1)),
                false,
            ),
            (
                // 127 two-byte characters and one ASCII character come to 255 BYTES, which is
                // inside the bound although it is 128 characters.
                "the bound as two-byte characters".to_string(),
                format!("/{}z", "\u{e9}".repeat((MAX_NAME_BYTES - 1) / 2)),
                true,
            ),
            (
                // 128 two-byte characters come to 256 bytes.
                "one byte past it as two-byte characters".to_string(),
                format!("/{}", "\u{e9}".repeat(MAX_NAME_BYTES.div_ceil(2))),
                false,
            ),
            (
                // 64 four-byte characters come to 256 bytes.
                "one byte past it as four-byte characters".to_string(),
                format!("/{}", "\u{1f600}".repeat(MAX_NAME_BYTES.div_ceil(4))),
                false,
            ),
            (
                "a long component in the MIDDLE of the path".to_string(),
                format!("/under/{}/below", "a".repeat(MAX_NAME_BYTES + 1)),
                false,
            ),
            (
                "many components, each inside the bound".to_string(),
                format!(
                    "/{}/{}",
                    "a".repeat(MAX_NAME_BYTES),
                    "b".repeat(MAX_NAME_BYTES)
                ),
                true,
            ),
        ];
        for (case, path, inside) in rows {
            assert_eq!(
                name_within_the_limit(&path),
                inside,
                "case {case:?}: expected inside={inside} for a path of {} bytes",
                path.len()
            );
            let mut volume = ShellVolume::default();
            assert_eq!(
                volume.resolve(&path).is_some(),
                inside,
                "case {case:?}: a tree resolves exactly the paths whose names it can hold"
            );
            assert_eq!(
                volume.make_directories(&path),
                inside,
                "case {case:?}: a directory of that name is made exactly when the name fits"
            );
        }
    }

    /// RULE: a COUNTED read of a character device answers exactly the bytes the reader asked
    /// for, up to what the tree's owner says one such read may materialise; an uncounted read
    /// answers the standard block.
    #[test]
    fn a_counted_read_of_a_device_answers_what_it_asked_for() {
        let volume = ShellVolume::default().reading_devices_up_to(4_096);
        // (case, the count the reader states, how many bytes it is answered)
        let rows: [(&str, usize, usize); 4] = [
            ("a short count", 10, 10),
            ("the ceiling itself", 4_096, 4_096),
            ("a count past the ceiling", 10_000, 4_096),
            ("no bytes at all", 0, 0),
        ];
        for (case, wanted, expected) in rows {
            let read = volume
                .read_bytes_up_to(ZERO_DEVICE, wanted)
                .unwrap_or_default();
            assert_eq!(
                read.len(),
                expected,
                "case {case:?}: expected {expected} bytes, got {}",
                read.len()
            );
            assert!(
                read.iter().all(|byte| *byte == 0),
                "case {case:?}: the zero device yields zero bytes"
            );
        }
    }

    /// A tree holding one file at `/held` of two bytes, for the hard-link cases below.
    fn with_a_file() -> ShellVolume {
        let mut volume = ShellVolume::default();
        assert!(volume.write("/held", "v1", false), "the file must be written");
        volume
    }

    /// RULE: "the link() function shall create a new link (directory entry) for the existing
    /// file" (POSIX.1 `link`) — so afterwards both names are names of ONE file: both report the
    /// same number, both report a link count of two, a write through either is what the other
    /// reads, and taking one away leaves the other with the file.
    #[test]
    fn a_hard_link_makes_two_names_of_one_file() {
        let mut volume = with_a_file();
        assert_eq!(
            volume.link("/held", "/also"),
            LinkOutcome::Linked,
            "a link to a file of this tree is made"
        );
        assert_eq!(
            volume.inode_of("/held"),
            volume.inode_of("/also"),
            "two names of one file report one number, got {} and {}",
            volume.inode_of("/held"),
            volume.inode_of("/also")
        );
        for name in ["/held", "/also"] {
            assert_eq!(
                volume.link_count(name),
                2,
                "case {name:?}: a file with two names reports two, got {}",
                volume.link_count(name)
            );
            assert_eq!(
                volume.read(name).as_deref(),
                Some("v1"),
                "case {name:?}: both names read the file"
            );
        }
        // A write through ONE name is a write to the FILE.
        assert!(volume.write("/also", "v2", false), "the write must happen");
        assert_eq!(
            volume.read("/held").as_deref(),
            Some("v2"),
            "a write through one name is what the other reads"
        );
        // ... and taking one name away leaves the other with the file.
        assert!(volume.remove_file("/also"), "the name must be removed");
        assert_eq!(
            volume.read("/held").as_deref(),
            Some("v2"),
            "the surviving name keeps the file"
        );
        assert_eq!(
            volume.link_count("/held"),
            1,
            "a file down to one name reports one, got {}",
            volume.link_count("/held")
        );
    }

    /// RULE: a file of ONE name reports a number of its own — the same number at every reading
    /// of it, and never the number of another file or of a link.
    #[test]
    fn a_file_of_one_name_reports_a_number_of_its_own() {
        let mut volume = with_a_file();
        assert!(volume.write("/other", "x", false), "the second file");
        assert_eq!(
            volume.inode_of("/held"),
            volume.inode_of("/held"),
            "two readings of one path report one number"
        );
        assert_ne!(
            volume.inode_of("/held"),
            volume.inode_of("/other"),
            "two files never report the same number"
        );
        assert_eq!(
            volume.link_count("/held"),
            1,
            "a file nothing has linked has one name"
        );
        assert_eq!(
            volume.link_count("/never-made"),
            0,
            "a path holding nothing has no name at all"
        );
        // A LINKED file's number comes from the link rather than from the path, so the two
        // ranges can never meet.
        assert!(volume.write("/a", "x", false), "a file to link");
        assert_eq!(volume.link("/a", "/b"), LinkOutcome::Linked, "the link is made");
        assert_ne!(
            volume.inode_of("/a"),
            volume.inode_of("/held"),
            "a linked file's number is not a path's"
        );
    }

    /// RULE: the refusals of a link are the filesystem's own — a name already held, a source
    /// that is no file of this tree, a directory, and a path this tree does not accept.
    #[test]
    fn a_link_that_cannot_be_made_is_refused_as_the_filesystem_refuses_it() {
        let mut volume = with_a_file();
        assert!(volume.make_directories("/dir"), "the directory must be made");
        assert!(volume.write("/taken", "x", false), "the held name");
        // (case, from, to, the outcome)
        let rows = [
            ("a name already held", "/held", "/taken", LinkOutcome::Exists),
            ("a source holding nothing", "/never-made", "/new", LinkOutcome::Absent),
            ("a directory", "/dir", "/new", LinkOutcome::IsADirectory),
            (
                "a destination whose directory the tree has none of",
                "/held",
                "/no-such-directory/new",
                LinkOutcome::Absent,
            ),
            ("a relative source", "held", "/new", LinkOutcome::Refused),
            ("a relative destination", "/held", "new", LinkOutcome::Refused),
        ];
        for (case, from, to, expected) in rows {
            let outcome = volume.link(from, to);
            assert_eq!(
                outcome, expected,
                "case {case:?}: expected {expected:?}, got {outcome:?}"
            );
            assert_eq!(
                volume.link_count("/held"),
                1,
                "case {case:?}: a link that was not made left the file with one name"
            );
        }
    }

    /// RULE: a path names a DESTINATION only where the machine's own network carries something
    /// to it: the link-local block (where a machine's own identity and its role's credentials
    /// are read, through the metadata client its programs are given rather than a socket) and a
    /// port of zero are carried nowhere, so such a path is a FILE of this tree and not an
    /// address.
    #[test]
    fn a_path_names_only_a_destination_this_network_carries_something_to() {
        /// One row: the case, the path written, and the destination it names.
        type Row = (&'static str, &'static str, Option<(&'static str, u16)>);
        let rows: &[Row] = &[
            (
                "a port of the machine itself",
                "/dev/tcp/127.0.0.1/8080",
                Some(("127.0.0.1", 8080)),
            ),
            (
                "a private address of the account",
                "/dev/tcp/10.0.1.7/80",
                Some(("10.0.1.7", 80)),
            ),
            (
                "a name of the account",
                "/dev/tcp/ip-10-0-1-7.ec2.internal/80",
                Some(("ip-10-0-1-7.ec2.internal", 80)),
            ),
            ("the link-local block", "/dev/tcp/169.254.0.1/80", None),
            ("its metadata address", "/dev/tcp/169.254.169.1/80", None),
            ("the IPv6 link-local block", "/dev/tcp/fe80::1/80", None),
            ("the rest of that block", "/dev/tcp/feb0::1/80", None),
            ("a multicast group", "/dev/tcp/224.0.0.1/80", None),
            ("the unspecified address", "/dev/tcp/0.0.0.0/80", None),
            ("the broadcast address", "/dev/tcp/255.255.255.255/80", None),
            ("the documentation block", "/dev/tcp/203.0.113.9/80", None),
            // The same denied address, written in the forms an address takes that are not the
            // dotted-quad one: a host of digits alone is an address this rule does not read
            // rather than a name, so it cannot carry a program past the denials above.
            (
                "the metadata address as one number",
                "/dev/tcp/2852039166/80",
                None,
            ),
            (
                "the link-local block in octal octets",
                "/dev/tcp/0251.0376.0000.0001/80",
                None,
            ),
            (
                "a dotted quad with a segment too many",
                "/dev/tcp/169.254.169.1.0/80",
                None,
            ),
            ("a port of zero", "/dev/tcp/10.0.1.7/0", None),
            ("no port at all", "/dev/tcp/10.0.1.7", None),
            ("a path of this tree", "/var/tmp/held", None),
        ];
        for (case, path, expected) in rows {
            let named = super::stream_address(path);
            let expected = expected.map(|(host, port)| (host.to_string(), port));
            assert_eq!(
                named, expected,
                "case {case:?}: expected {path:?} to name {expected:?}, got {named:?}"
            );
            // The datagram prefix is read the same way, over the same destinations.
            let sent = super::datagram_address(&path.replace("/dev/tcp/", "/dev/udp/"));
            assert_eq!(
                sent, expected,
                "case {case:?}: the datagram form must name {expected:?}, got {sent:?}"
            );
        }
    }

    /// RULE: a path is resolved the way a machine resolves one — absolute, with empty, `.`
    /// and `..` segments resolved and `..` above the root staying at the root — and a
    /// relative path is one this tree does not accept at all.
    #[test]
    fn a_path_is_resolved_the_way_a_machine_resolves_one() {
        let volume = ShellVolume::default();
        // (case, the path written, what it resolves to)
        let rows = [
            ("already resolved", "/var/lib/counter", Some("/var/lib/counter")),
            ("a doubled separator", "/var//lib///counter", Some("/var/lib/counter")),
            ("a here segment", "/var/./lib/counter", Some("/var/lib/counter")),
            ("an up segment", "/var/lib/../counter", Some("/var/counter")),
            ("up above the root", "/../../counter", Some("/counter")),
            ("the root itself", "/", Some("/")),
            ("only up segments", "/..", Some("/")),
            ("a relative path", "var/lib/counter", None),
            ("an empty path", "", None),
        ];
        for (case, path, expected) in rows {
            let resolved = volume.resolve(path);
            assert_eq!(
                resolved.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }

    /// RULE: what a program may do to an entry is what the entry IS — a file it may read and
    /// write, a sealed file it may only read, a keeping device it may only write, a
    /// discarding device that answers nothing — so no write replaces what the service
    /// published to the guest.
    #[test]
    fn what_a_program_may_do_to_an_entry_is_what_the_entry_is() {
        let mut volume = ShellVolume::default();
        volume.put_file("/var/lib/counter", "1");
        volume.seal_file("/proc/sys/kernel/random/boot_id", "a-boot-id");
        volume.add_keeping_device("/dev/console");
        volume.add_discarding_device("/dev/null");

        // (case, path, may be read to, may be written)
        let rows = [
            ("a stored file", "/var/lib/counter", Some("1"), true),
            (
                "a sealed file",
                "/proc/sys/kernel/random/boot_id",
                Some("a-boot-id"),
                false,
            ),
            ("a keeping device", "/dev/console", None, true),
            ("a discarding device", "/dev/null", Some(""), true),
            ("a path the tree does not hold yet", "/var/lib/fresh", None, true),
            ("a directory", "/var/lib", None, false),
        ];
        for (case, path, readable, writable) in rows {
            let read = volume.read(path);
            assert_eq!(
                read.as_deref(),
                readable,
                "case {case:?}: expected a read of {readable:?}, got {read:?}"
            );
            let wrote = volume.write(path, "written\n", true);
            assert_eq!(
                wrote, writable,
                "case {case:?}: expected a write to answer {writable}, got {wrote}"
            );
        }
        assert_eq!(
            volume.read("/proc/sys/kernel/random/boot_id").as_deref(),
            Some("a-boot-id"),
            "the refused write left the sealed file as the service seeded it"
        );
        assert_eq!(
            volume.device_lines("/dev/console"),
            ["written"],
            "the device kept the line written to it, got {:?}",
            volume.device_lines("/dev/console")
        );
    }

    /// RULE: a write to a path whose directory the machine does not have fails, and `mkdir
    /// -p` is what makes it succeed.
    #[test]
    fn a_write_needs_the_directory_above_it() {
        let mut volume = ShellVolume::default();
        assert!(
            !volume.write("/var/lib/sim/counter", "1", false),
            "a write into a directory the tree does not have did not fail"
        );
        assert!(
            volume.make_directories("/var/lib/sim"),
            "mkdir -p did not make the directories"
        );
        assert!(
            volume.write("/var/lib/sim/counter", "1", false),
            "a write into the directory just made did not succeed"
        );
        assert_eq!(volume.read("/var/lib/sim/counter").as_deref(), Some("1"));
    }

    /// RULE: every bound is the volume's own, and a write past one does not happen.
    #[test]
    fn every_bound_refuses_the_write() {
        let limits = VolumeLimits {
            files: 2,
            bytes: 64,
            path_bytes: 32,
            directories: 4,
            device_lines: 2,
            device_line_bytes: 8,
        };
        let mut volume = ShellVolume::new(limits);
        assert!(volume.write("/one", "x", false), "the first file fits");
        assert!(volume.write("/two", "x", false), "the second file fits");
        assert!(
            !volume.write("/three", "x", false),
            "a file past the file count was still written"
        );
        assert!(
            !volume.write("/one", &"x".repeat(128), false),
            "a write past the byte bound was still performed"
        );
        assert!(
            !volume.write(&format!("/{}", "p".repeat(64)), "x", false),
            "a path past the path bound was still accepted"
        );
        volume.add_keeping_device("/dev/console");
        assert!(
            volume.write("/dev/console", "first\nsecond\n", true),
            "the device took the lines that fit"
        );
        assert!(
            !volume.write("/dev/console", "third\n", true),
            "a device write past the line bound was still kept"
        );
        assert_eq!(
            volume.device_lines("/dev/console").len(),
            2,
            "the device kept more lines than its bound allows"
        );
        let mut truncating = ShellVolume::new(limits);
        truncating.add_keeping_device("/dev/console");
        truncating.write("/dev/console", "0123456789abcdef\n", true);
        assert_eq!(
            truncating.device_lines("/dev/console"),
            ["01234567"],
            "a line past the device's line bound was not truncated, got {:?}",
            truncating.device_lines("/dev/console")
        );
    }

    /// RULE: the files a program wrote are what the caller takes back out, and the service's
    /// own sealed seed is not among them.
    #[test]
    fn the_files_a_program_wrote_come_back_out() {
        let mut volume = ShellVolume::default();
        volume.seal_file("/proc/sys/kernel/random/boot_id", "a-boot-id");
        volume.put_file("/var/lib/counter", "1");
        volume.write("/var/lib/counter", "2", false);
        volume.make_directories("/var/log");
        volume.write("/var/log/boot", "up\n", true);
        let stored: Vec<(&str, &str)> = volume.stored_files().collect();
        assert_eq!(
            stored,
            [("/var/lib/counter", "2"), ("/var/log/boot", "up\n")],
            "expected only the files the program may write, got {stored:?}"
        );
        assert!(
            volume.remove_file("/var/log/boot"),
            "a file the program wrote could not be removed"
        );
        assert!(
            !volume.remove_file("/proc/sys/kernel/random/boot_id"),
            "a sealed file was removed by the program"
        );
    }

    /// RULE: what a listing of the tree reports about an entry is the entry's own facts —
    /// what it is, the bytes it holds and when it was last written — and a listing of a
    /// directory names the entries directly under it, each once.
    #[test]
    fn a_listing_reports_each_entrys_own_facts() {
        let mut volume = ShellVolume::default();
        let before = ::std::time::SystemTime::now();
        volume.make_directories("/data/deep/under");
        volume.write("/data/payload", "abcdef\n", false);
        volume.add_discarding_device("/data/sink");

        // (case, path, what it is, the bytes it holds)
        let rows = [
            ("a file", "/data/payload", Some((EntryKind::File, 7))),
            ("a directory", "/data/deep", Some((EntryKind::Directory, "under".len()))),
            ("a device", "/data/sink", Some((EntryKind::Device, 0))),
            ("a path the tree holds nothing at", "/data/absent", None),
            ("a relative path", "data/payload", None),
        ];
        for (case, path, expected) in rows {
            let facts = volume.facts(path);
            let reported = facts.map(|facts| (facts.kind, facts.size));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
            if let Some(facts) = facts {
                assert!(
                    facts.modified >= before,
                    "case {case:?}: expected a write instant at or after {before:?}, got {:?}",
                    facts.modified
                );
            }
        }

        let names = volume.entry_names("/data");
        assert_eq!(
            names,
            ["deep", "payload", "sink"],
            "expected the entries directly under the directory, got {names:?}"
        );
        let root = volume.entry_names("/");
        assert_eq!(
            root, ["data"],
            "expected the root to hold the one directory made under it, got {root:?}"
        );
        let of_a_file = volume.entry_names("/data/payload");
        assert!(
            of_a_file.is_empty(),
            "a path that is not a directory names no entries, got {of_a_file:?}"
        );
    }

    /// RULE: a recursive removal takes the whole subtree away — the files and the directories
    /// under it, and the directory it named — while what a program may not remove keeps itself
    /// and every directory above it, so the answer is never a removal that did not happen.
    ///
    /// The rows span the shapes of a subtree: one holding only files, a nested one, one holding
    /// a sealed file the program may not take away, the file case, the root itself and a path
    /// the tree holds nothing at.
    #[test]
    fn a_recursive_removal_takes_the_subtree_away() {
        let mut volume = ShellVolume::default();
        volume.make_directories("/flat");
        volume.write("/flat/one", "1", false);
        volume.write("/flat/two", "2", false);
        volume.make_directories("/deep/under/here");
        volume.write("/deep/under/here/one", "1", false);
        volume.write("/deep/one", "1", false);
        volume.make_directories("/kept/under");
        volume.seal_file("/kept/under/published", "by the machine");
        volume.write("/alone", "1", false);

        // (case, the path removed, whether anything was removed, what the tree must still hold)
        let rows: [(&str, &str, bool, &[&str]); 6] = [
            ("a directory of files", "/flat", true, &[]),
            ("a nested directory", "/deep", true, &[]),
            (
                "a directory holding a file the program may not remove",
                "/kept",
                false,
                &["/kept", "/kept/under", "/kept/under/published"],
            ),
            ("one file", "/alone", true, &[]),
            ("the root of the tree", "/", false, &["/"]),
            ("a path the tree holds nothing at", "/absent", false, &[]),
        ];
        for (case, path, expected, still_held) in rows {
            let removed = volume.remove_tree(path);
            assert_eq!(
                removed, expected,
                "case {case:?}: expected the removal to answer {expected}, got {removed}"
            );
            for held in still_held {
                assert!(
                    volume.exists(held),
                    "case {case:?}: expected the tree to still hold {held}"
                );
            }
        }
        for gone in [
            "/flat",
            "/flat/one",
            "/deep",
            "/deep/one",
            "/deep/under",
            "/deep/under/here",
            "/deep/under/here/one",
            "/alone",
        ] {
            assert!(
                !volume.exists(gone),
                "expected {gone} to be gone with the subtree it was in"
            );
        }
        assert!(
            volume.exists(ROOT),
            "the root is the tree itself and is never removed"
        );
    }

    /// RULE: mounting a filesystem SHARED with other clients does not depend on winning a race
    /// with them — the waiting form of the mount waits for the filesystem, so a mount of one
    /// another client is reading or writing at that instant is still made; the form for a
    /// caller that may already hold that filesystem's lock is the one that refuses instead of
    /// waiting, because waiting there would never return.
    ///
    /// Nothing here waits a fixed time: the mounting thread is held by the lock itself, and the
    /// case joins it rather than timing it.
    #[test]
    fn a_mount_of_a_shared_filesystem_waits_for_it_instead_of_racing_it() {
        let shared = ::std::sync::Arc::new(::std::sync::Mutex::new(ShellVolume::default()));
        let facts = super::MountFacts {
            file_system_type: "nfs4".to_string(),
            statfs_type: "nfs".to_string(),
            source: "10.0.1.5:/".to_string(),
            options: "rw".to_string(),
        };
        let tree = super::MountedTree::new(::std::sync::Arc::clone(&shared), ROOT, facts)
            .expect("the root of a filesystem is a path to mount it at");
        // Another client of the filesystem, working on it at this instant.
        let working = shared.lock().expect("the filesystem's own lock");
        // The form for a caller that may hold the lock itself refuses rather than waiting.
        let mut refusing = ShellVolume::default();
        refusing.make_directories("/mnt/shared");
        assert!(
            !refusing.mount("/mnt/shared", tree.clone()),
            "a mount that must not wait is refused while the filesystem is in use"
        );
        // The waiting form is held by the lock until this client is done with the filesystem.
        let waiting = ::std::thread::spawn(move || {
            let mut volume = ShellVolume::default();
            volume.make_directories("/mnt/shared");
            let mounted = volume.mount_waiting("/mnt/shared", tree);
            (mounted, volume)
        });
        drop(working);
        let (mounted, volume) = waiting.join().expect("the mounting thread");
        assert!(
            mounted,
            "a mount of a filesystem another client was using must still be made"
        );
        assert_eq!(
            volume
                .mount_facts("/mnt/shared")
                .map(|facts| facts.file_system_type.clone()),
            Some("nfs4".to_string()),
            "the mount that waited reports the filesystem it mounted, got {:?}",
            volume.mount_facts("/mnt/shared")
        );
    }
}
