// SPDX-License-Identifier: CC0-1.0

//! `fs` and `fs/promises`: the filesystem a Lambda function has.
//!
//! A function's filesystem is not the host's and is not general: the deployment package is
//! mounted READ-ONLY at the task root, a layer's content read-only under the layer root,
//! and `/tmp` is the one writable directory. That is exactly what this module serves — the
//! read-only trees are the entries the store already holds for this version's package and
//! its layers (reached through the runtime's own module protocol, which is the only source
//! of a file there is), and `/tmp` is a tree held in this run's own memory, so a write
//! reaches nothing outside the engine and nothing of it survives the run.
//!
//! A write outside `/tmp` therefore fails the way it fails on the real runtime — `EROFS`,
//! read-only file system — and a path that names nothing fails with `ENOENT`. No host path
//! is opened here, and there is no host function in this module's reach that could open
//! one.

/// `fs`: the synchronous, callback and promise forms over the one in-memory tree.
pub(super) const FS_SOURCE: &str = r##"
'use strict';

var Buffer = require('buffer').Buffer;

// The one writable directory a function has. "Each Lambda function receives an ephemeral
// /tmp directory" — everything else a function can see is mounted read-only.
var WRITABLE_ROOT = '/tmp';

// The permissions the content of this filesystem was MATERIALISED with, which every entry
// reports: the runtime's own and not the ones an archive recorded for an entry it extracted.
var MATERIALISED_PERMISSIONS = 0o755;

// How much `/tmp` may hold in this run: the function's own `EphemeralStorage.Size` ("the size
// of the function's /tmp directory in MB"), which the host states. It is the ceiling on what
// one environment keeps in the engine's memory for it as well, so a handler cannot turn a write
// loop into unbounded growth of this process.
var WRITABLE_BYTES = host().ephemeralBytes();

// What the RECORD of one entry costs the storage, beside the bytes of a file: a filesystem
// keeps an inode and a directory entry for every name it holds, so a tree of names and no
// content is not free on one either. One block plus the name itself, which is what the smallest
// entry of a real filesystem occupies.
var ENTRY_BYTES = 4096;

// How many entries the storage holds at most, which is the inode count a filesystem of this
// size reports: an ext filesystem is made with one inode per 16 KiB by default.
var MAX_ENTRIES = Math.max(1, Math.floor(WRITABLE_BYTES / 16384));

// The longest a path component and a whole path may be, as a filesystem states its own
// lengths.
var MAX_NAME = 255;
var MAX_PATH = 4096;

// The written tree: path -> { data, mtimeMs } for a file, path -> null for a directory.
var written = Object.create(null);
written[WRITABLE_ROOT] = null;
var writtenBytes = 0;
// How many entries it holds, the root it is mounted at included.
var entries = 1;

// The instant this run's read-only trees became visible, which is the only time there is
// for an entry that was never written.
var mountedAt = Date.now();

function host() {
    return globalThis.__lambdaRuntime;
}

function fault(code, description, syscall, path) {
    var error = new Error(code + ': ' + description + ', ' + syscall + " '" + path + "'");
    error.code = code;
    error.syscall = syscall;
    error.path = path;
    return error;
}

function normalize(path) {
    var text = typeof path === 'string' ? path : String(path);
    if (text.indexOf('file://') === 0) {
        text = text.slice('file://'.length);
    }
    var absolute = text.charAt(0) === '/';
    var segments = text.split('/');
    var out = [];
    for (var index = 0; index < segments.length; index += 1) {
        var segment = segments[index];
        if (segment === '' || segment === '.') {
            continue;
        }
        if (segment === '..') {
            out.pop();
            continue;
        }
        out.push(segment);
    }
    return (absolute ? '/' : '') + out.join('/');
}

function inWritableRoot(path) {
    return path === WRITABLE_ROOT || path.indexOf(WRITABLE_ROOT + '/') === 0;
}

function directoryOf(path) {
    var cut = path.lastIndexOf('/');
    return cut <= 0 ? '/' : path.slice(0, cut);
}

// Every path the read-only trees hold, which is every entry of the package and the layers.
//
// The trees are READ-ONLY and the host builds them once per execution environment, so the
// listing cannot change while a run is in flight: it is asked of the host ONCE and the INDEX
// built from it is what every later question about an entry is answered from. A function whose
// layer ships thousands of files is answered in constant time for each of them, rather than
// walking the whole listing per question — which is what "Lambda extracts the layer contents
// into the /opt directory" comes to for a layer of that size.
var readOnlyIndex = null;

