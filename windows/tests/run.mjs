// `npm test` 的入口:把本目录下所有 *.test.mjs 交给 node --test。
//
// 不在 package.json 里写通配符(`node --test tests/*.test.mjs`):Windows 上 npm 经 cmd 跑脚本,cmd 不展开通配符,
// CI 钉的 Node 20 也不自己展开——本地(Mac)绿、CI 必红(2026-12-25 差一点推上去)。
// 也不写显式文件列表:新增测试文件时容易忘了登记,漏了 = 那份测试静默不跑。
// 目录参数(`node --test tests`)在 Node 26 又是 MODULE_NOT_FOUND。所以自己列。
import { readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";

const dir = dirname(fileURLToPath(import.meta.url));
const files = readdirSync(dir).filter((f) => f.endsWith(".test.mjs")).sort().map((f) => join(dir, f));
if (files.length === 0) {
  console.error("tests/ 下没有 *.test.mjs");
  process.exit(1);
}
const run = spawnSync(process.execPath, ["--test", ...files], { stdio: "inherit" });
process.exit(run.status ?? 1);
