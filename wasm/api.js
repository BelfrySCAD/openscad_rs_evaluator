// The evaluator for JavaScript: python/openscad_rs_evaluator/__init__.py's surface, over the
// WebAssembly module (crates/openscad_rs_evaluator_wasm). This file loads the module, gives it a
// file system in memory, and turns its messages into JavaScript values.
//
//   const M = await OpenSCADEvaluator();          // options: locateFile(name), wasmBinary
//
// Naming: functions, classes, methods and options are camelCase; every DATA
// shape (bodies, AST, coverage, profile, id_to_node, check_mesh, list_fonts)
// keeps Python's keys exactly. Files live in M.FS: write scripts and libraries
// in, read exports out.

var OpenSCADEvaluator = (() => {
const HERE = typeof document !== 'undefined' ? document.currentScript?.src
  : typeof location !== 'undefined' ? location.href : '';
const WASM = 'openscad_evaluator.wasm';

// ---- files -----------------------------------------------------------------

// WASI's error numbers.
const EBADF = 8, EEXIST = 20, EINVAL = 28, EISDIR = 31, ENOENT = 44, ENOTDIR = 54;
class FsError extends Error {
  constructor(errno, message) { super(message); this.name = 'FsError'; this.errno = errno; }
}

// The files, with the names Emscripten's FS gives these methods. A folder is a Map of nodes, a
// file has `data` of which `size` bytes are in use.
class MemoryFs {
  #lastId = 0;
  #lastTime = 0n;
  constructor() {
    this.root = this.#node({ entries: new Map() });
    for (const d of ['/tmp', '/home', '/home/web_user']) this.mkdir(d);
  }
  #node(content) { return { id: ++this.#lastId, time: this.now(), ...content }; }
  // Never the same twice, so that a file written again at once still counts as changed.
  now() {
    const t = BigInt(Date.now()) * 1000000n;
    return this.#lastTime = t > this.#lastTime ? t : this.#lastTime + 1n;
  }
  #split(path) {
    const parts = [];
    for (const p of path.split('/')) {
      if (p === '..') parts.pop();
      else if (p && p !== '.') parts.push(p);
    }
    return parts;
  }
  find(path) {
    let n = this.root;
    for (const p of this.#split(path)) {
      if (!n?.entries) return null;
      n = n.entries.get(p);
    }
    return n ?? null;
  }
  // The folder that holds `path`, and the name in it.
  #parent(path) {
    const parts = this.#split(path), name = parts.pop();
    const dir = this.find(parts.join('/'));
    if (!dir || name === undefined) throw new FsError(ENOENT, `No such file or directory: ${path}`);
    if (!dir.entries) throw new FsError(ENOTDIR, `Not a directory: ${path}`);
    return [dir, name];
  }
  create(path) {
    const [dir, name] = this.#parent(path);
    const n = this.#node({ data: new Uint8Array(0), size: 0 });
    dir.entries.set(name, n);
    return n;
  }
  write(n, at, bytes) {
    const end = at + bytes.length;
    if (end > n.data.length) {
      const grown = new Uint8Array(Math.max(end, n.data.length * 2));
      grown.set(n.data.subarray(0, n.size));
      n.data = grown;
    }
    n.data.set(bytes, at);
    n.size = Math.max(n.size, end);
    n.time = this.now();
  }
  mkdir(path) {
    const [dir, name] = this.#parent(path);
    if (dir.entries.has(name)) throw new FsError(EEXIST, `File exists: ${path}`);
    dir.entries.set(name, this.#node({ entries: new Map() }));
  }
  writeFile(path, content) {
    let n = this.find(path);
    if (n?.entries) throw new FsError(EISDIR, `Is a directory: ${path}`);
    n ??= this.create(path);
    n.size = 0;
    this.write(n, 0, typeof content === 'string' ? new TextEncoder().encode(content) : new Uint8Array(content));
  }
  readFile(path, { encoding = 'binary' } = {}) {
    const n = this.find(path);
    if (!n) throw new FsError(ENOENT, `No such file or directory: ${path}`);
    if (n.entries) throw new FsError(EISDIR, `Is a directory: ${path}`);
    const bytes = n.data.slice(0, n.size);
    return encoding === 'utf8' ? new TextDecoder().decode(bytes) : bytes;
  }
  readdir(path) {
    const n = this.find(path);
    if (!n?.entries) throw new FsError(n ? ENOTDIR : ENOENT, `Not a directory: ${path}`);
    return ['.', '..', ...n.entries.keys()];
  }
  unlink(path) {
    const [dir, name] = this.#parent(path);
    const n = dir.entries.get(name);
    if (!n) throw new FsError(ENOENT, `No such file or directory: ${path}`);
    if (n.entries) throw new FsError(EISDIR, `Is a directory: ${path}`);
    dir.entries.delete(name);
  }
  analyzePath(path) { return { exists: this.find(path) !== null }; }
}

// The part of WASI that the module imports, over a MemoryFs.
function wasi(fs, memory) {
  const ENV = ['HOME=/home/web_user'].map((s) => new TextEncoder().encode(s + '\0'));
  const view = () => new DataView(memory().buffer);
  const bytes = (at, len) => new Uint8Array(memory().buffer, at, len);
  const text = (at, len) => new TextDecoder().decode(bytes(at, len));
  const open = new Map([[3, { node: fs.root, path: '/', at: 0 }]]); // 3: the folder all paths start in
  let next = 4;
  const out = { 1: '', 2: '' };
  const guard = (f) => (...args) => {
    try { return f(...args) ?? 0; } catch (e) {
      if (e instanceof FsError) return e.errno;
      throw e;
    }
  };
  const file = (fd) => open.get(fd) ?? (() => { throw new FsError(EBADF, 'bad file'); })();
  const pathIn = (fd, at, len) => `${file(fd).path}/${text(at, len)}`;
  const stat = (n, at) => {
    const v = view();
    bytes(at, 64).fill(0);
    v.setBigUint64(at + 8, BigInt(n.id), true);
    v.setUint8(at + 16, n.entries ? 3 : 4);
    v.setBigUint64(at + 24, 1n, true);
    v.setBigUint64(at + 32, BigInt(n.size ?? 0), true);
    for (const t of [40, 48, 56]) v.setBigUint64(at + t, n.time, true);
  };
  // Calls f(address, length) for each buffer of a read or write, until it does less than asked.
  const buffers = (at, count, f) => {
    let total = 0;
    for (let i = 0; i < count; i++) {
      const v = view(), len = v.getUint32(at + 8 * i + 4, true);
      const done = f(v.getUint32(at + 8 * i, true), len);
      total += done;
      if (done < len) break;
    }
    return total;
  };
  const calls = {
    random_get(at, len) {
      // getRandomValues takes no more than this at a time.
      for (let i = 0; i < len; i += 65536) crypto.getRandomValues(bytes(at + i, Math.min(65536, len - i)));
    },
    environ_sizes_get(count, size) {
      view().setUint32(count, ENV.length, true);
      view().setUint32(size, ENV.reduce((n, s) => n + s.length, 0), true);
    },
    environ_get(pointers, at) {
      ENV.forEach((s, i) => {
        view().setUint32(pointers + 4 * i, at, true);
        bytes(at, s.length).set(s);
        at += s.length;
      });
    },
    clock_time_get(clock, _precision, at) {
      const ms = clock === 0 ? Date.now() : performance.now();
      view().setBigUint64(at, BigInt(Math.round(ms * 1e6)), true);
    },
    sched_yield() {},
    proc_exit(code) { throw new Error(`The evaluator stopped (${code}). ${out[2]}`); },
    fd_prestat_get(fd, at) {
      if (fd !== 3) return EBADF;
      view().setUint32(at, 0, true);
      view().setUint32(at + 4, 1, true);
    },
    fd_prestat_dir_name(fd, at, len) {
      if (fd !== 3 || len < 1) return EINVAL;
      bytes(at, 1)[0] = 47; // "/"
    },
    fd_close(fd) { file(fd); open.delete(fd); },
    fd_fdstat_get(fd, at) {
      const type = fd < 3 ? 2 : file(fd).node.entries ? 3 : 4;
      bytes(at, 24).fill(0);
      bytes(at, 1)[0] = type;
      bytes(at + 8, 16).fill(0xff); // every right
    },
    fd_filestat_get(fd, at) { stat(file(fd).node, at); },
    fd_seek(fd, offset, whence, at) {
      const f = file(fd);
      const to = Number(offset) + [0, f.at, f.node.size ?? 0][whence];
      if (!(to >= 0)) return EINVAL;
      f.at = to;
      view().setBigUint64(at, BigInt(to), true);
    },
    fd_read(fd, list, count, done) {
      const f = file(fd);
      if (f.node.entries) return EISDIR;
      view().setUint32(done, buffers(list, count, (to, len) => {
        const n = Math.max(0, Math.min(len, f.node.size - f.at));
        bytes(to, n).set(f.node.data.subarray(f.at, f.at + n));
        f.at += n;
        return n;
      }), true);
    },
    fd_write(fd, list, count, done) {
      view().setUint32(done, buffers(list, count, (from, len) => {
        if (fd === 1 || fd === 2) {
          const lines = (out[fd] + text(from, len)).split('\n');
          out[fd] = lines.pop();
          for (const l of lines) (fd === 1 ? console.log : console.error)(l);
          return len;
        }
        const f = file(fd);
        if (f.append) f.at = f.node.size;
        fs.write(f.node, f.at, bytes(from, len));
        f.at += len;
        return len;
      }), true);
    },
    fd_readdir(fd, at, len, cookie, used) {
      const { node } = file(fd);
      if (!node.entries) return ENOTDIR;
      let n = 0, i = 0;
      for (const [name, child] of [['.', node], ['..', node], ...node.entries]) {
        if (i++ < Number(cookie)) continue;
        const encoded = new TextEncoder().encode(name);
        const entry = new Uint8Array(24 + encoded.length), v = new DataView(entry.buffer);
        v.setBigUint64(0, BigInt(i), true);
        v.setBigUint64(8, BigInt(child.id), true);
        v.setUint32(16, encoded.length, true);
        v.setUint8(20, child.entries ? 3 : 4);
        entry.set(encoded, 24);
        const part = entry.subarray(0, len - n); // a cut entry tells the caller there is more
        bytes(at + n, part.length).set(part);
        n += part.length;
        if (n >= len) break;
      }
      view().setUint32(used, n, true);
    },
    path_filestat_get(fd, _flags, at, len, to) {
      const n = fs.find(pathIn(fd, at, len));
      if (!n) return ENOENT;
      stat(n, to);
    },
    path_readlink(fd, at, len) { return fs.find(pathIn(fd, at, len)) ? EINVAL : ENOENT; }, // no links
    path_open(fd, _dirFlags, at, len, how, _rights, _inheriting, flags, to) {
      const [CREATE, DIRECTORY, EXCLUSIVE, TRUNCATE] = [1, 2, 4, 8].map((b) => (how & b) !== 0);
      const path = pathIn(fd, at, len);
      let node = fs.find(path);
      if (node && CREATE && EXCLUSIVE) return EEXIST;
      if (node?.entries && (CREATE || TRUNCATE)) return EISDIR;
      if (node && DIRECTORY && !node.entries) return ENOTDIR;
      if (!node && !CREATE) return ENOENT;
      node ??= fs.create(path);
      if (TRUNCATE) { node.size = 0; node.time = fs.now(); }
      open.set(next, { node, path, at: 0, append: (flags & 1) !== 0 });
      view().setUint32(to, next++, true);
    },
  };
  return Object.fromEntries(Object.entries(calls).map(([k, f]) => [k, guard(f)]));
}

// ---- messages --------------------------------------------------------------

class EvalError extends Error {
  constructor(message) { super(message); this.name = 'EvalError'; }
}
class ParseError extends Error {
  constructor(message) { super(message); this.name = 'ParseError'; }
}

// OpenSCAD object(): an ordered string-keyed map, as Python's OscObject.
class OscObject extends Map {}

// A range or function literal, carried as its OpenSCAD text (Python's _ScadValue).
class ScadValue {
  constructor(text) { this.text = text; }
  toString() { return this.text; }
}

// The other half of the module's codec.rs: each value is a tag byte and its content.
function encode(value) {
  let buf = new Uint8Array(1024), view = new DataView(buf.buffer), n = 0;
  const room = (k) => {
    if (n + k <= buf.length) return;
    const grown = new Uint8Array(Math.max(n + k, buf.length * 2));
    grown.set(buf);
    buf = grown;
    view = new DataView(buf.buffer);
  };
  const tag = (t) => { room(1); buf[n++] = t; };
  const count = (c) => { room(4); view.setUint32(n, c, true); n += 4; };
  const float = (x) => { room(8); view.setFloat64(n, x, true); n += 8; };
  const string = (s) => { const b = new TextEncoder().encode(s); count(b.length); room(b.length); buf.set(b, n); n += b.length; };
  const put = (v) => {
    if (v === undefined || v === null || typeof v === 'function') tag(0);
    else if (typeof v === 'boolean') tag(v ? 2 : 1);
    else if (typeof v === 'number') { tag(3); float(v); }
    else if (typeof v === 'string') { tag(4); string(v); }
    else if (ArrayBuffer.isView(v)) { tag(14); count(v.length); for (const x of v) float(Number(x)); }
    else if (Array.isArray(v) || v instanceof Set) {
      const items = [...v];
      tag(5);
      count(items.length);
      items.forEach(put);
    } else {
      const items = v instanceof Map ? [...v] : Object.entries(v);
      tag(6);
      count(items.length);
      for (const [k, x] of items) { string(String(k)); put(x); }
    }
  };
  put(value);
  return buf.subarray(0, n);
}
function decode(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength), utf8 = new TextDecoder();
  let n = 0;
  const count = () => { n += 4; return view.getUint32(n - 4, true); };
  const int = () => { n += 4; return view.getInt32(n - 4, true); };
  const string = () => { const len = count(); n += len; return utf8.decode(bytes.subarray(n - len, n)); };
  const array = (T) => {
    const len = count() * T.BYTES_PER_ELEMENT;
    n += len;
    return new T(bytes.slice(n - len, n).buffer); // a copy: it starts anywhere
  };
  const times = (f) => Array.from({ length: count() }, f);
  const get = () => {
    const tag = bytes[n++];
    switch (tag) {
      case 0: return null;
      case 1: return false;
      case 2: return true;
      case 3: n += 8; return view.getFloat64(n - 8, true);
      case 4: return string();
      case 5: return times(get);
      case 6: { const o = {}; for (let c = count(); c > 0; c--) { const k = string(); o[k] = get(); } return o; }
      case 7: return new OscObject(times(() => [string(), get()]));
      case 8: return new ScadValue(string());
      case 9: return new Set(times(string));
      case 10: return new Map(times(() => [count(), get()]));
      case 11: { const origin = string(); return { origin, line: int(), column: int(), start_offset: int(), end_offset: int() }; }
      case 12: return array(Float32Array);
      case 13: return array(Uint32Array);
      case 14: return array(Float64Array);
      default: throw new Error(`unknown tag ${tag}`);
    }
  };
  return get();
}