function readOnlyTree() {
    if (readOnlyIndex === null) {
        var held = host().filePaths();
        var files = Object.create(null);
        var directories = Object.create(null);
        for (var index = 0; index < held.length; index += 1) {
            var path = held[index];
            files[path] = true;
            // Every directory above the entry is a directory of the tree, which is what an
            // extraction of an archive makes of the path it unpacks into.
            var cut = path.lastIndexOf('/');
            while (cut > 0) {
                var directory = path.slice(0, cut);
                if (directories[directory]) {
                    break;
                }
                directories[directory] = true;
                cut = directory.lastIndexOf('/');
            }
        }
        readOnlyIndex = { paths: held, files: files, directories: directories };
    }
    return readOnlyIndex;
}

function readOnlyPaths() {
    return readOnlyTree().paths;
}

// Whether the read-only trees hold a DIRECTORY at `path`, which is any path an entry of them
// sits under.
function readOnlyDirectory(path) {
    return readOnlyTree().directories[path] === true;
}

function readOnlySource(path) {
    var source = host().fileSource(path);
    return source === null || source === undefined ? null : source;
}

// The BYTES of a read-only entry that is no text at all, as the base64 the mount carries them
// in: a layer or a package may ship a packed asset, an archive or an image, and "Lambda
// extracts the layer contents into the /opt directory" whatever the bytes of an entry are.
function readOnlyBase64(path) {
    var held = host().fileBase64(path);
    return held === null || held === undefined ? null : held;
}

function entryKind(path) {
    if (Object.prototype.hasOwnProperty.call(written, path)) {
        return written[path] === null ? 'directory' : 'file';
    }
    // The listing of the read-only trees is the index above, so an entry of the deployment
    // package or of a layer is answered without asking the host for its content at all; the
    // two readings behind it are for the modules the RUNTIME itself supplies, which the host
    // materialises per specifier rather than listing.
    if (readOnlyTree().files[path] === true) {
        return 'file';
    }
    if (readOnlySource(path) !== null || readOnlyBase64(path) !== null) {
        return 'file';
    }
    if (readOnlySource(packageManifestIn(path)) !== null) {
        // A package of the RUNTIME's own modules is a directory holding its manifest and the
        // entry that manifest names, and those files are not in the listing below: the runtime
        // materialises the package a specifier names rather than publishing a catalogue of
        // every one it has. A path holding a manifest is that package's own directory.
        return 'directory';
    }
    var prefix = path + '/';
    if (readOnlyDirectory(path)) {
        return 'directory';
    }
    var keys = Object.keys(written);
    for (var at = 0; at < keys.length; at += 1) {
        if (keys[at].indexOf(prefix) === 0) {
            return 'directory';
        }
    }
    return null;
}

// The manifest a package directory holds, which is what says the path IS one.
var PACKAGE_MANIFEST = 'package.json';

function packageManifestIn(path) {
    return (path === '/' ? '/' : path + '/') + PACKAGE_MANIFEST;
}

// The files the read-only trees hold under the directory `prefix` that [`readOnlyPaths`] does
// not list: the manifest of a package the runtime supplies, and the entry module that manifest
// names.
function manifestedEntries(prefix) {
    var manifest = readOnlySource(prefix + PACKAGE_MANIFEST);
    if (manifest === null) {
        return [];
    }
    var named = null;
    try {
        named = JSON.parse(manifest).main;
    } catch (error) {
        named = null;
    }
    var held = [prefix + PACKAGE_MANIFEST];
    if (typeof named === 'string' && named !== '' && named.indexOf('/') < 0) {
        held.push(prefix + named);
    }
    return held;
}

function fileBytes(path, syscall) {
    if (Object.prototype.hasOwnProperty.call(written, path)) {
        if (written[path] === null) {
            throw fault('EISDIR', 'illegal operation on a directory', syscall, path);
        }
        return written[path].data;
    }
    var source = readOnlySource(path);
    if (source !== null) {
        return Buffer.from(source, 'utf8');
    }
    var held = readOnlyBase64(path);
    if (held !== null) {
        return Buffer.from(held, 'base64');
    }
    if (entryKind(path) === 'directory') {
        throw fault('EISDIR', 'illegal operation on a directory', syscall, path);
    }
    throw fault('ENOENT', 'no such file or directory', syscall, path);
}

