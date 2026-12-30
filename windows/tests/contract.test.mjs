// Rust 壳 ↔ 页面 的契约:事件名、命令名、载荷键,两边必须对得上。
//
// 抽脑之后这条边界变了样:以前是页面里的 JS 调 Rust 的命令,现在是 Rust 发事件、页面照着画。
// 事件名打错一个字母、载荷里少一个键,页面不报错、只是永远不动——壳的单测用的是假平台(查不出),
// Mac 上又跑不了 Windows 真机。所以对着两边的源码把名字逐个核一遍:谁发的谁得听,谁听的得有人发。
//
// 查的是源码里的字面量。动态拼出来的事件名 / 命令名这里看不清,所以一律不许(出现即红,逼着写明)。
import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

// ───────── 读两边的源码(注释先剥掉:注释里举例的名字不算数)─────────

function walk(dir) {
  return readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}

/** 剥注释。保留换行(行号不变)。`rust` 多认生命周期与原始字符串 */
function strip(src, rust) {
  let out = "";
  let i = 0;
  const n = src.length;
  let prev = "";   // 上一个有意义的字符(判断 `/` 是除号还是正则)
  while (i < n) {
    const c = src[i], d = src[i + 1];
    if (c === "/" && d === "/") { while (i < n && src[i] !== "\n") i++; continue; }
    if (c === "/" && d === "*") {
      const end = src.indexOf("*/", i + 2);
      const stop = end < 0 ? n : end + 2;
      out += src.slice(i, stop).replace(/[^\n]/g, " ");
      i = stop;
      continue;
    }
    if (rust && c === "r" && /r#*"/.test(src.slice(i, i + 4))) {
      const m = /^r(#*)"/.exec(src.slice(i));
      const close = `"${m[1]}`;
      const end = src.indexOf(close, i + m[0].length);
      const stop = end < 0 ? n : end + close.length;
      out += src.slice(i, stop);
      i = stop;
      continue;
    }
    if (rust && c === "'") {   // 字符字面量 'a' / '\n';lifetime('static)不是字符串
      const m = /^'(\\.|[^'\\])'/.exec(src.slice(i));
      if (m) { out += m[0]; i += m[0].length; }
      else { out += c; i++; }
      continue;
    }
    if (c === '"' || c === "`" || (!rust && c === "'")) {
      const q = c;
      let j = i + 1;
      while (j < n && src[j] !== q) { if (src[j] === "\\") j++; j++; if (src[j - 1] === "\n" && q !== "`") break; }
      out += src.slice(i, j + 1);
      prev = q;
      i = j + 1;
      continue;
    }
    if (!rust && c === "/") {   // 正则字面量:前面是运算符 / 括号才算(否则是除号)。里面可能有引号和逗号
      if (prev === "" || /[(,=:!&|?{;\n]/.test(prev)) {
        let j = i + 1, cls = false;
        while (j < n && src[j] !== "\n") {
          if (src[j] === "\\") { j += 2; continue; }
          if (src[j] === "[") cls = true;
          if (src[j] === "]") cls = false;
          if (src[j] === "/" && !cls) break;
          j++;
        }
        if (j < n && src[j] === "/") { out += src.slice(i, j + 1); prev = "/"; i = j + 1; continue; }
      }
    }
    if (!/\s/.test(c)) prev = c;
    out += c;
    i++;
  }
  return out;
}

/** 去掉 `#[cfg(test)] mod xxx { ... }`(单测里发的事件不是产品行为) */
function dropTestModules(src) {
  const re = /#\[cfg\(test\)\]\s*(?:pub\s+)?mod\s+\w+\s*\{/g;
  let out = "";
  let last = 0;
  for (const m of src.matchAll(re)) {
    const open = m.index + m[0].length - 1;
    const { end } = splitArgs(src, open, "{", "}", true);
    out += src.slice(last, open) + src.slice(open, end).replace(/[^\n]/g, " ");
    last = end;
  }
  return out + src.slice(last);
}

const rustSrc = new Map(
  walk(join(root, "src-tauri", "src"))
    .filter((p) => p.endsWith(".rs") && !/(^|\/)(tests|test_support)\.rs$/.test(p))
    .map((p) => [relative(root, p), dropTestModules(strip(readFileSync(p, "utf8"), true))]),
);

/** 页面源码:src 下的 ts/mjs 整文件;html 只取 <script> 里的(样式与正文里的引号逗号不参与) */
const pageSrc = new Map();
for (const f of readdirSync(join(root, "src")).filter((x) => /\.ts$|\.mjs$/.test(x))) {
  pageSrc.set("src/" + f, strip(readFileSync(join(root, "src", f), "utf8"), false));
}
for (const f of readdirSync(root).filter((x) => x.endsWith(".html"))) {
  const html = readFileSync(join(root, f), "utf8");
  const scripts = [...html.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script>/g)].map((m) => strip(m[1], false));
  pageSrc.set(f, scripts.join("\n;\n"));
}

