// After each edit or write of a code file: run the project's check and append failures to the tool result the model sees.
// Command: env OPENCODE_CHECK, else the first line of .opencode/check in the project, else detected from the nearest Cargo.toml, go.mod or tsconfig.json above the file, else py_compile for *.py.
import { Plugin } from "@opencode/plugin"
import { spawnSync } from "node:child_process"
import { existsSync, readFileSync } from "node:fs"
import { dirname, isAbsolute, join, relative, resolve } from "node:path"

const CODE = /\.(rs|go|ts|tsx|js|jsx|mjs|py|c|h|cc|cpp|hpp|java|kt|cs|toml)$/
const MAX_LINES = 40

const MARKERS: [string, string][] = [
  ["Cargo.toml", "cargo check --all-targets --quiet --message-format short"],
  ["go.mod", "go vet ./..."],
  ["tsconfig.json", "npx --no-install tsc --noEmit --pretty false"],
]

// returns [command, directory to run it in]
function command(root: string, file: string): [string, string] | undefined {
  if (process.env.OPENCODE_CHECK) return [process.env.OPENCODE_CHECK, root]
  const own = join(root, ".opencode", "check")
  if (existsSync(own)) {
    const c = readFileSync(own, "utf8").split("\n")[0].trim()
    return c ? [c, root] : undefined
  }
  const abs = isAbsolute(file) ? file : resolve(root, file)
  for (let d = dirname(abs); !relative(root, d).startsWith(".."); d = dirname(d)) {
    for (const [marker, cmd] of MARKERS) if (existsSync(join(d, marker))) return [cmd, d]
    if (d === root || d === dirname(d)) break
  }
  if (file.endsWith(".py")) return [`python3 -m py_compile '${abs.replace(/'/g, "'\\''")}'`, root]
  return undefined
}

export default Plugin.define({
  id: "check-after-edit",
  async setup(ctx) {
    await ctx.tool.hook("execute.after", async (e) => {
      if (e.status !== "completed" || !["edit", "write", "patch"].includes(e.tool)) return
      const input = (e.input ?? {}) as Record<string, unknown>
      const file = String(input.path ?? input.filePath ?? input.file ?? "")
      if (e.tool !== "patch" && !CODE.test(file)) return
      const root = ctx.location?.directory ?? process.cwd()
      const found = command(root, file)
      if (!found) return
      const [cmd, dir] = found
      const r = spawnSync("sh", ["-c", cmd], { cwd: dir, encoding: "utf8", timeout: 180_000, maxBuffer: 8 << 20 })
      if (r.status === 0) return
      const out = `${r.stdout ?? ""}${r.stderr ?? ""}`.trim().split("\n")
      const tail = out.slice(-MAX_LINES).join("\n")
      const note = `\n\n[check failed: ${cmd} in ${relative(root, dir) || "."}]${out.length > MAX_LINES ? ` (last ${MAX_LINES} of ${out.length} lines)` : ""}\n${tail}\nFix this before the next file.`
      const c = e.result?.content
      const parts = typeof c === "string" ? [{ type: "text", text: c }] : [...(c ?? [])]
      e.result = { ...e.result, content: [...parts, { type: "text", text: note }] }
    })
  },
})