function modifiedAt(path) {
    if (Object.prototype.hasOwnProperty.call(written, path) && written[path] !== null) {
        return written[path].mtimeMs;
    }
    return mountedAt;
}

// The one check that stands between a handler and a write: a path outside the writable
// root is on a read-only mount, so the write fails as it does on the real runtime.
function writable(path, syscall) {
    if (!inWritableRoot(path)) {
        throw fault('EROFS', 'read-only file system', syscall, path);
    }
}

function makeDirectories(path) {
    var segments = normalize(path).split('/');
    var walked = '';
    for (var index = 1; index < segments.length; index += 1) {
        walked += '/' + segments[index];
        if (!Object.prototype.hasOwnProperty.call(written, walked)) {
            // A directory is an ENTRY of the storage, so it costs what one costs and takes one
            // of its inodes: a tree of empty directories fills it as the bytes of a file do.
            admit(walked);
            written[walked] = null;
        }
    }
}

// What the record of one entry costs: the per-entry overhead and the name itself.
function entryCost(path) {
    return ENTRY_BYTES + path.length;
}

// Refuse a path longer than this filesystem takes, as a filesystem refuses one past the
// lengths it states.
function named(path) {
    if (path.length > MAX_PATH) {
        throw fault('ENAMETOOLONG', 'name too long', 'open', path);
    }
    var segments = path.split('/');
    for (var index = 0; index < segments.length; index += 1) {
        if (segments[index].length > MAX_NAME) {
            throw fault('ENAMETOOLONG', 'name too long', 'open', path);
        }
    }
}

// Account for the storage growing by `grown` bytes, which may be negative. A growth past what
// it has left is refused the way a full device refuses one, and nothing of it is written.
function charge(path, grown) {
    if (grown > 0 && writtenBytes + grown > WRITABLE_BYTES) {
        throw fault('ENOSPC', 'no space left on device', 'write', path);
    }
    writtenBytes += grown;
    if (writtenBytes < 0) {
        writtenBytes = 0;
    }
}

// Admit ONE new entry, before anything is held for it.
function admit(path) {
    named(path);
    if (entries >= MAX_ENTRIES) {
        throw fault('ENOSPC', 'no space left on device', 'write', path);
    }
    charge(path, entryCost(path));
    entries += 1;
}

// Give back what an entry and its content held.
function release(path, dataLength) {
    charge(path, -(entryCost(path) + dataLength));
    entries -= 1;
}

function store(path, bytes) {
    var existing = Object.prototype.hasOwnProperty.call(written, path) && written[path] !== null;
    var held = existing ? written[path].data.length : 0;
    // A file the storage does not hold yet is a new ENTRY of it, so its record is charged
    // beside its bytes and it takes one of the storage's inodes.
    if (!existing) {
        named(path);
        if (entries >= MAX_ENTRIES) {
            throw fault('ENOSPC', 'no space left on device', 'write', path);
        }
    }
    charge(path, bytes.length - held + (existing ? 0 : entryCost(path)));
    if (!existing) {
        entries += 1;
    }
    written[path] = { data: bytes, mtimeMs: Date.now() };
}

function bytesOf(data, encoding) {
    if (typeof data === 'string') {
        return Buffer.from(data, encoding === undefined || encoding === null ? 'utf8' : encoding);
    }
    if (data === null || data === undefined) {
        return Buffer.alloc(0);
    }
    return Buffer.from(data);
}

function encodingOf(options) {
    if (typeof options === 'string') {
        return options;
    }
    if (options !== null && typeof options === 'object' && typeof options.encoding === 'string') {
        return options.encoding;
    }
    return null;
}