// ───────── 找调用、切参数 ─────────

/**
 * 从 `open` 处(指向开括号)读到配对的闭括号,按顶层逗号切成参数。字符串 / 嵌套括号里的逗号不算。
 * `rust`:单引号只把单个字符当字符串('a');别的单引号是生命周期(&'static),当代码走
 */
function splitArgs(s, open, openCh = "(", closeCh = ")", rust = false) {
  const args = [];
  let cur = "";
  let depth = 0;
  let i = open;
  for (; i < s.length; i++) {
    const c = s[i];
    if (rust && c === "r" && !/[\w$]/.test(s[i - 1] || "") && /^r#*"/.test(s.slice(i, i + 8))) {   // 原始字符串 r#"…"#:引号和花括号都是内容
      const hashes = /^r(#*)"/.exec(s.slice(i))[1].length;
      const close = '"' + "#".repeat(hashes);
      const end = s.indexOf(close, i + hashes + 2);
      const stop = end < 0 ? s.length : end + close.length;
      cur += s.slice(i, stop);
      i = stop - 1;
      continue;
    }
    if (c === '"' || c === "`" || (c === "'" && !(rust && !/^'(\\.|[^'\\])'/.test(s.slice(i))))) {
      const q = c;
      let j = i + 1;
      while (j < s.length && s[j] !== q) { if (s[j] === "\\") j++; j++; }
      cur += s.slice(i, j + 1);
      i = j;
      continue;
    }
    if (c === "(" || c === "[" || c === "{") { depth++; if (depth === 1 && c === openCh) continue; }   // 开括号自己不算内容
    if (c === ")" || c === "]" || c === "}") {
      depth--;
      if (depth === 0 && c === closeCh) { args.push(cur.trim()); return { args, end: i + 1 }; }
    }
    if (c === "," && depth === 1) { args.push(cur.trim()); cur = ""; continue; }
    cur += c;
  }
  throw new Error("括号没配对:" + s.slice(open, open + 80));
}

const unquote = (a) => (typeof a === "string" ? /^"([^"]*)"$/.exec(a)?.[1] : undefined);

/** 页面自己的包装函数(`call` / `on`):只认不带点前缀的,`x.call(...)` 那种不算 */
const BARE = new Set(["call", "on"]);

/** 所有 `name(` 调用(不是定义)。返回 { file, line, name, args } */
function calls(srcMap, names, rust) {
  // 允许带泛型参数:listen<string>("anim", …)、invoke<RendererState>("renderer_state")
  const re = new RegExp(String.raw`(?<![\w$])(${names.join("|")})(?:<[^<>]*>)?\(`, "g");
  const out = [];
  for (const [file, src] of srcMap) {
    for (const m of src.matchAll(re)) {
      const before = src.slice(Math.max(0, m.index - 12), m.index);
      if (/\b(fn|function|def)\s+$/.test(before)) continue;   // 定义处
      if (BARE.has(m[1]) && before.trimEnd().endsWith(".")) continue;
      const { args } = splitArgs(src, m.index + m[0].length - 1, "(", ")", rust);
      out.push({ file, line: src.slice(0, m.index).split("\n").length, name: m[1], args });
    }
  }
  return out;
}

// ───────── Rust 这边:发了什么、听了什么、注册了哪些命令 ─────────

const EMITTERS = ["emit_to", "emit", "to_main", "stage_or_queue"];
/** 这几个名字是 `Platform` 的转发函数本身(事件名是参数),不算"看不清的名字" */
const FORWARDERS = new Set(["emit", "emit_to"]);
/** 第一个参数是窗口名、第二个才是事件名的 */
const LABELED = new Set(["emit_to", "stage_or_queue"]);

/** `json!({ "a": …, "b": … })` 字面量的顶层键;不是这种写法返回 null(标量、变量) */
function jsonKeys(text, rust) {
  const obj = /^(\w+::)*json!\s*\(\s*\{/.exec(text);
  if (!obj) return null;
  const keys = new Set();
  for (const entry of splitArgs(text, text.indexOf("{", obj.index), "{", "}", rust).args) {
    const k = /^"([^"]+)"\s*:/.exec(entry)?.[1];
    if (k) keys.add(k);
  }
  return keys;
}