// ---- the module ------------------------------------------------------------

async function load(options) {
  if (options.wasmBinary) return options.wasmBinary;
  if (typeof process !== 'undefined' && process.versions?.node) {
    const { readFile } = await import('node:fs/promises');
    return readFile(options.locateFile?.(WASM) ?? `${__dirname}/${WASM}`);
  }
  const response = await fetch(options.locateFile?.(WASM) ?? new URL(WASM, HERE).href);
  if (!response.ok) throw new Error(`${WASM}: ${response.status}`);
  return response.arrayBuffer();
}

return async function OpenSCADEvaluator(options = {}) {
const FS = new MemoryFs();
let wasm;
// What a callback threw, kept while the run it was in ends.
let thrown = null;
// The callbacks of the runs going on, the innermost last.
const running = [];

const give = (value) => {
  const bytes = encode(value), at = wasm.alloc(bytes.length);
  new Uint8Array(wasm.memory.buffer, at, bytes.length).set(bytes);
  return [at, bytes.length];
};
const callbacks = {
  host_call(at, len) {
    try {
      const [name, ...args] = decode(new Uint8Array(wasm.memory.buffer, at, len).slice());
      const [to, size] = give(running.at(-1)[name](...args));
      return (BigInt(to) << 32n) | BigInt(size);
    } catch (e) {
      thrown = { e };
      return 0n;
    }
  },
};
const { instance } = await WebAssembly.instantiate(await load(options), {
  wasi_snapshot_preview1: wasi(FS, () => wasm.memory), host: callbacks,
});
wasm = instance.exports;
wasm._initialize();

// Calls a function of the module; a failure throws `ErrorClass`.
function call(name, args = {}, ErrorClass = EvalError) {
  const r = BigInt.asUintN(64, wasm.call(...give([name, args])));
  const at = Number(r >> 32n), len = Number(r & 0xffffffffn);
  const answer = decode(new Uint8Array(wasm.memory.buffer, at, len).slice());
  wasm.release(at, len);
  if ('error' in answer) throw new (answer.syntax ? ParseError : ErrorClass)(answer.error);
  return answer.value;
}

// Objects that live in the module until delete().
class Handle {
  constructor(id) { this.id = id; }
  delete() { call('delete', { id: this.id }); }
}
class ManifoldCache extends Handle {
  constructor(keepRenders = 0) { super(call('new_cache', { keep: keepRenders })); }
  clear() { call('cache_clear', { id: this.id }); }
  size() { return call('cache_size', { id: this.id }); }
}
// One thread: a request() counts only when made from within a callback.
class CancelSignal extends Handle {
  constructor() { super(call('new_signal')); }
  request() { call('signal_request', { id: this.id }); }
}
class FastContinueSignal extends CancelSignal {}
class Geometry extends Handle {
  size() { return call('geometry_size', { id: this.id }); }
  isEmpty() { return this.size() === 0; }
}

// A debug hook gets Python's arguments: (line, depth, {forced, exprLevel,
// exprDepth, origin, getFrames, generatePartial, getChildrenPositions,
// setFastContinue}) and returns [cmd, mods] -- cmd "stop" or anything else.
// errorBreak gets (line, header, allFrameLocals, callStack, {origin,
// generatePartial}).
function run(sourcePath, o) {
  const generatePartial = (id) => () => call('stop_generate_partial', { id });
  running.push({
    echo: (line) => { o.echoFn(line); },
    debug: (id, line, depth, forced, exprLevel, origin) => {
      const [command, set] = o.debugHook(line, depth, {
        forced, exprLevel, exprDepth: 0, origin,
        getFrames: () => call('stop_frames', { id }),
        generatePartial: generatePartial(id),
        getChildrenPositions: () => call('stop_children_positions', { id }),
        setFastContinue: (breakpoints, hookSkippable = false, stepDepth = null) => {
          call('stop_set_fast_continue', { id, breakpoints, hook_skippable: hookSkippable, step_depth: stepDepth });
        },
      });
      return { command, set };
    },
    error: (id, line, header, origin) => {
      o.errorBreakFn(line, header, call('stop_all_frames', { id }), call('stop_call_stack', { id }),
        { origin, generatePartial: generatePartial(id) });
    },
    return: (name, value, depth) => { o.returnHook(name, value, depth); },
  });
  let r;
  try {
    r = call('evaluate', {
      path: sourcePath, viewport_params: o.viewportParams, manifold_cache: o.manifoldCache?.id,
      profile: o.profile, resolve_only: o.generate === false, strict_commas: o.strictCommas,
      coverage: o.coverage, keep_minuend_color: o.keepMinuendColor,
      flat_preview_height: o.flatPreviewHeight, cancel_signal: o.cancelSignal?.id,
      fast_continue_signal: o.fastContinueSignal?.id, echo_fn: !!o.echoFn, debug_hook: !!o.debugHook,
      error_break: !!o.debugHook && !!o.errorBreakFn, return_hook: !!o.debugHook && !!o.returnHook,
    });
  } finally {
    running.pop();
  }
  if (r.threw) {
    const { e } = thrown;
    thrown = null;
    throw e;
  }
  if ('error' in r) throw Object.assign(new EvalError(r.error), { echoes: r.echoes });
  const ids = new Map();
  for (const [id, { position, call_sites }] of r.result.id_to_node) {
    const calls = call_sites.map(([p, is_module]) => ({ ...p, is_module }));
    ids.set(id, { name: null, position, call_sites: calls, call_site: calls[0] ?? null });
  }
  // The nodes come in one list, each after its parent.
  const nodes = r.result.csg_tree.map(({ kind, params, is_builtin }) =>
    ({ kind, params, bodies: [], is_builtin, children: [] }));
  const tree = [];
  r.result.csg_tree.forEach(({ parent }, i) => (parent === null ? tree : nodes[parent].children).push(nodes[i]));
  return { ...r.result, id_to_node: ids, csg_tree: tree, geometry: new Geometry(r.geometry), echoes: r.echoes };
}

// Python's Evaluator. Options: echoFn, debugHook, errorBreakFn, returnHook,
// manifoldCache, profile, fastContinueSignal, coverage, keepMinuendColor,
// flatPreviewHeight, cancelSignal. evaluate() returns [bodies, idToNode] and
// sets csgTree, profileResult, coverageResult, dyn, dynExplicit and geometry.
// geometry is a handle into the module: dispose() frees the last one (each evaluate()
// frees the one before).
class Evaluator {
  constructor(options = {}) {
    this.options = { flatPreviewHeight: 1.0, ...options };
    this.csgTree = [];
    this.profileResult = null;
    this.coverageResult = null;
    this.dyn = {};
    this.dynExplicit = new Set();
    this.geometry = null;
  }

  evaluate(sourcePath, viewportParams = {}, { generate = true, strictCommas = false } = {}) {
    const o = this.options;
    let r;
    try {
      r = run(sourcePath, o.debugHook
        ? {
          viewportParams, debugHook: o.debugHook, errorBreakFn: o.errorBreakFn, echoFn: o.echoFn,
          manifoldCache: o.manifoldCache, returnHook: o.returnHook,
          fastContinueSignal: o.fastContinueSignal, flatPreviewHeight: o.flatPreviewHeight,
        }
        : {
          viewportParams, manifoldCache: o.manifoldCache, profile: o.profile, generate, strictCommas,
          coverage: o.coverage, keepMinuendColor: o.keepMinuendColor,
          flatPreviewHeight: o.flatPreviewHeight, cancelSignal: o.cancelSignal, echoFn: o.echoFn,
        });
      if (o.debugHook) {
        // A paused run is for display only, not to export from.
        r.geometry.delete();
        Object.assign(r, { geometry: null, csg_tree: [], profile_result: null, coverage_result: this.coverageResult });
      }
    } catch (e) {
      if (e instanceof EvalError) throw e;
      // A throw from echoFn or a hook, or a syntax error: EvalError, as Python.
      const err = new EvalError(e?.message ?? String(e));
      err.cause = e;
      throw err;
    }
    this.dispose();
    this.geometry = r.geometry ?? null;
    this.csgTree = r.csg_tree;
    this.profileResult = r.profile_result;
    this.coverageResult = r.coverage_result;
    this.dyn = r.dyn;
    this.dynExplicit = r.dyn_explicit;
    return [r.bodies, r.id_to_node];
  }

  dispose() {
    this.geometry?.delete();
    this.geometry = null;
  }
}

// Python's RootScope: name -> {name, position} tables plus lookups.
class RootScope {
  constructor(decls) {
    this.variables = new Map();
    this.functions = new Map();
    this.modules = new Map();
    const tables = { variable: this.variables, function: this.functions, module: this.modules };
    for (const [ns, name, start, end, line, column, origin] of decls) {
      tables[ns].set(name, {
        name, position: { line, column, origin, start_offset: start, end_offset: end },
        call_sites: [], call_site: null,
      });
    }
  }
  lookupVariable(name) { return this.variables.get(name) ?? null; }
  lookupFunction(name) { return this.functions.get(name) ?? null; }
  lookupModule(name) { return this.modules.get(name) ?? null; }
}

function parse(path) { return new RootScope(call('parse_decls', { path }, ParseError)); }

// Options as Python's keyword arguments, camelCased (asciiStl, splitColors,
// svgStrokeWidth, pdfOptions, povCamera, ...). pdfOptions keeps OpenSCAD's
// own hyphenated keys. Returns the warnings.
function exportModel(path, geometry, options = {}) {
  const snake = Object.entries(options).map(([k, v]) => [k.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`), v]);
  return call('export_model', { path, geometry: geometry?.id, options: Object.fromEntries(snake) });
}
function exportExtensions() { return call('export_extensions'); }
function listFonts() { return call('list_fonts'); }

const flat = (a) => Float64Array.from(a);
function checkMesh(verts, tris) { return call('check_mesh', { verts: flat(verts), tris: flat(tris) }); }
function stripSlivers(verts, tris) { return call('strip_slivers', { verts: flat(verts), tris: flat(tris) }); }
function parseAst(path, includeComments = false) {
  return call('parse_ast', { path, comments: includeComments }, ParseError);
}
function parseAstString(code, includeComments = false) {
  return call('parse_ast_string', { code, comments: includeComments }, ParseError);
}
function formatSource(code, indent = 4, includeComments = true) {
  return call('format_source', { code, indent, comments: includeComments }, ParseError);
}
// Python's private _offset3d test hook, for the 3D offset's suites.
function _offset3d(verts, tris, d, mode = 'delta', segs = 24) {
  return call('offset3d', { verts: flat(verts), tris: flat(tris), d, mode, segs });
}
function toRenderableBodies(bodies) { return bodies; } // 2D is already extruded, as in Python

// format_csg_tree and its helpers, ported line for line.
const DUMP_HIDDEN_PARAM_KEYS = new Set(['color', 'op', 'name', 'group_sizes', 'empty_is_a_group',
  'background_stmt', 'm', 'remove']);
const DUMP_TESSELLATION_KEYS = new Set(['verts', 'tris', 'tri_arr']);
const DUMP_KEY_RENAMES = { segs: '$fn' };

function summarizeParam(value, maxItems = 6, maxLen = 40) {
  if (typeof value === 'boolean') return value ? 'true' : 'false';
  if (Array.isArray(value) || ArrayBuffer.isView(value)) {
    if (value.length > maxItems) return `<list of ${value.length}>`;
    return '[' + Array.from(value, (v) => summarizeParam(v)).join(', ') + ']';
  }
  if (value instanceof Map) {
    if (value.size > maxItems) return `<dict of ${value.size}>`;
    return '{' + Array.from(value, ([k, v]) => `${JSON.stringify(k)}: ${summarizeParam(v)}`).join(', ') + '}';
  }
  const text = value === null ? 'None' : typeof value === 'string' ? JSON.stringify(value) : String(value);
  return text.length <= maxLen ? text : text.slice(0, maxLen - 1) + '…';
}

function formatCallArgs(args) {
  return Array.from(args, ([k, v]) => (/^\d+$/.test(k) ? summarizeParam(v) : `${k}=${summarizeParam(v)}`))
    .join(', ');
}

function formatCsgTree(tree, indent = 0) {
  const lines = [];
  const pad = indent > 0 ? '  '.repeat(indent + 1) : '';
  for (const node of tree) {
    const parts = Object.entries(node.params)
      .filter(([k]) => !DUMP_HIDDEN_PARAM_KEYS.has(k)
        && !(DUMP_TESSELLATION_KEYS.has(k) && node.kind !== 'polyhedron'))
      .map(([k, v]) => (k === 'args' && v instanceof Map
        ? formatCallArgs(v) : `${DUMP_KEY_RENAMES[k] ?? k}=${summarizeParam(v)}`));
    lines.push(`${pad}${node.kind}(${parts.join(', ')})`);
    if (node.children.length) lines.push(formatCsgTree(node.children, indent + 1));
  }
  return lines.join('\n');
}

return {
  FS, EvalError, ParseError, OscObject, ScadValue, ManifoldCache, CancelSignal, FastContinueSignal, Geometry,
  Evaluator, RootScope, parse, exportModel, exportExtensions, listFonts, checkMesh, stripSlivers, parseAst,
  parseAstString, formatSource, toRenderableBodies, formatCsgTree, _offset3d,
};
};
})();
if (typeof module !== 'undefined') module.exports = OpenSCADEvaluator;