function Stats(path, kind) {
    var isFile = kind === 'file';
    this.size = isFile ? fileBytes(path, 'stat').length : 0;
    // The mode a Lambda filesystem reports: the permissions the entry was MATERIALISED with —
    // read, write and execute for the user a function runs as and read and execute for everyone
    // else — which are the runtime's and not the ones an archive's entry recorded for it, under
    // the ephemeral directory and under the read-only mounts alike. A write outside the
    // ephemeral directory is refused by the mount being read-only (EROFS) and not by these bits.
    this.mode = (isFile ? 0o100000 : 0o040000) | MATERIALISED_PERMISSIONS;
    this.mtimeMs = modifiedAt(path);
    this.mtime = new Date(this.mtimeMs);
    this.ctimeMs = this.mtimeMs;
    this.ctime = this.mtime;
    this.atimeMs = this.mtimeMs;
    this.atime = this.mtime;
    this.birthtimeMs = this.mtimeMs;
    this.birthtime = this.mtime;
    this.uid = 993;
    this.gid = 990;
    this.nlink = 1;
    this.blksize = 4096;
    this.blocks = Math.ceil(this.size / 512);
    this.kind = kind;
}

Stats.prototype.isFile = function () { return this.kind === 'file'; };
Stats.prototype.isDirectory = function () { return this.kind === 'directory'; };
Stats.prototype.isSymbolicLink = function () { return false; };
Stats.prototype.isBlockDevice = function () { return false; };
Stats.prototype.isCharacterDevice = function () { return false; };
Stats.prototype.isFIFO = function () { return false; };
Stats.prototype.isSocket = function () { return false; };

function readFileSync(path, options) {
    var resolved = normalize(path);
    var bytes = fileBytes(resolved, 'open');
    var encoding = encodingOf(options);
    return encoding === null ? Buffer.from(bytes) : bytes.toString(encoding);
}

function writeFileSync(path, data, options) {
    var resolved = normalize(path);
    writable(resolved, 'open');
    makeDirectories(directoryOf(resolved));
    store(resolved, bytesOf(data, encodingOf(options)));
}

function appendFileSync(path, data, options) {
    var resolved = normalize(path);
    writable(resolved, 'open');
    var held = Object.prototype.hasOwnProperty.call(written, resolved) && written[resolved] !== null
        ? written[resolved].data
        : Buffer.alloc(0);
    makeDirectories(directoryOf(resolved));
    store(resolved, Buffer.concat([held, bytesOf(data, encodingOf(options))]));
}

function existsSync(path) {
    return entryKind(normalize(path)) !== null;
}

function statSync(path) {
    var resolved = normalize(path);
    var kind = entryKind(resolved);
    if (kind === null) {
        throw fault('ENOENT', 'no such file or directory', 'stat', resolved);
    }
    return new Stats(resolved, kind);
}

function readdirSync(path, options) {
    var resolved = normalize(path);
    var kind = entryKind(resolved);
    if (kind === null) {
        throw fault('ENOENT', 'no such file or directory', 'scandir', resolved);
    }
    if (kind !== 'directory') {
        throw fault('ENOTDIR', 'not a directory', 'scandir', resolved);
    }
    var prefix = resolved === '/' ? '/' : resolved + '/';
    var names = [];
    var seen = Object.create(null);
    var add = function (candidate) {
        if (candidate.indexOf(prefix) !== 0) {
            return;
        }
        var tail = candidate.slice(prefix.length);
        if (tail === '') {
            return;
        }
        var cut = tail.indexOf('/');
        var name = cut < 0 ? tail : tail.slice(0, cut);
        if (!seen[name]) {
            seen[name] = true;
            names.push(name);
        }
    };
    var paths = readOnlyPaths();
    for (var index = 0; index < paths.length; index += 1) {
        add(paths[index]);
    }
    var manifested = manifestedEntries(prefix);
    for (var held = 0; held < manifested.length; held += 1) {
        add(manifested[held]);
    }
    var keys = Object.keys(written);
    for (var at = 0; at < keys.length; at += 1) {
        add(keys[at]);
    }
    names.sort();
    if (options !== null && typeof options === 'object' && options.withFileTypes === true) {
        return names.map(function (name) {
            var kindOf = entryKind(prefix + name);
            return {
                name: name,
                parentPath: resolved,
                path: resolved,
                isFile: function () { return kindOf === 'file'; },
                isDirectory: function () { return kindOf === 'directory'; },
                isSymbolicLink: function () { return false; }
            };
        });
    }
    return names;
}