/** 载荷是个变量名(经由包装函数传进来的,比如 `fx(payload)`):找同文件里以它为参数的函数,去那些函数的调用点收键 */
function wrappedKeys(file, ident, rust) {
  const src = rustSrc.get(file);
  const keys = new Set();
  const isIdent = new RegExp(String.raw`\b${ident}\b`);
  for (const m of src.matchAll(/\bfn\s+(\w+)\s*\(([^)]*)\)/g)) {
    const params = m[2].split(",");
    if (!params.some((p) => isIdent.test(p))) continue;
    const pos = params.findIndex((p) => isIdent.test(p)) - (/\bself\b/.test(params[0]) ? 1 : 0);
    for (const c of calls(new Map([[file, src]]), [m[1]], rust)) {
      const k = jsonKeys(c.args[pos] ?? "", rust);
      if (k) for (const x of k) keys.add(x);
    }
  }
  return keys.size ? keys : null;
}

const rustEmits = new Map();   // 事件名 → [{ file, line, keys: Set | null(标量载荷) }]
const rustDynamic = [];
for (const c of calls(rustSrc, EMITTERS, true)) {
  const i = LABELED.has(c.name) ? 1 : 0;
  const name = unquote(c.args[i]);
  if (name === undefined) {
    if (!FORWARDERS.has(c.name)) rustDynamic.push(c);
    continue;
  }
  const payload = c.args[i + 1] ?? "";
  const keys = jsonKeys(payload, true) ?? (/^[a-z_][a-z0-9_]*$/i.test(payload) ? wrappedKeys(c.file, payload, true) : null);
  if (!rustEmits.has(name)) rustEmits.set(name, []);
  rustEmits.get(name).push({ file: c.file, line: c.line, keys });
}

const rustListens = new Set(calls(rustSrc, ["listen"], true).map((c) => unquote(c.args[0])));

const registered = new Set();
for (const src of rustSrc.values()) {
  for (const m of src.matchAll(/generate_handler!\[([\s\S]*?)\]/g)) {
    for (const id of m[1].split(",").map((x) => x.trim()).filter(Boolean)) registered.add(id.split("::").pop());
  }
}

// ───────── 页面这边:听了什么、发了什么、调了什么 ─────────

/** 页面自己的包装函数 `const call = (cmd, args) => ... invoke(cmd, args)`:名字是它的参数,经由它进来的调用另有字面量。
 *  收集 { 文件 → { 参数名 } };动态调用点的参数名在这里面就不算看不清 */
const wrapperParams = new Map();
for (const [file, src] of pageSrc) {
  const params = new Set();
  for (const m of src.matchAll(/\bconst\s+(call|on)\s*=\s*\(\s*([\w$]+)/g)) params.add(m[2]);
  wrapperParams.set(file, params);
}

const pageListens = [];   // { file, line, event, handler }
const pageEmits = [];     // { file, line, event, payload }
const pageInvokes = [];   // { file, line, cmd }
const pageDynamic = [];
for (const c of calls(pageSrc, ["listen", "on", "once", "emit", "emitTo", "invoke", "call"])) {
  const i = c.name === "emitTo" ? 1 : 0;
  const name = unquote(c.args[i]);
  // 包装函数自己的那一行(invoke(cmd, args) / listen(name, fn)):参数名是包装函数收进来的
  const viaWrapper = name === undefined && wrapperParams.get(c.file)?.has(c.args[i]);
  if (["listen", "on", "once"].includes(c.name)) {
    if (name?.startsWith("tauri://")) continue;
    if (name === undefined) { if (!viaWrapper) pageDynamic.push(c); continue; }
    pageListens.push({ file: c.file, line: c.line, event: name, handler: c.args[i + 1] ?? "" });
  } else if (c.name === "emit" || c.name === "emitTo") {
    if (name === undefined) { pageDynamic.push(c); continue; }
    pageEmits.push({ file: c.file, line: c.line, event: name, payload: c.args[i + 1] ?? "" });
  } else {
    if (name === undefined) { if (!viaWrapper) pageDynamic.push(c); continue; }
    pageInvokes.push({ file: c.file, line: c.line, cmd: name });
  }
}

/** 页面的处理函数从载荷里取了哪些键 */
function readerKeys(handler) {
  const keys = new Set();
  let dynamic = false;
  for (const m of handler.matchAll(/\{\s*([^{}]*)\}\s*=\s*[\w$.]*payload\b/g)) {
    for (let part of m[1].split(",")) {
      part = part.trim();
      if (!part) continue;
      if (part.startsWith("...")) { dynamic = true; continue; }
      keys.add(part.split(/[:=]/)[0].trim());
    }
  }
  for (const m of handler.matchAll(/payload\s*\??\.\s*([A-Za-z_$][\w$]*)/g)) keys.add(m[1]);
  if (/payload\s*\[/.test(handler)) dynamic = true;
  return { keys, dynamic };
}

/** JS 对象字面量的顶层键(`{ a: 1, b }` → a、b;`{ a - 1 }` 这种简写带表达式的取不到,算动态) */
function jsObjectKeys(text) {
  if (!text.trimStart().startsWith("{")) return undefined;
  const keys = new Set();
  for (const entry of splitArgs(text, text.indexOf("{"), "{", "}").args) {
    const kv = /^([A-Za-z_$][\w$]*)\s*:/.exec(entry) ?? /^"([^"]+)"\s*:/.exec(entry);
    if (kv) { keys.add(kv[1]); continue; }
    if (/^[A-Za-z_$][\w$]*$/.test(entry)) { keys.add(entry); continue; }   // 简写 { pct }
    return undefined;
  }
  return keys;
}