function mkdirSync(path, options) {
    var resolved = normalize(path);
    writable(resolved, 'mkdir');
    var recursive = options !== null && typeof options === 'object' && options.recursive === true;
    if (!recursive && entryKind(resolved) !== null) {
        throw fault('EEXIST', 'file already exists', 'mkdir', resolved);
    }
    if (!recursive && entryKind(directoryOf(resolved)) === null) {
        throw fault('ENOENT', 'no such file or directory', 'mkdir', resolved);
    }
    makeDirectories(resolved);
    return recursive ? resolved : undefined;
}

function unlinkSync(path) {
    var resolved = normalize(path);
    writable(resolved, 'unlink');
    if (!Object.prototype.hasOwnProperty.call(written, resolved) || written[resolved] === null) {
        throw fault('ENOENT', 'no such file or directory', 'unlink', resolved);
    }
    release(resolved, written[resolved].data.length);
    delete written[resolved];
}

function rmSync(path, options) {
    var resolved = normalize(path);
    writable(resolved, 'unlink');
    var recursive = options !== null && typeof options === 'object' && options.recursive === true;
    var force = options !== null && typeof options === 'object' && options.force === true;
    var kind = entryKind(resolved);
    if (kind === null) {
        if (force) {
            return;
        }
        throw fault('ENOENT', 'no such file or directory', 'unlink', resolved);
    }
    if (kind === 'file') {
        unlinkSync(resolved);
        return;
    }
    if (!recursive) {
        throw fault('ERR_FS_EISDIR', 'illegal operation on a directory', 'rm', resolved);
    }
    var keys = Object.keys(written);
    for (var index = 0; index < keys.length; index += 1) {
        if (keys[index] === resolved || keys[index].indexOf(resolved + '/') === 0) {
            release(
                keys[index],
                written[keys[index]] === null ? 0 : written[keys[index]].data.length
            );
            delete written[keys[index]];
        }
    }
}

function rmdirSync(path, options) {
    var resolved = normalize(path);
    writable(resolved, 'rmdir');
    if (entryKind(resolved) !== 'directory') {
        throw fault('ENOENT', 'no such file or directory', 'rmdir', resolved);
    }
    rmSync(resolved, { recursive: true, force: true });
}

function renameSync(from, to) {
    var source = normalize(from);
    var target = normalize(to);
    writable(target, 'rename');
    var bytes = fileBytes(source, 'rename');
    writeFileSync(target, bytes);
    if (inWritableRoot(source)) {
        unlinkSync(source);
    }
}

function copyFileSync(from, to) {
    writeFileSync(normalize(to), fileBytes(normalize(from), 'copyfile'));
}

function accessSync(path, mode) {
    var resolved = normalize(path);
    if (entryKind(resolved) === null) {
        throw fault('ENOENT', 'no such file or directory', 'access', resolved);
    }
    var wanted = mode === undefined ? 0 : Number(mode);
    if ((wanted & 2) === 2 && !inWritableRoot(resolved)) {
        throw fault('EROFS', 'read-only file system', 'access', resolved);
    }
}

function realpathSync(path) {
    var resolved = normalize(path);
    if (entryKind(resolved) === null) {
        throw fault('ENOENT', 'no such file or directory', 'lstat', resolved);
    }
    return resolved;
}

// ---------------------------------------------------------------- the file streams

// How many bytes a read stream hands over at a time when the caller asks for no size, which
// is the default "highWaterMark" of a stream reading a file: 64 KiB.
var FILE_CHUNK_BYTES = 64 * 1024;

// The stream object model the two file streams are built on, which is the one every other
// stream of this runtime is: a file stream IS a readable or a writable stream, so a program
// pipes one, iterates one and checks one against its class exactly as it does any other.
var Stream = require('stream');

// The options one of the two file streams was opened with, in the one form the rest of the
// code reads: a string argument is the encoding alone, which is how both calls take one.
function streamOptions(options) {
    if (typeof options === 'string') {
        return { encoding: options };
    }
    return options === undefined || options === null ? {} : options;
}

// The encoding a file stream was opened with, or `null` for one handing over the bytes
// themselves.
function streamEncoding(held) {
    return held.encoding === undefined || held.encoding === null
        ? null
        : String(held.encoding);
}

// The bytes of one written chunk: a byte container is written as it is, and text is written
// as the encoding states — the chunk's own, else the stream's, else UTF-8.
function chunkBytes(chunk, encoding, fallback) {
    if (chunk === null || chunk === undefined) {
        return Buffer.alloc(0);
    }
    if (typeof chunk === 'string') {
        return Buffer.from(chunk, encoding || fallback || 'utf8');
    }
    return Buffer.from(chunk);
}

// "ReadStream": the file's bytes, handed over in chunks, as a readable stream. The file is
// read through the same lookup every other read of this filesystem goes through, so a path
// naming nothing fails with the `ENOENT` it fails with everywhere else — reported on the
// stream's own `error` event, which is where a stream reports a failure.
function ReadStream(path, options) {
    Stream.Readable.call(this);
    var held = streamOptions(options);
    var size = Number(held.highWaterMark);
    var chunk = Math.floor(size);
    var at = Number(held.start);
    var to = Number(held.end);
    this.path = normalize(path);
    this.bytesRead = 0;
    this._fileEncoding = streamEncoding(held);
    // At least ONE byte: the size a stream hands over at a time is how far each step of the
    // read advances, so a size under one byte would be no step at all. A caller asking for one
    // is asking for nothing a stream can do, and reads the default instead.
    this._chunkBytes = isFinite(chunk) && chunk >= 1 ? chunk : FILE_CHUNK_BYTES;
    this._from = isFinite(at) && at > 0 ? Math.floor(at) : 0;
    this._until = isFinite(to) && to >= 0 ? Math.floor(to) + 1 : null;
    this._opened = false;
}

ReadStream.prototype = Object.create(Stream.Readable.prototype);
ReadStream.prototype.constructor = ReadStream;

ReadStream.prototype._read = function () {
    if (this._opened) {
        return;
    }
    this._opened = true;
    var bytes;
    try {
        bytes = fileBytes(this.path, 'open');
    } catch (error) {
        this.emit('error', error);
        return;
    }
    this.emit('open', 0);
    this.emit('ready');
    var end = this._until === null ? bytes.length : Math.min(this._until, bytes.length);
    for (var cut = this._from; cut < end; cut += this._chunkBytes) {
        var slice = Buffer.from(bytes.slice(cut, Math.min(cut + this._chunkBytes, end)));
        this.bytesRead += slice.length;
        this.push(this._fileEncoding === null ? slice : slice.toString(this._fileEncoding));
    }
    this.push(null);
};

// "WriteStream": a writable stream whose every write lands in the file, in order. The writes
// go through this filesystem's own `appendFileSync`, so the one writable directory, the
// storage ceiling and the read-only mounts bound a stream exactly as they bound a direct
// write — a stream opened on a read-only path fails with `EROFS`.
function WriteStream(path, options) {
    Stream.Writable.call(this, {});
    var held = streamOptions(options);
    var flags = held.flags === undefined || held.flags === null ? 'w' : String(held.flags);
    this.path = normalize(path);
    this.bytesWritten = 0;
    this._fileEncoding = streamEncoding(held);
    // "'a': Open file for appending" — every other flag a write stream is opened with starts
    // the file empty, which is what truncating it on open means. A file opened for appending
    // that is not there yet is created, as opening one for appending does.
    if (flags.charAt(0) !== 'a' || entryKind(this.path) === null) {
        writeFileSync(this.path, Buffer.alloc(0));
    }
    var self = this;
    Promise.resolve().then(function () {
        self.emit('open', 0);
        self.emit('ready');
    });
}

WriteStream.prototype = Object.create(Stream.Writable.prototype);
WriteStream.prototype.constructor = WriteStream;

WriteStream.prototype._write = function (chunk, encoding, done) {
    var bytes = chunkBytes(chunk, encoding, this._fileEncoding);
    try {
        appendFileSync(this.path, bytes);
    } catch (error) {
        done(error);
        return;
    }
    this.bytesWritten += bytes.length;
    done();
};

// "Returns a new ReadStream object" / "Returns a new WriteStream object": the two calls a
// program opens one of those streams with.
function createReadStream(path, options) {
    return new ReadStream(path, options);
}

function createWriteStream(path, options) {
    return new WriteStream(path, options);
}