// ───────── 用例 ─────────

const where = (x) => `${x.file}:${x.line}`;

test("两边都读到了东西(解析要是失效了,上面几条会静默变绿)", () => {
  assert.ok(rustEmits.size >= 20, `Rust 的事件只读到 ${rustEmits.size} 个`);
  for (const n of ["child-ready", "log"]) assert.ok(rustListens.has(n), `Rust 没读到 listen(${n})`);
  assert.ok(registered.size >= 10, `注册的命令只读到 ${registered.size} 个`);
  assert.ok(pageListens.length >= 30, `页面的监听只读到 ${pageListens.length} 个`);
  assert.ok(pageInvokes.length >= 10, `页面的命令调用只读到 ${pageInvokes.length} 个`);
  const reading = pageListens.filter((l) => readerKeys(l.handler).keys.size > 0);
  assert.ok(reading.length >= 8, `读载荷键的监听只读到 ${reading.length} 个`);
});

test("Rust 里没有看不清的事件名(平台转发函数除外)", () => {
  assert.deepEqual(rustDynamic.map(where), [], "事件名得是字面量,或经由 to_main / stage_or_queue 这类带字面量的调用");
});

test("页面里没有看不清的事件名 / 命令名", () => {
  assert.deepEqual(pageDynamic.map((c) => `${where(c)} ${c.name}(${c.args[0]})`), []);
});

test("页面监听的每个事件都有人发(Rust 或别的页面)", () => {
  const produced = new Set([...rustEmits.keys(), ...pageEmits.map((e) => e.event)]);
  const orphans = pageListens.filter((l) => !produced.has(l.event));
  assert.deepEqual(orphans.map((l) => `${where(l)} listen(${l.event})`), [], "没人发的事件,监听它就是死代码或名字打错了");
});

test("Rust 发的每个事件都有页面在听", () => {
  const heard = new Set(pageListens.map((l) => l.event));
  const lost = [...rustEmits].filter(([name]) => !heard.has(name)).flatMap(([name, sites]) => sites.map((s) => `${s.file}:${s.line} ${name}`));
  assert.deepEqual(lost, [], "发了没人听 = 名字打错了,或者上一次改造留下的死发射");
});

test("页面发给 Rust 的事件 Rust 都在听(页面互发的除外)", () => {
  const heard = new Set([...rustListens, ...pageListens.map((l) => l.event)]);
  const lost = pageEmits.filter((e) => !heard.has(e.event)).map((e) => `${where(e)} ${e.event}`);
  assert.deepEqual(lost, []);
  const deaf = [...rustListens].filter((n) => !pageEmits.some((e) => e.event === n));
  assert.deepEqual(deaf, [], "Rust 监听的事件没有页面发");
});

test("页面调的命令都在 generate_handler 里,注册的命令也都有页面在调", () => {
  const invoked = new Set(pageInvokes.map((c) => c.cmd));
  const missing = pageInvokes.filter((c) => !registered.has(c.cmd)).map((c) => `${where(c)} ${c.cmd}`);
  assert.deepEqual(missing, [], "页面调了没注册的命令:运行时才 reject");
  const unused = [...registered].filter((c) => !invoked.has(c));
  assert.deepEqual(unused, [], "注册了没人调的命令");
});

test("页面从载荷里取的键,Rust(或发它的页面)都给了", () => {
  const problems = [];
  for (const l of pageListens) {
    const { keys, dynamic } = readerKeys(l.handler);
    if (dynamic) { problems.push(`${where(l)} listen(${l.event}):载荷被动态访问`); continue; }
    if (keys.size === 0) continue;
    const given = new Set();
    for (const site of rustEmits.get(l.event) ?? []) if (site.keys) for (const k of site.keys) given.add(k);
    for (const e of pageEmits.filter((x) => x.event === l.event)) {
      const k = jsObjectKeys(e.payload);
      if (k) for (const x of k) given.add(x);
    }
    for (const k of keys) {
      if (!given.has(k)) problems.push(`${where(l)} listen(${l.event}):取了载荷的 "${k}",没人给`);
    }
  }
  assert.deepEqual(problems, []);
});