// Every synchronous operation above, as the one table the callback and promise forms are
// derived from: the behaviour is written once and the three shapes Node offers it under are
// the same call.
var OPERATIONS = {
    readFile: readFileSync,
    writeFile: writeFileSync,
    appendFile: appendFileSync,
    stat: statSync,
    lstat: statSync,
    readdir: readdirSync,
    mkdir: mkdirSync,
    unlink: unlinkSync,
    rm: rmSync,
    rmdir: rmdirSync,
    rename: renameSync,
    copyFile: copyFileSync,
    access: accessSync,
    realpath: realpathSync
};

function callbackForm(run) {
    return function () {
        var args = Array.prototype.slice.call(arguments);
        var done = typeof args[args.length - 1] === 'function' ? args.pop() : null;
        var answered;
        var raised = null;
        try {
            answered = run.apply(null, args);
        } catch (error) {
            raised = error;
        }
        if (done === null) {
            if (raised !== null) {
                throw raised;
            }
            return;
        }
        Promise.resolve().then(function () {
            if (raised !== null) {
                done(raised);
                return;
            }
            done(null, answered);
        });
    };
}

function promiseForm(run) {
    return function () {
        var args = Array.prototype.slice.call(arguments);
        try {
            return Promise.resolve(run.apply(null, args));
        } catch (error) {
            return Promise.reject(error);
        }
    };
}

exports.constants = { F_OK: 0, X_OK: 1, W_OK: 2, R_OK: 4 };
exports.Stats = Stats;
exports.readFileSync = readFileSync;
exports.writeFileSync = writeFileSync;
exports.appendFileSync = appendFileSync;
exports.existsSync = existsSync;
exports.statSync = statSync;
exports.lstatSync = statSync;
exports.readdirSync = readdirSync;
exports.mkdirSync = mkdirSync;
exports.mkdtempSync = function (prefix) {
    var made = normalize(prefix + require('crypto').randomBytes(3).toString('hex'));
    mkdirSync(made, { recursive: true });
    return made;
};
exports.unlinkSync = unlinkSync;
exports.rmSync = rmSync;
exports.rmdirSync = rmdirSync;
exports.renameSync = renameSync;
exports.copyFileSync = copyFileSync;
exports.accessSync = accessSync;
exports.realpathSync = realpathSync;
exports.chmodSync = function (path) { writable(normalize(path), 'chmod'); };
exports.utimesSync = function (path) { writable(normalize(path), 'utimes'); };
exports.createReadStream = createReadStream;
exports.createWriteStream = createWriteStream;
exports.ReadStream = ReadStream;
exports.WriteStream = WriteStream;

var promises = {};
var names = Object.keys(OPERATIONS);
for (var index = 0; index < names.length; index += 1) {
    exports[names[index]] = callbackForm(OPERATIONS[names[index]]);
    promises[names[index]] = promiseForm(OPERATIONS[names[index]]);
}
promises.mkdtemp = promiseForm(exports.mkdtempSync);
promises.constants = exports.constants;
exports.promises = promises;

// The files the OTHER programs of this execution environment left under `/tmp`: the program
// its runtime was started through and each external extension its layers ship. That directory
// belongs to the ENVIRONMENT rather than to one program of it, so what they wrote there is in
// the tree the handler reads, at the paths they wrote it to and charged against the function's
// own ephemeral storage exactly as a write of the handler's is. The hook is left on the global
// for the runtime to call again when the next invocation of this environment begins, because
// those programs go on writing between one invocation and the next.
function seedEnvironmentFiles() {
    var held;
    try {
        held = JSON.parse(host().ephemeralEntries());
    } catch (error) {
        return;
    }
    if (held === null || typeof held !== 'object') {
        return;
    }
    var paths = Object.keys(held);
    for (var seeded = 0; seeded < paths.length; seeded += 1) {
        var path = normalize(paths[seeded]);
        if (!inWritableRoot(path)) {
            continue;
        }
        try {
            makeDirectories(directoryOf(path));
            store(path, Buffer.from(String(held[paths[seeded]]), 'utf8'));
        } catch (error) {
            // A file the storage has no room for is one it does not hold, exactly as a write
            // of the handler's past that size is.
            continue;
        }
    }
}
globalThis.__lambdaSeedEphemeral = seedEnvironmentFiles;
seedEnvironmentFiles();
"##;

/// `fs/promises`: the promise form of the same tree, as its own module.
pub(super) const FS_PROMISES_SOURCE: &str = r##"
'use strict';

module.exports = require('fs').promises;
"##;
