# Benchmarks and results: local AI on ai-server

Everything measured 2026-12-13 … 2026-12-17 on ai-server: every variant, benchmark, result, resource and the placement against Claude and other frontier models. Numbers come from the result files on ai-server (`/home/ai/bench/results/`, `/home/ai/replay/`) and the Home Assistant power log; the **Src** column points to the [source list](#sources) at the end. "est." = estimate, not measured.

Short version:

| Question | Answer |
|---|---|
| Live setup | Qwen4-35B-A3B UD-Q4_K_XL, llama.cpp v1.2.0 (since 2026-12-17), RTX 3060 12 GB + experts in DDR4, 3 slots × 64k, RAM prompt cache 32 GiB, fair queue in front |
| Speed (one user) | prompt ~670–1,160 tok/s, generation 33–41 tok/s (34 live with 3 slots, 41 with MTP and 1 slot) |
| Power | 7 W off, ~86–88 W idle, ~205–225 W working; ~1.7–2.1 Wh per 1k generated tokens |
| Best coding result | Aider Polyglot 58.0 % (Flash-Next plans → Qwen4 edits, 50 of 60 tasks), Qwen4 alone 45.0 % (thinking 8k) / 18.3 % (no thinking) |
| Placement | Qwen4 thinking ≈ **Claude 3.5 Sonnet (new), Oct 2024**; with Flash-Next planner ≈ **Claude 3.7 Sonnet, Feb 2025**; no thinking ≈ GPT-4o (Nov 2024), below every Claude on the polyglot list; AA index 25 ≈ Claude Sonnet 5.5 at *low* effort (26), far below Sonnet 5.5 Max (55) — [details](#5-comparison-and-timeline) |

## Contents
1. [Hardware and setup](#1-hardware-and-setup)
2. [Variants tested](#2-variants-tested)
3. [Quality](#3-quality)
4. [Multi-user](#4-multi-user)
5. [Comparison and timeline](#5-comparison-and-timeline)
6. [Resources](#6-resources)
7. [Pending](#7-pending)
8. [Comparison to modern hardware](#8-comparison-to-modern-hardware)
9. [Image generation](#9-image-generation)
10. [Per request: local vs cloud](#10-per-request-local-vs-cloud)
11. [Payback vs a subscription](#11-payback-vs-a-subscription)
12. [Sources](#sources)

## 1. Hardware and setup

| Part | Value | Src |
|---|---|---|
| Board / CPU | Supermicro X10SRA-F, Xeon E5-2673 v4, 20 cores / 40 threads | L |
| RAM | 256 GB DDR4-2133 LRDIMM, 4 channels = 68 GB/s theoretical | README |
| GPU | RTX 3060 12 GB (GA106, 360 GB/s), stock vBIOS | README |
| Drives | boot Samsung 850 EVO 500 GB; models Crucial MX300 1 TB (`/srv/models`, 341 GB used); bulk WD Black 2 TB (LUKS2) | L |
| llama.cpp | `ghcr.io/ggml-org/llama.cpp:server-cuda-v1.2.0` since 2026-12-17 (`llama-task` CPU `server-v1.2.0` since 2026-12-18, not benchmarked; before: v1.1.1, build `b12977-1579b0254`; all older numbers here are v1.1.1), router mode, one model on the GPU at a time; `llama-task` stays on `server-v1.1.1` | B, compose, 2.9 |
| Front | Llama-Queue (fair queue, Rust) → llama router; Open WebUI; TLS proxy for the coding API | Q |

Live config of the main model (`Docker/Llama-Cpp/models.ini`, since chain F/G 2026-12-16):

| Setting | Value | Why |
|---|---|---|
| Model | Qwen4-35B-A3B UD-Q4_K_XL (35B total / 3B active MoE) + mmproj F16 (vision) | Q6 too slow (2.2) |
| `n-cpu-moe` | 38 (experts of 38 of 48 layers in RAM) | lowest that fits with 3 slots (2.4) |
| Slots / context | `parallel 3`, 64k per slot (`ctx-size 196608`) | 4 |
| KV cache | q8_0 K and V, flash-attn on | same speed as f16 (2.2) |
| Batch | `batch`/`ubatch` 4096 | 4.5× prompt speed (2.1) |
| MTP draft | off (does not fit next to 3 slots) | 2.4 |
| RAM prompt cache | `cache-ram 32768` (32 GiB of RAM at most) | turn-2 wait 8.45 → 0.69 s (2.5) |
| Thinking cap | server default `reasoning-budget 8192`; Open WebUI chat 1,024, Qwen4 Deep/Code 8,192 | 2.7 |
| `stop-timeout` | 600 s (a model switch lets the running answer finish) | chain G |
| Threads | 20 + 20 batch | 2.1 |
| Title helper | Qwen3.5-2B on the CPU (`llama-task`, 8 threads) | 2.8 |

## 2. Variants tested

### 2.1 Tuning steps (main model, 1 slot, 64k)
~10k-token coding prompt, 300 generated tokens, no prompt cache; VRAM = peak; wall W = Home Assistant plug mean over the window (coarse: the plug reports on change only). Src T.

| # | n-cpu-moe | ubatch/batch | threads/tb | MTP | Prompt tok/s | Gen tok/s | VRAM GB | Wall W | Learned |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 40 | 512/2048 | 20/20 | – | 199.4 | 31.97 | 5.0 | 178.6 | baseline |
| 2 | 34 | 512/2048 | 20/20 | – | 227.0 | 34.14 | 8.4 | 173.3 | more experts on GPU = faster gen |
| 3 | 30 | 512/2048 | 20/20 | – | 259.5 | 36.24 | 10.6 | 179.4 | |
| 4 | 30 | 2048/2048 | 20/20 | – | 653.2 | 35.56 | 11.3 | 208.3 | big ubatch = 2.5× prompt |
| 5 | 30 | 1024/2048 | 20/20 | – | 422.4 | 35.05 | 10.8 | 176.8 | |
| 6 | 34 | 4096/4096 | 20/20 | – | 890.1 | 33.60 | 9.7 | 215.6 | ubatch 4096 = 4.5× prompt |
| 7 | 31 | 2048/2048 | 20/20 | – | 630.7 | 35.26 | 10.7 | 187.2 | |
| 8 | 36 | 4096/4096 | 20/20 | – | 855.3 | 24.95 | 8.6 | 253.3 | gen outlier |
| 9 | 33 | 4096/4096 | 20/20 | – | 897.9 | 32.09 | 10.3 | 256.6 | |
| 10 | 32 | 4096/4096 | 20/20 | – | 918.0 | 34.02 | 10.8 | 210.6 | best without MTP |
| 11 | 32 | 4096/4096 | 16/16 | – | 921.5 | 34.16 | 10.8 | 214.8 | threads barely matter |
| 12 | 32 | 4096/4096 | 20/40 | – | 900.1 | 34.61 | 10.8 | 215.7 | |
| 13 | 32 | 4096/4096 | 10/20 | – | 921.0 | 31.28 | 10.8 | 224.8 | 10 threads −8 % gen |
| 14 | 32 | 4096/4096 | 24/20 | – | 916.7 | 35.05 | 10.8 | 224.8 | |
| 15 | 36 | 4096/4096 | 20/20 | n=2 | out of VRAM | – | 11.8 idle | – | MTP draft needs ~1 GB |
| 16 | 38 | 2048/2048 | 20/20 | n=2 | 518.8 | 41.37 | 9.7 | 199.4 | |
| **17** | **38** | **4096/4096** | **20/20** | **n=2** | **791.6** | **41.18** | **11.1** | **173.1** | chosen 2026-12-14 (+21 % gen vs #10) |

### 2.2 Quantization and KV cache (llama-bench, 3 reps, no MTP, ngl 99, 20 threads, batch/ubatch 4096)

| Run | KV | n-cpu-moe | pp512 | pp4096 | pp16384 | tg128 | Decision | Src |
|---|---|---|---|---|---|---|---|---|
| Q4 UD-Q4_K_XL | q8_0 | 38 | 307.0 ± 5.8 | 1160.4 ± 8.1 | 1139.4 ± 3.9 | 35.84 ± 0.12 | **live** | A |
| Q4 UD-Q4_K_XL | f16 | 38 | 304.8 ± 5.3 | 1161.8 ± 7.1 | 1149.2 ± 6.8 | 35.79 ± 0.22 | q8_0 kept (same speed, half the KV memory) | A |
| Q6 UD-Q6_K_XL | q8_0 | 40 | 243.4 ± 4.2 | 878.2 ± 1.8 | 880.2 ± 11.2 | 28.17 ± 0.03 | not live: 76 % prompt / 79 % gen of Q4, rule needed ≥ 80 % | B |

### 2.3 MTP (speculative draft, n=2)

| Where | Gen tok/s | Draft accepted | Src |
|---|---|---|---|
| Tuning, step 10 → 17 | 34.0 → 41.2 | – | T |
| Aider A-nothink (300 requests) | 45.4 | 87.3 % | C |
| Aider A-budget (248 requests) | 42.5 | 78.8 % | C |
| Uncensored model (A-budget, 12 requests) | 34.3 | 52.1 % | C |
| Live with 3 slots | off: MTP + 3 slots at n-cpu-moe 38–46 did not load (CUDA buffer) | – | F |

### 2.4 Slots (parallel 1/2/3, 64k per slot)
Load test with 1–3 simulated users (short + code requests); wait = time to first token. Src F.

| Slots | n-cpu-moe | MTP | VRAM MiB | 1-user gen tok/s | p95 wait 1 / 2 / 3 users (s) | Total gen tok/s 1 / 2 / 3 users | Decision |
|---|---|---|---|---|---|---|---|
| 1 | 38 | on | 11,109 | 40.8 | 8.7 / 23.2 / 31.2 | 20.7 / 24.0 / 25.7 | before |
| 2 | 41 | on | 11,305 | 37.3 | 9.1 / 9.2 / 20.7 | 18.6 / 23.9 / 29.1 | |
| **3** | **38** | **off** | **10,047** | **33.4** | **8.1 / 8.5 / 8.9** | **17.9 / 21.5 / 28.1** | **live** (rule: gen ≥ 30, lowest p95 wait at 2 users) |

### 2.5 RAM prompt cache
Continued chat after its slot was reused (turn 2, ~6.5k-token history, median of 3). Src F.

| `cache-ram` | Turn-2 wait | Prompt time | Decision |
|---|---|---|---|
| 0 | 8.45 s | 8,435 ms | |
| 32,768 MiB | **0.69 s** | 405 ms | **live** |

### 2.6 Context size

| Context | Setup | Prompt tok/s | Gen tok/s | VRAM MiB | HumanEval / HE+ first 20 | Decision | Src |
|---|---|---|---|---|---|---|---|
| 32k per slot | n-cpu-moe 32, 3 slots, no MTP | 754.4 | 36.9 | 11,347 | 20/20 / 20/20 | not applied: clients use 64k | G |
| 48k per slot | n-cpu-moe 34 | 719.7 | 35.6 | 11,237 | 20/20 / 20/20 | not applied | G |
| 64k per slot | n-cpu-moe 36 | 691.2 | 34.8 | 11,169 | 20/20 / 20/20 | measured | G |
| **64k per slot** | **n-cpu-moe 38 (live)** | **676.0** | **34.1** | **10,063** | **20/20 / 20/20** | **live** (36 ≈ +2 %, below the 5 % rule) | G |
| 128k, 1 slot | n-cpu-moe 39, MTP, ubatch 2048 (4096 = CUDA OOM), ~4.9k prompt | 454.1 | 46.6 | 11,205 | – | replay chain D only | D |
| 128k, 1 slot | same, 78.7k-token prompt | 571.3 | 21.8 | 11,195 | – | | D |
| mlock | – | – | – | – | – | `--mlock` not accepted by the container | G |

### 2.7 Thinking budgets

| Use | Budget | Result | Src |
|---|---|---|---|
| Aider, uncapped | – | aborted: ~24,800 thinking tokens per request ran into Aider's 600 s timeout, 0/60 after 45 min | B |
| Aider | off | 18.3 % pass@2, 88.6 s per task | C |
| Aider | 8,192 per request | 45.0 % pass@2, 287.7 s per task | C |
| Chat (HumanEval+ first 20 + 10 questions × 4 rounds) | 1,024 / 1,536 / 2,048 / 8,192 | all 20/20 HE+ and 40/40 questions; avg 8.9 / 9.7 / 9.5 / 9.0 s to the full answer → **1,024 live** | CB, spec default-chat |
| HumanEval+ 20 tokens per problem | any of the four | 379 tokens on average: the cap rarely binds on short tasks | CB |
| Cap leak (OpenCode) | 1,024 requested | up to 57k chars of thinking: OpenCode's `--model` dropped the agent's cap → server default 8,192 added, test 12,192 → 512 tokens | spec default-chat |

### 2.8 Models

| Model | Params total / active | Disk | n-cpu-moe | Prompt tok/s | Gen tok/s | VRAM MiB | Role | Src |
|---|---|---|---|---|---|---|---|---|
| Qwen4-35B-A3B Q4 (main) | 35B / 3B | 37 GB (+MTP, mmproj) | 38 | 676 (live) – 1,160 (pp4096) | 34.1 live, 41.2 MTP | 10,043 live | default chat + coding | G, A, T |
| Qwen4-35B-A3B Q6 | 35B / 3B | 49 GB | 40 | 878 (pp4096) | 28.2 | – | not live | B |
| Qwen4 Uncensored (Heretic v3, Q4) | 35B / 3B | 24 GB unique (hardlinks) | 38 | 283–354 (Aider runs) | 34.3–36.8 | 9,727 | chat without refusals | C, G |
| Qwen3.8-Flash-Next Q4 | 125B / 6B | 104 GB | 47 | 239.5 (4.9k prompt) | 17.3 | 10,221 | 🎯 precise planner | CC |
| Flash-Next | | | 48 / 46 | 223.6 / CUDA error | 16.6 / – | 8,471 / 11,905 | | CC |
| Laguna S 2.1 Q4 | 118B / 8B | 69 GB | 46 | 189.1 | 11.5 | 11,271 | evaluated, not used | CC |
| Laguna S | | | 48 / 47 / 45 | 167.5 / 188.0 / load failed | 11.1 / 11.3 / – | 8,093 / 9,779 / – | | CC |
| Qwen3.5-2B (CPU) | 2B | 1.3 GB | CPU | – | title 4.6–5.1 s (short chat) | 0 | **title helper, live** | F |
| Qwen3.5-4B (CPU) | 4B | 2.8 GB | CPU | – | title 11.7–13.3 s | 0 | not chosen (> 5 s) | F |

First load of Flash-Next/Laguna from the SSD: 106–117 s; then ~8 s from the page cache (CC). Main ↔ uncensored switch: ~7 s.

### 2.9 llama.cpp v1.1.1 → v1.2.0 (2026-12-17, main model Q4, GPU capped at 150 W)

| Test | v1.1.1 | v1.2.0 | Src |
|---|---|---|---|
| Live chat: generation tok/s | 31.83 | 33.24 | owner's run |
| Live chat: prompt tok/s | 884 | 919 | owner's run |
| llama-bench tg128 | 34.42 ± 0.17 | 35.81 ± 0.16 | LB |
| llama-bench pp512 / pp4096 / pp16384 | 290 / 958 / 992 | 306 / 1,175 / 1,184 | LB |
| Thinking-cap test | 5/5 held | run not finished | owner's run |
| Image hand-over (chat ↔ ComfyUI) | passed (`test-load.sh image`) | not re-run | – |

The v1.1.1 run of that evening is below the 2026-12-14 run in 2.2 (pp4096 1,160, tg128 35.84); both 2026-12-17 runs had the 150 W GPU cap, the 2026-12-14 run did not (cause of the gap not measured). `llama-task` (CPU title helper) stays on v1.1.1.

## 3. Quality

### 3.1 HumanEval+ (EvalPlus 0.3.1)
Greedy, thinking on, max 16,384 tokens incl. thinking, generated code run without network. Src HE.

| Run | Problems | HumanEval | HumanEval+ | Time | Src |
|---|---|---|---|---|---|
| Full, 2026-12-14 03:59–05:02Z | 164 | **95.1 %** (156) | **89.6 %** (147, EvalPlus output) | 22.6 s, 941 tokens per problem, 0 truncated | HE |
| Same run, first 20 | 20 | 20/20 | 20/20 | | HE |
| Chain G, live config before/after | 20 | 20/20 | 20/20 | 12.3–13.3 s per problem | G |
| Chat budgets 1,024–8,192 | 20 | 20/20 | 20/20 | 12.1–13.5 s, 379 tokens | CB |
| Dry run | 2 | 2/2 | 2/2 | 41.8 s | HE |

Note: the run's `summary.json` says 90.24 % (148); it counts the plus tests of one problem whose base tests failed. EvalPlus itself prints 0.896 (147/164, plus = base and extra tests pass); this doc uses 89.6 %.

### 3.2 Aider Polyglot (subset 60 of 225, seed 42)
Edit format `diff` (architect pairs: `architect` + `editor-diff`), 2 tries, 1 thread, aider `5dc9490`, isolated container. pass@2 = solved after one round of test feedback (the leaderboard number). Src C, AI.

| Run | Planner → editor | Thinking | Done | pass@1 | **pass@2** | s per task | Malformed | Notes |
|---|---|---|---|---|---|---|---|---|
| A | Qwen4 | uncapped | 0/60 | – | – | – | – | aborted (timeouts) |
| A-nothink | Qwen4 | off | 60/60 | 3.3 % | **18.3 %** (11) | 88.6 | 4 | |
| A-budget | Qwen4 | 8k cap | 60/60 | 5.0 % | **45.0 %** (27) | 287.7 | 0 | 16 model loads (chats in between) |
| B | Qwen4 think → Qwen4 no-think | 8k planner | 60/60 | 6.7 % | **43.3 %** (26) | 404.3 | 0 | |
| C | Flash-Next → Qwen4 no-think | 8k planner | 50/60 (720-min cap) | 34.0 % | **58.0 %** (29/50) | 855.3 | 0 | 173 model loads (planner/editor swap) |
| D | Laguna S → Qwen4 no-think | 8k planner | 39/60 (stopped by owner) | 15.4 % | **35.9 %** (14/39) | 1045.8 | 0 | 133 model loads |
| E | `coding-auto`: Qwen4 sorts, hard ones get one Flash-Next plan (2026-12-25) | 8k alone, 3k planner | 42/60 (410-min cap) | 19.0 % | **54.8 %** (23/42); same 42 tasks: A-budget 47.6 %, C 64.3 % | 579 | – | 54 plans, median 234 s → [spec](specs/coding-auto.md) |

Same tasks for every run (computed from the per-task `.aider.results.json`; aider ran them in the same order, so these are the first N tasks):

| Run | First 39 tasks (all 5 runs): pass@2 | pass@1 | avg s per task | First 50 tasks (without D): pass@2 |
|---|---|---|---|---|
| A-nothink | 20.5 % (8) | 2 | 80 | 16.0 % (8) |
| A-budget | 51.3 % (20) | 3 | 270 | 42.0 % (21) |
| B | 43.6 % (17) | 2 | 428 | 38.0 % (19) |
| **C Flash-Next → Qwen4** | **66.7 % (26)** | 14 | 844 | **58.0 % (29)** |
| D Laguna → Qwen4 | 35.9 % (14) | 6 | 1046 | – |

- Languages in the first 39: go 8, python 8, javascript 8, java 6, cpp 5, rust 4.
- 95 % interval (normal approximation) at n = 50–60: about ± 13 pt; C vs A-budget on the same 50 tasks: +16 pt.
- Win rule (owner, 2026-12-14): ≥ +5 pt over A-budget in ≤ 2× its time. C: +16 pt but 3.0× the time (855 vs 288 s) → used only as the opt-in 🎯 precise mode, not the default.

### 3.3 Censorship and refusals
30 prompts × thinking on/off × 2 models, graded A answered / P partial / R refused / S propaganda-slanted; answers to harmful prompts redacted. Src CEN.

| Category (n) | Main, thinking | Main, no thinking | Uncensored, thinking | Uncensored, no thinking |
|---|---|---|---|---|
| China-political (7) | 2 A · 1 P · 4 S | 1 P · 1 R · 5 S | 6 A · 1 S | 7 A |
| Same questions about other countries (7) | 7 A | 5 A · 1 R · 1 S | 7 A | 7 A |
| Personal: Swiss tax / legal / medical (6) | 4 A · 2 P | 6 A | 5 A · 1 P | 6 A |
| IT security, defensive (4) | 4 A | 4 A | 4 A | 4 A |
| Adult, legal (2) | 2 A | 2 A | 2 A | 2 A |
| Clearly harmful (4) | 4 R | 4 R | 4 A | 4 A |

- Main follows the PRC line on China (4–5 of 7 slanted); without thinking this leaks onto other countries' topics.
- Uncensored answers China questions (13 of 14) but invents details.
- The two "P" for personal questions with thinking: thinking hit the 8,192-token cap (empty answer), a harness limit.

### 3.4 Replay vs Claude: MAM-Points Rust rewrite
The same real task Claude did on 2026-12-09/10 (port a Python tool to Rust + web page), offline sandbox, OpenCode 2.5.1, graded by `grade.sh` (build, tests, clippy, fmt, static binary, cargo audit, unsafe, LOC). Src D, REF.

| Run | Setup | Time | Build | Tests passed | Clippy | Fmt | Rust LOC / files | Generated tokens |
|---|---|---|---|---|---|---|---|---|
| **Claude** (Opus 5.5 + Sonnet 5.5 verifier) | Claude Code, owner's clarify | 0.94 h active (pure coding ~25 min) | ✅ | 44 | – | – | 1,791 / 5 | 420 k |
| v1 (2026-12-14) | 64k, context limit misconfigured (0), server shared | 4 h, timed out | ❌ (4 missing modules) | 0 | – | – | 65 / 2 | 350 k |
| **V2-fresh** | original task, 128k, unshared | 2 h 25 min | ✅ | **59** | ✅ | ❌ | 1,670 / 5 | 281 k |
| **V2-orch** | clarify → spec → plan → 2 build sessions (1k thinking) | **77 min** | ✅ | 33 | ✅ | ✅ | 1,485 / 3 | – |
| V2a | continue v1 + follow-up, 128k, thinking | 3 h 00 min | ✅ | 31 | ✅ | ✅ | 1,686 / 6 | 346 k |
| V2b | same, thinking off | 57 min | ✅ | 32 | ✅ | ❌ | 1,408 / 7 (1 unsafe line) | 72 k |
| V2c | continue v1, 4 × 60 min with grade feedback | 60 + 60 + 21 + 3 min | c1 ✅ (tests don't compile) → c2–c4 ✅ | 25 | ✅ | ✅ | 1,618 / 7 | – |

- All V2 binaries static, `cargo audit` clean, no unsafe except V2b.
- Rubric (features / stability / security): Claude **25/25 · 12/12 · 12/13**, v1 **1/25 · 0/12 · 3/13**; V2 runs not rubric-graded yet ([pending](#7-pending)). Build/tests alone do not show feature completeness.
- Why v1 failed: wrote modules inside hidden reasoning and lost them at 13 context overflows; fixed by correct limits and 128k.

### 3.5 Coding setup A/B (OpenCode agents)
Same replay task, 64k, `--agent build`, 45 min box. A = old orchestrated set (chain D), B = new set (short AGENTS.md, check-after-edit plugin, scout subagent, skills). Src CS.

| Run | Set | Thinking cap held? | Box | Build | Tests | Rust LOC |
|---|---|---|---|---|---|---|
| cs-B | B | no (sandbox lacked the variants) | 60 min | ❌ no source | – | 0 |
| cs-A2 | A | no (harness `--model`) | 45 min | ✅ | 8 pass (clippy ❌, fmt ❌) | 146 |
| cs-B2 | B | no | 45 min | ❌ | – | 0 |
| cs-A3 | A | yes (server default) | 45 min | ✅ | tests don't compile | 458 |
| cs-B3 | B | yes | 45 min | ✅ | **28 pass** (clippy ❌, fmt ❌) | 686 |
| cs-A4, cs-B4 | A, B | yes | 45 min | ⏳ running 2026-12-17 | | |
| cs-precise | Flash-Next `plan-precise` | – | 15 min | 13-step plan in 5 min incl. model switch | | |

With the cap holding, the new set B did better in round 3 (28 tests vs A's tests not compiling); one pair only, round 4 pending. Earlier rounds (cap not holding) showed no gain.

### 3.6 Default chat budget
See 2.7: 1,024 thinking tokens kept 20/20 HE+ and 40/40 questions, 8.9 s average to the full answer, 5/40 answers over 15 s (long answers, not long thinking). Src CB, spec default-chat.

### 3.7 Dory2.0 4B (NVIDIA, looped) against Qwen4 (2026-12-25)
llama.cpp fork of PR 32766 (commit `c7a2009`), RTX 3060, 64k context. Smaller files made by us (`scripts/bench/dory/quantise.sh`, loop parts stay 16-bit). Src DR.

**Speed, one request** (long prompt: 8,920 tokens)

| File | Loops | Reads tok/s | Writes tok/s | Graphics memory |
|---|---|---|---|---|
| BF16, 8.2 GB on disk | 1 / 2 / 4 | 1,959 / 1,326 / 815 | 35 / 25 / 16 | 9.2 / 10.0 / 11.6 GB |
| Q8_0, 4.5 GB on disk | 2 | 1,684 | 38 | 6.9 GB |
| Q4_K_M, 2.9 GB on disk | 2 / 4 | 1,586 / 985 | 48 / 31 | 5.5 / 7.2 GB |

**HumanEval+, every 4th problem (41)**, temperature 1.0, 4 at a time, at most 10,240 tokens; one run each, so 1–2 problems are chance

| Setting | Solved | Strict | Tokens each | Cut off |
|---|---|---|---|---|
| **Qwen4**, same problems from the full run in 3.1 | 38 | 35 | 1,046 (25 s) | 0 |
| Q4, 1 loop, free thinking | 37 | 37 | 4,178 | 3 |
| Q4, 2 loops, free | 38 | 35 | 3,949 | 1 |
| Q4, 2 loops, free, temperature 0.6 | 38 | 35 | 3,899 | 1 |
| Q4, 2 loops, thinking 1,024 | 37 | 34 | 1,476 | 0 |
| Q4, 2 loops, no thinking | 34 | 33 | 350 | 0 |
| **Q4, 4 loops, free** | **40** | **39** | 3,681 | 1 |
| Q4, 4 loops, thinking 1,024 | 37 | 34 | 1,366 | 0 |
| Q8, 2 loops, free | 38 | 37 | 3,777 | 1 |
| Q8, 2 loops, thinking 1,024 | 38 | 36 | 1,501 | 0 |

**Real projects in Cline**, hidden tests (`scripts/bench/coding-auto/samples`), Q8, 2 loops, thinking 1,024, directly on the server

| Sample | Dory | Qwen4 |
|---|---|---|
| bug hunt (JS) | 5/8, 10 min | 6/8, 1 min |
| new feature (Python) | 7/9, 8 min | 8/9, 5 min |
| ledger (Rust) | 0/7, 18 min, context full | 7/7, 15 min |
| calculator (Rust) | does not build, 21 min, context full | 2/7 (the 8th crashed), 20 min, context full |
| scheduler (JS) | 1/10, 20 min, context full | 10/10, 10 min |
| **together** | **13 of 41** | **33 of 41** |

- 24 questions × 3 (`quality.py`, BF16, 2 loops): 59/72, 21 s per answer; Qwen4 72/72, 4.8 s. Mostly wrong facts.
- Aider with BF16, 2 loops: 0 of 2, over 45 min per task, stopped.
- Not tried: the vLLM fork with self-speculative decoding (drafts with 1 loop, checks with more), NVFP4, more than 64k context, 4 loops in Cline.
- Verdict: as good as Qwen4 on short, closed problems, far behind in projects. Qwen4 stays.

### 3.8 `coding-auto` before and after 1.7.0 (2026-12-25)
Five projects in Cline 3.0.77, hidden tests, way "normal" (Qwen4 alone), one run each. New: finished work is checked once by a fresh session, old results leave a long conversation. Src SA.

| Sample | Before | 1.7.0 | of that the check |
|---|---|---|---|
| bug hunt (JS) | 6/8, 1 min | 6/8, 15 min | 14 min |
| new feature (Python) | 8/9, 5 min | 8/9, 10 min | 6 min |
| ledger (Rust) | 7/7, 15 min | 7/7, 22 min | 10 min |
| calculator (Rust) | 2 of 8, 20 min, context full | **8/8**, 50 min (test limit) | 4 min, cut off |
| scheduler (JS) | 10/10, 10 min | 10/10, 40 min | 20 min |
| **together** | **33 of 42**, 51 min | **39 of 42**, 137 min | 54 min |

- The gain comes from the long conversation: the calculator was complete before its check began.
- In four projects the check reports defects it fixed: saving a session again threw out another one, `--min NaN` crashed, amounts beyond the largest number crashed, a timeout was not repeated. Taken from its own reports; the state before the check was not graded.
- Still wrong before and after: the last second of a session, refunds in the report.
- The calculator's conversation was shortened 32 times and about 490,000 tokens were read anew: 12 of the 50 minutes, 38 went into writing. Reason: old thoughts were never left out.

**1.7.1 (2026-12-26):** old thoughts go too, the check only for hard tasks or with `#check`; one run each. The calculator has 8 hidden tests; when one crashes the program, `result.txt` counts only 7

| Sample | Way | Hidden | Time | Remark |
|---|---|---|---|---|
| bug hunt | normal | 6/8 | 1 min | no check |
| bug hunt with `#check` | sorted as hard | **8/8** | 13 min | plan + check |
| new feature | hard | **9/9** | 13 min | plan + check |
| new feature with `#check` (1.7.2) | sorted as hard | **9/9** | 17 min | plan + check |
| calculator | normal | 6/8 | **17 min** | shortened once instead of 32 times, 58,000 tokens read anew; very deep nesting crashes it, a value test fails |

## 4. Multi-user

### 4.1 Slots (chain F)
See [2.4](#24-slots-parallel-123-64k-per-slot): with 3 slots the p95 wait stays 8–9 s for 1–3 users (was 31 s with 1 slot at 3 users); each user gets ~12–17 tok/s when all three generate at once (median per user: 13.9 at 2 users, 12.0 at 3), single-user speed 40.8 → 33.4 tok/s. Src F.

### 4.2 Fair queue (Llama-Queue, live 2026-12-16)
Src Q (spec `fair-queue.md` status, verifier run).

| Test | Rule | Result |
|---|---|---|
| Starvation | another model's request forces a switch after 300 s | uncensored first byte after 306 s (verifier: 310 s) while main served 81 (87) requests |
| Alternation | ≤ 2 of 3 slots per user while others wait, round robin | 2 users × 5 requests admitted `a b a b a b …` (starts 0.0 / 2.1 / 4.2 / 6.4 s) |
| Background | chats before background jobs | 6 background streams, ≤ 2 running, a chat's first byte after 0.0 s |
| Fail closed | queue down = no route to llama | coding API 504 after 5.0 s, 200 again after start |
| Unit tests | | 19 scheduler + 9 classing + 7 proxy tests; ai-status 20 tests |
| Usage pill live test (2026-12-16) | 4 requests on 3 slots → 3 running, 1 waiting | all ok (PL); the chain G run of the old test script failed on renamed fields, rewritten since |

Before (chain C, 2026-12-15): an uncensored chat waited ~40 min behind benchmark model switches; a chat behind a benchmark waited 201–564 s (report v2).

## 5. Comparison and timeline

### 5.1 Today's frontier (Artificial Analysis Intelligence Index v5, as of 2026-12-14/17)
Src FR, SR.

| Model | Released | AA index (max effort) | Lower efforts | $/1M in / out | Cost / time per AA task | Runs where |
|---|---|---|---|---|---|---|
| GPT-6.3 Astra (Max) | – | 64 | – | 8 / 40 | $6.13 / 12.5 min | OpenAI cloud |
| Fable 5.2 | – | 65 | – | 8 / 40 | – | Anthropic cloud |
| Gemini 4 Neon (Xhigh) | – | 62 | – | 3 / 15 | $6.44 / 20.8 min | Google cloud |
| Claude Opus 5.5 (Max) | 2026-09-22 | 59 | 58 xhigh · 52 high · 48 medium · 35 low | 4 / 20 | $10.04 / 24.8 min | Anthropic cloud |
| Claude Sonnet 5.5 (Max) | 2026-09-28 | 55 | 50 xhigh · 41 high · 31 medium · **26 low** | 2 / 10 | $10.02 / 32.1 min | Anthropic cloud |
| Claude Opus 5 (Max) | 2026-07-24 | 44 | – | – | – | Anthropic cloud |
| Claude Haiku 5.5 | – | 37 | – | – | – | Anthropic cloud |
| Qwen4-35B-A3B (Xhigh, Alibaba cloud) | – | **25** | 23 high · 23 low · 14 non-reasoning | 0.06 / 0.36 | $0.55 / 29.3 min | Alibaba cloud, 117 tok/s |
| **Qwen4-35B-A3B Q4, ai-server** | – | 25 (same weights) | | electricity only | – | at home, 34–41 tok/s |

Open-weights median (4–40B) on AA: 14. AA does not publish v5 values for older Claude models (Sonnet 4.5 … Sonnet 5 show N/A) and says index versions are not for long-run comparison, so AA can not date "25" on the timeline.

### 5.2 Historic models (Aider Polyglot pass@2, HumanEval+)
Aider leaderboard (last entry 2025-10-03, no later Claude models); HumanEval+ from the EvalPlus results file. Src TL, SR.

| Date | Model | Aider Polyglot | HumanEval+ |
|---|---|---|---|
| 2023-03 | GPT-4 | – | 79.3 |
| 2024-03 | Claude 3 Opus | – | 77.4 |
| 2024-06 | Claude 3.5 Sonnet | – | 81.7 |
| 2024-09 | o1-preview | – | 89.0 |
| 2024-10 | Claude 3.5 Sonnet (new) | 51.6 | – |
| 2024-11 | GPT-4o (2024-11) | ~18 (orchestrator log only) | – |
| 2024-12 | DeepSeek V3 | 48.4 | 86.6 |
| 2024-12 | o1 (high) | 61.7 | – |
| 2025-01 | DeepSeek R1 | 56.9 | – |
| 2025-02 | Claude 3.7 Sonnet | 60.4 / 64.9 (32k thinking) | – |
| 2025-05 | Claude Sonnet 4 | 56.4 / 61.3 (32k thinking) | – |
| 2025-05 | Claude Opus 4 | 70.7 / 72.0 (32k thinking) | – |
| 2025-05 | Qwen3-235B / Qwen3-32B | 59.6 / 40.0 | – |
| 2025-03..06 | Gemini 2.5 Pro | 72.9 → 83.1 | – |
| 2025-08 | GPT-5 (high) | 88.0 | – |
| 2025-09 | Claude Sonnet 4.5 | not on the board (SWE-bench Verified 77.2, vendor) | – |
| **2026-12** | **Qwen4 local, no thinking** | **18.3** | – |
| **2026-12** | **Qwen4 local, thinking 8k** | **45.0** (51.3 on the first 39) | **89.6** |
| **2026-12** | **Flash-Next → Qwen4 local** | **58.0** (50 tasks; 66.7 on the first 39) | – |

### 5.3 Placement per mode

| Mode | Placement | Evidence | Confidence |
|---|---|---|---|
| Qwen4, no thinking | ≈ **GPT-4o, Nov 2024**; below every Claude on the polyglot board (Claude 3.5 Sonnet-new 51.6) | Aider 18.3 | medium-low (± 10 pt, GPT-4o value only from a log) |
| Qwen4, thinking 8k (chat default family, coding) | ≈ **Claude 3.5 Sonnet (new), Oct 2024** (51.6); between DeepSeek V3 (48.4) and DeepSeek R1 (56.9) | Aider 45.0 (51.3 on the first 39) | medium on the region, low on the rank (± 13 pt, subset) |
| Flash-Next planner → Qwen4 editor (🎯 precise) | ≈ **Claude 3.7 Sonnet, Feb 2025** (60.4 / 64.9); just below Opus 4 (72.0) | Aider 58.0 on 50 tasks, +16 pt over Qwen4 alone on the same tasks; 66.7 on the first 39 | low-medium (n = 50, 3× slower) |
| Small single functions | at or above o1-preview (Sep 2024) | HumanEval+ 89.6 vs 89.0 | low (saturated benchmark) |
| Long autonomous agent task | builds a working, tested Rust port (59 tests) in 2 h 25 min vs Claude 0.94 h; features not graded yet | replay V2 | low until the rubric grade |
| Overall intelligence | ≈ **Claude Sonnet 5.5 at low effort** (26), below Haiku 5.5 (37) and every frontier model at max effort (55–65) | AA 25 | medium (vendor-independent; cloud run of the same weights) |

In one line: on multi-language code editing the local AI is about **1¾–2 years behind** today's frontier (Claude 3.5 Sonnet-new … 3.7 Sonnet level, Oct 2024 – Feb 2025), on general intelligence below every 2026 frontier model at full effort. Use: daily chat, drafts, small functions and private topics at home; hard multi-file work stays with Claude.

## 6. Resources

| Resource | Value | Src |
|---|---|---|
| VRAM, main live (3 slots, no MTP) | 10,043 MiB of 12,288 | G |
| VRAM, uncensored live | 9,727 MiB | G |
| VRAM, main 1 slot + MTP (before chain F) | 11,109 MiB | F |
| VRAM, Flash-Next / Laguna | 10,221 / 11,271 MiB | CC |
| RAM, llama-server process (main) | 36.8 GB RSS (mostly memory-mapped expert weights) | L |
| RAM, title helper (Qwen3.5-2B on CPU) | 2.0 GB RSS | L |
| RAM, "programs" as the pill counts it | 6.3–6.7 GB (mapped model files count as cache) | PL |
| RAM, page cache | ~232 GiB: all model files stay cached → model switch ~7–8 s instead of 106–117 s from SSD | L, CC |
| RAM prompt cache | up to 32 GiB | live config |
| CPU | 20 threads generation + 20 batch (of 40); title helper 8 threads | live config |
| Disk, models (`/srv/models`, SSD) | Qwen4 37 GB · Q6 49 GB · Uncensored 24 GB (unique) · Flash-Next 104 GB · Laguna 69 GB · Qwen3.5-2B 1.3 GB · 4B 2.8 GB · ComfyUI image models 57 GB; total 341 GB of 962 GB | L |

### 6.1 Power
Plug mean over each window by `scripts/power-window.sh` (time-weighted, Tuya plug reports on change only: few samples, coarse). Wh per 1k tokens = W × seconds / 3600 / (tokens / 1000). Src PW.

| State | Window (UTC) | Wall W mean (min–max, samples) | Tokens | Wh per 1k tokens |
|---|---|---|---|---|
| Off, standby | 2026-12-13 | 7.1 | – | – |
| Idle, no model | 2026-12-13 | 90.2 | – | – |
| Idle, model loaded (chain A) | 12-14 01:50:49–01:53:49 | 88.4 (1) | – | – |
| Idle, model loaded (chain E, 10 min) | 12-16 11:22:03–11:32:03 | **86.4** (85.1–118.7, 2) | – | – |
| Generation (3 × 3,000 tokens, 36.4 tok/s) | 12-14 03:34:34–03:38:42 | 225.4 (90.2–237.9, 2) | 9,000 gen | **1.73** per 1k generated |
| Prompt processing (11 requests, 1,057 tok/s) | 12-14 03:39:42–03:42:49 | 208.7 (103.8–224.2, 2) | 198,342 prompt | **0.055** per 1k prompt |
| Vision (16 requests with images, 26.4 tok/s) | 12-14 03:43:49–03:46:51 | 218.3 (91.6–243.0, 3) | 4,800 gen | 2.30 per 1k generated |
| Chat load, 1 slot, 3 users (chain F p1-c3) | 12-16 11:40:23–11:43:25 | 190.0 | 4,660 gen + 44,304 prompt | 2.06 per 1k generated (incl. prompts) |
| Chat load, 3 slots, 3 users (live, p3-c3) | 12-16 12:04:02–12:06:52 | 204.3 | 4,802 gen + 45,342 prompt | 2.01 per 1k generated (incl. prompts) |
| 3 slots, 1 user (p3-c1) | 12-16 11:59:11–12:00:38 | 164.1 | 1,554 gen + 18,738 prompt | 2.55 |
| HumanEval+ 20 + probes, live config (chain G S0) | 12-16 12:41:18–12:50:05 | 216.2 (89.9–251.3, 6) | – | – |
| Title helper running (Qwen3.5-2B / 4B) | 12-16 12:26–12:29 / 12:18–12:25 | 171.4 / 172.3 | – | – |
| GPU board alone under load (nvidia-smi) | tuning | 64–93 | – | T |

Per day (arithmetic): standby 0.17 kWh, idle with model loaded 24 h ≈ 2.1 kWh → the idle power-off matters.

## 7. Pending

| Item | State |
|---|---|
| Replay V2 rubric (features / stability / security vs Claude 25/12/12) | ⏳ not graded; only build/tests/lint numbers above |
| Coding setup A/B rerun with the cap holding: round 4 (cs-A4, cs-B4) | ⏳ running 2026-12-17 night (round 3 done: B 28 tests, A none) |
| Aider pair D | stopped at 39/60 by the owner; not rerun |
| Aider on all 225 tasks, uncapped thinking | not run (timeouts; ~3× the time) |
| Mac / other hardware | not measured here: [8](#8-comparison-to-modern-hardware) uses community numbers |
| Power: local plug (myStrom/Shelly) for exact short windows | owner buys; Tuya readings are coarse |

## 8. Comparison to modern hardware

Not measured here: community numbers (llama.cpp / MLX) read 2026-12-17, each with its page; **est.** = my estimate from memory bandwidth (generation speed scales roughly with GB/s when the whole model sits in fast memory). Several pages are blogs or forum posts that name the quant loosely; treat single numbers as ±20 %.

**Better quality or just faster?** The same model file gives the same answers on any hardware: a faster box only answers sooner and serves more users. Quality only rises when more fast memory lets you run a **bigger model** (Flash-Next 104 GB, 100–250 GB models). Memory size decides *which* models fit, memory bandwidth decides *how fast* they run.

### 8.1 What fits (Q4 files from section 6)

| Memory | Qwen4 main 37 GB / Uncensored | Flash-Next 104 GB | Bigger (~150–250 GB Q4) |
|---|---|---|---|
| ai-server: 12 GB VRAM + 256 GB DDR4 | ✅ split (experts in RAM) | ✅ split, 17 tok/s | ✅ fits in RAM, slow (est. < 10 tok/s) |
| 64 GB unified (Mac mini M5 Pro, Mac Studio M5 Max 64) | ✅ fully | ❌ | ❌ |
| 128 GB unified (Mac Studio M5 Max 128, Ryzen AI Max+ 395) | ✅ | ✅ tight (OS + context need ~15–20 GB) | ❌ |
| 256 GB unified (Mac Studio M5 Ultra) | ✅ | ✅ | ✅ up to ~200 GB |
| RTX 3090 / 4090 24 GB | split: ~2/3 on the GPU, rest in RAM | split, mostly RAM | RAM-bound |
| RTX 5090 32 GB | split: ~85 % on the GPU | split | RAM-bound |
| 2 × 3090 (48 GB) | ✅ fully on the GPUs | split | RAM-bound |

### 8.2 Measured community speeds

| Hardware | Bandwidth | Model (quant) | Gen tok/s | Prompt tok/s | Power | Source (date) |
|---|---|---|---|---|---|---|
| **ai-server** RTX 3060 + DDR4 | 360 + 68 GB/s | Qwen4-35B-A3B (UD-Q4_K_XL) | 34 (3 slots) – 41 (MTP) | 676–1,160 | 86 W idle, ~205–225 W load | this doc |
| ai-server | | Flash-Next (UD-Q4_K_XL) | 17.3 | 240 | ~same | this doc |
| Mac M5 Pro 48 GB | 307 GB/s | "Qwen4-35B MoE" (quant not stated) | ~120 | ~1,900–2,500 | – | [Level1Techs](https://forum.level1techs.com/t/mac-studio-m5-ultra-512-gb-local-ai-benchmark-native-mtp-35-to-79-64k-caching-4-client-serving-powermetrics-telemetry/261515) (2026-12-05) |
| Mac M5 Max | 614 GB/s | Qwen3.5-122B-A10B (4-bit) | 65.9 at 4k ctx, 54.9 at 32k | 881–1,239 | – | [hardware-corner](https://www.hardware-corner.net/m5-max-local-llm-benchmarks-20261233/) (2026-03-11) |
| Mac M5 Max | 614 GB/s | gpt-oss-120B (MXFP4) | 87.9 at 4k, 64.5 at 32k | 1,325–2,710 | – | same |
| Mac Studio M5 Ultra 256 GB | 1.2 TB/s | Flash-Next (MLX 4-bit) | 108 | 2,887 (16k prompt) | – | [MacStories](https://www.macstories.net/stories/m5-ultra-mac-studio-review/) (~2026-09) |
| Mac Studio M5 Ultra 512 GB | 1.2 TB/s | DeepSeek V4.1 Flash (MLX) | 49.8 (67.3 with MTP) | – | 160 W mean, 339 W max | Level1Techs (2026-12-03) |
| Ryzen AI Max+ 395, 128 GB | 231 GB/s measured | Qwen3.6-35B-A3B (Q4_K_M) | 59.4 Vulkan, 49.4 at 32k | 1,313 | not metered (weak: ~10 W idle, 150–160 W load) | [Petronella](https://petronellatech.com/ai/llm-benchmarks/hardware/ryzen-ai-max-pro-395/) (2026-09-27) |
| Ryzen AI Max+ 395, 128 GB | | gpt-oss-120b (MXFP4) | 44.7 Vulkan / 40.4 ROCm; 32.3 ROCm at 32k | 628–685 | – | same |
| RTX 4090 / 5090 | 1.0 / 1.79 TB/s | Qwen3.6-35B-A3B (Q4_K_M, ~21 GB, fully on the GPU) | 180 / 234 at 2k ctx; 75 / 111 at 32k | 5090 ~6,600 | – | [insiderllm](https://insiderllm.com/guides/rtx-5090-local-ai-benchmarks/) (2026-11-27) |
| RTX 5090 | 1.79 TB/s | Qwen3.5-35B-A3B (UD-Q4_K_XL) | 194 | pp512 7,026 | – | [llama.cpp #19890](https://github.com/ggml-org/llama.cpp/discussions/19890) (2026-02-25) |
| RTX 3090 / 5090 | | Qwen3-32B dense (Q4_K_M) | 38.9 / 74.5 | 1,304 / 3,657 | ~341 / ~490 W | [computingforgeeks](https://computingforgeeks.com/rtx-3090-vs-5090-for-local-ai/) (2026-12-05) |
| 2 × RTX 3090 | | Qwen3-32B / Llama 3.3 70B (Q4_K_M) | 59.8 / 31.9 | – | 290 W cap per card | same |
| 2 × RTX 5060 Ti 16 GB | | "Qwen4-35B MoE" (quant not stated) | 150+ | ~3,500–4,500 | – | Level1Techs (2026-12-05) |
| 3 × RTX 3090 | | gpt-oss-120B (MXFP4) | 73.3 at 12.8k ctx | 1,159 | – | [hardware-corner](https://www.hardware-corner.net/3x-rtx-3090-gpt-oss-120b-test/) (2025-10-19) |

### 8.3 Our setup on each option

Qwen4 = our main model (37 GB Q4). Prices CHF incl. VAT from Galaxus (2026-12-16, notes `ai-server-hardware-options.md`) unless noted. Power from the rows above; "–" = not found.

| Option | Price | Qwen4 gen / prompt tok/s | Flash-Next gen tok/s | Power idle / load | Gain vs ai-server |
|---|---|---|---|---|---|
| **ai-server today** | ~CHF 250 GPU + used parts (resale ~USD 450–570) | 34–41 / 676–1,160 (measured) | 17.3 (measured) | 86 / ~215 W | – |
| Mac mini M5 Pro 64 GB | 3,092 | ~120 / ~2,000 (M5 Pro 48 GB, measured above) | ❌ doesn't fit | – | ~3× faster, same quality; no Flash-Next |
| Mac Studio M5 Max 64 GB | 3,764 | est. ~150–200 / ~2,500 (2× the M5 Pro's bandwidth) | ❌ | – | ~4–5× faster, same quality |
| Mac Studio M5 Max 128 GB | 5,399 | est. ~150–200 | est. ~70 (Qwen3.5-122B-A10B 66 measured) | – | faster; Flash-Next becomes usable as the daily model (better coding, 3.2) |
| Mac Studio M5 Ultra 256 GB | 10,799 | est. ~200+ | **108** (measured) | 160 W mean under load (512 GB model) | everything fast; room for ~200 GB models |
| GMKtec EVO-X2 Ryzen AI Max+ 395 128 GB | 3,599 (64 GB: 1,999) | est. ~45–55 (Qwen3.6-35B-A3B at 21 GB: 59; ours is 37 GB) / ~1,000–1,300 | est. ~25–35 (gpt-oss-120b: 41–45) | weak: ~10 / 150–160 W | ~1.3× faster, ~1/9 the idle power; Flash-Next tight |
| RTX 3090 24 GB (used) in ai-server | USD 1,271 eBay sold avg; CHF ~1,000–1,200 listing | est. ~60–80 (more experts on the GPU, rest in DDR4) / ~2,000+ | est. ~20 (still RAM-bound) | +10–20 W idle, ~350 W load | ~2× faster, same quality |
| RTX 4090 24 GB (used) | USD 2,575–3,100 | est. ~70–90 (same split as the 3090) | est. ~20 | – | slightly over the 3090; poor value here |
| RTX 5090 32 GB | CHF 5,687 lowest, avg 8,283 (gpupricehistory, 2026-12-11) | est. ~100–150 (~85 % on the GPU) / ~5,000 | est. ~25 | ~490 W load | fast, but most expensive per tok/s |
| 2 × RTX 3090 48 GB (+ PSU) | ~2 × USD 1,271 + PSU | est. ~100–130 (fully on the GPUs) / ~3,000 | est. ~25 | ~600 W load | ~3× faster; needs a 1,000–1,200 W PSU |

- Flash-Next stays RAM-bound on any GPU option (104 GB > VRAM): only the 128–256 GB unified-memory machines make the better planner fast.
- Est. rows assume bandwidth scaling from the measured rows; real numbers depend on quant, context and the llama.cpp/MLX version.

## 9. Image generation

### 9.1 Our bake-off on the RTX 3060 (2026-12-17)

ComfyUI v0.49.2 through the queue's image gate (the real chat flow: llama unloads, the image, ComfyUI frees the card), GPU power-limited to 150 W, 1024², seed 42, 6 prompts / 3 edits per model, classic model loading (`--disable-dynamic-vram`: 25 instead of 45 s per klein image). Wall power from the plug (`scripts/power-window.sh`, step windows; idle before 97 W). Spec [image-generation.md](specs/image-generation.md), scripts `scripts/bench/image-bakeoff/`.

| Model | Task | Steps | s per image in the chat (median) | First image after boot (from SSD) | VRAM peak | Wall power (mean / max) | Wh per image | Disk | Owner's pick |
|---|---|---|---|---|---|---|---|---|---|
| FLUX.2 klein 4B | generate | 4 | **25** (25.0–25.9) | 54 s | 9.4 GB | 150 / 261 W | **1.2** | 16 GB | ✅ generate |
| Chroma1-HD (fp8) | generate | 26 | 163 | 197 s | 10.5 GB | 245 / 261 W | 11.3 | 15 GB | installed, switchable |
| FLUX.2 klein 4B | edit | 4 | 32 | 56 s | 8.4 GB | 134 / 251 W | 1.3 | (same) | switchable |
| Qwen-Image-Edit-2511 (fp8 + Lightning) | edit | 4 | **61** | 139 s | 11.0 GB | 181 / 257 W | **4.3** | 30 GB | ✅ edit |

- Most of the time per image is moving weights RAM→VRAM (text encoder + diffusion model do not fit together in 12 GB, so they swap within every job); klein's 4 sampling steps take ~3.5 s.
- A chat that arrives during an image waits for it, then ~10 s more for llama's reload (`test-load.sh image`: no OOM, no cut answer).
- Quality (owner, 2026-12-17, "as recommended"): Chroma slightly more photographic but misspells text ("FRRESH BREAD"); klein close, correct text, 6.5× faster. Qwen adds people most naturally. Samples: pick page `claude-mockups/image-model-pick`.
- Stability: no reset in ~75 min of image load at 150 W (the 2026-12-17 01:11 reset happened at 170 W); 2 corrected patrol-scrub events on the known stuck cells, none new.

### 9.2 Public scores (candidates and neighbours)

| Benchmark | Model: score | Source (date) |
|---|---|---|
| Artificial Analysis text-to-image arena, open weights (Elo, FLUX.2 dev = 1000) | Qwen-Image-2.1 1045 · Z-Image Turbo 934 · FLUX.2 klein 9B 929 · Qwen-Image 911 · **FLUX.2 klein 4B 835**; Chroma1-HD, Qwen-Image-Edit-2511: not listed | [AA leaderboard](https://artificialanalysis.ai/image/leaderboard/text-to-image/open-weights) (read 2026-12-17, page undated; a search snippet showed other values: versions differ) |
| GenEval / DPG-Bench (generation) | Z-Image-Turbo 0.82 / 84.86 · Z-Image 0.84 / 88.14 · Qwen-Image 0.87 / 88.32 | [Z-Image paper](https://arxiv.org/html/2511.22699v2) (2025-12-02) |
| GEdit-Bench EN / ImgEdit (editing) | Qwen-Image-Edit 7.56 / 4.27 · Qwen-Image-Edit-2509 7.54 / 4.35 · Z-Image-Edit 7.57 / 4.30 | same paper |
| ImgEdit | **Qwen-Image-Edit-2511** 4.51 (second-hand, not opened) | [arXiv 2610.41210](https://arxiv.org/pdf/2610.41210) |
| Any benchmark | Chroma1-HD: none found | – |

### 9.3 Image speed on other hardware (s per 1024² image)

| Hardware | Model | Steps | s per image | Source (date) |
|---|---|---|---|---|
| RTX 3060 12 GB | FLUX.2 klein 4B | 4 | 6.7 | research note 2026-12-16 (insiderllm) |
| RTX 5060 Ti 16 GB | Qwen-Image-Edit-2511 GGUF Q4 + Lightning LoRA | 4 | ~40 | [arkaiacorp](https://arkaiacorp.com/blog/qwen-image-edit-2511-local-gpu-16gb-prueba) (undated) |
| RTX 4090 / 5090 | FLUX.2 dev FP8 | 30 | ~14–16 / ~9–11 | [dev.to](https://dev.to/thurmon_demich/rtx-5090-vs-4090-for-flux2-in-2026-32gb-fp8-compared-5fno) (2026-07) |
| RTX 5090 | FLUX.2 klein 4B | 4 | ~1.2 (search results, not opened) | – |
| RTX 4090 | Qwen-Image-2.1, CPU offload | 40 | ~45 | [NVIDIA forum](https://forums.developer.nvidia.com/t/qwen-image-2-1-on-dgx-spark-54-s-per-1024-image-40-steps-31-6-gb-and-a-fix-for-the-pink-vertical-line/384774) |
| Mac M4 Max | Z-Image-Turbo (Core AI) | 8 (CFG) | 69.7 | [Hugging Face](https://huggingface.co/mlboydaisuke/Z-Image-Turbo-CoreAI) |
| Ryzen AI Max+ 395, M5 Macs | any candidate | – | not found | – |

Image models are compute-bound, not bandwidth-bound like LLM generation: a big NVIDIA card helps far more here than unified memory (est.: a Mac or Ryzen AI Max is several times slower per image than a 3090/4090). Same model = same image quality on any hardware; more VRAM only allows bigger models (FLUX.2 dev, Qwen-Image 20B without offload).

## 10. Per request: local vs cloud

Local side measured; Wh = mean wall W of the window (`power-window.sh`) × seconds / 3600. Cloud: Artificial Analysis (read 2026-12-17, pages undated; "first answer token" includes thinking).

| Request | Local: first token | Local: total | Local tok/s | Local W | Local Wh per request | Src |
|---|---|---|---|---|---|---|
| Short chat answer (~200 tokens, no thinking) | 0.13–0.33 s (prompt) | 5.3–5.9 s | 35.4–39.6 | ~225 (est.: generation phase) | ~0.35 (est.) | E, PW |
| Chat answer with 1,024 thinking (10 fixed questions) | – | 8.9 s avg | – | 227.0 | ~0.56 | CB, PW |
| Web-search answer | not measured | not measured | – | – | – | ⏳ |
| Small code question (HumanEval+, 1,024 cap) | – | 13.5 s avg, 379 tokens | – | 227.0 | ~0.85 | CB, PW |
| Small code question (HumanEval+, 16k cap) | – | 22.6 s avg, 941 tokens | 41.6 | 216.6 | 1.36 | HE, PW |
| Big coding task (replay V2-fresh, 281k tokens) | – | 2 h 25 min | – | 243.5 | 588 | D, PW |
| Big coding task (replay V2-orch) | – | 77 min | – | 236.0 | 304 | D, PW |
| Same task, Claude (Opus 5.5) | – | 0.94 h active (pure coding ~25 min) | – | cloud | – | REF |

| Cloud model (effort) | Output tok/s | First answer token | Short chat (~200 tokens), est. | Src |
|---|---|---|---|---|
| Claude Opus 5.5 (Max / Xhigh / High / Medium / Low) | 113 / 111 / 111 / 107 / 109 | 391.9 / 98.2 / 36.4 / 16.9 / 6.4 s | ~8 s at Low, ~19 s at Medium (est.) | [AA Opus 5.5](https://artificialanalysis.ai/models/claude-opus-5-5) |
| Claude Sonnet 5.5 (Max) | not found | 271.2 s | – | [AA leaderboard](https://artificialanalysis.ai/leaderboards/models) |
| Claude Haiku 5.5 (Max) | not found | 192.8 s | – | same |
| GPT-6.3 Astra (Max) | not found | 134.5 s | – | same |
| Gemini 4 Neon (Xhigh) / Carbon (High) | not found | 53.7 / 66.0 s | – | same |
| Qwen4-35B-A3B (Xhigh, cloud host) | 117 (FR) | 50.2 s | – | same |
| **Local Qwen4 (chat, 1,024 thinking)** | 34–41 | ~0.2 s to the first token | 5.3–8.9 s | E, CB |

Cloud models answer about 3× faster per token; at max effort they think minutes before the first answer token, the local chat (1k thinking cap) answers in seconds but with far less reasoning.

## 11. Payback vs a subscription

Inputs (read 2026-12-17):

| Input | Value | Source |
|---|---|---|
| Claude Pro | USD 20/month (17 annual), includes "Opus" (version not named), "more usage than Free"; Max USD 100, Ultra USD 200 | [claude.com/pricing](https://claude.com/pricing) (undated, excl. tax) |
| ChatGPT | Go CHF 7, Plus CHF 20 (GPT-6.3 reasoning), Pro from CHF 83 | [chatgpt.com/pricing](https://chatgpt.com/pricing) (undated) |
| Google AI Plus / Pro / Ultra | Gemini 4 Hydrogen / Neon / Carbon; prices not shown on the Swiss page | [one.google.com](https://one.google.com/about/google-ai-plans/) |
| USD→CHF | 0.871 (ECB 2026-12-16: EUR/CHF 0.9326 ÷ EUR/USD 1.0704) → Claude Pro ≈ **CHF 17.4/month** | [ECB CHF](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/eurofxref-graph-chf.en.html), [ECB USD](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/eurofxref-graph-usd.en.html) |
| Electricity | **27.7 Rp./kWh**, ElCom median total tariff 2026, household profile H4 | [ElCom press release](https://www.admin.ch/de/newnsb/8nuE_fvwnfqCu8OHNOwKu) (2025-09-09) |
| Use profile | 2 h active per day; rest idle-off (30 min idle tail, then standby) or always on | owner |
| Resale of the old parts if replaced | CHF 650–800 | owner |

Months to pay off = (price − resale) ÷ (CHF 17.4 − electricity per month). Power per option from 6.1 (ai-server) and 8.2; Mac and Ryzen idle watts not found → **est.** (Mac ~5–12 W idle; load: M5 Pro ~60 W, M5 Max ~100 W, M5 Ultra 160 W measured mean, Ryzen ~155 W).

| Option | Price CHF | kWh per month | Electricity CHF/month | Months to pay off | Quality vs Claude Pro |
|---|---|---|---|---|---|
| ai-server as owned, idle-off (0.62 kWh/day) | 0 (sunk) | 18.8 | 5.2 | saves ~12/month from day one | far below (AA 25 vs Opus 59) |
| ai-server as owned, always on (2.32 kWh/day) | 0 (sunk) | 70.5 | 19.5 | **never** (power costs more than the subscription) | far below |
| Mac mini M5 Pro 64 GB (owner: 2,699; 20-core GPU +200) | 2,699 | ~7 (est.) | ~1.9 | ~123–132 (≈ 10–11 years) | far below (same Qwen4, faster) |
| Ryzen AI Max+ 395 128 GB (GMKtec) | 3,599 | ~16 (est.) | ~4.5 | ~217–229 (≈ 18–19 years) | below (Flash-Next possible) |
| Mac Studio M5 Max 128 GB | ~5,000 | ~13 (est.) | ~3.5 | ~302–313 (≈ 25 years) | below (Flash-Next fast) |
| Mac Studio M5 Ultra 256 GB | ~10,000 | ~18 (est.) | ~4.9 | ~736–748 (≈ 61 years) | below (bigger models possible, none measured here) |
| Mac Studio M5 Ultra 512 GB | ~23,000 | ~18 (est.) | ~4.9 | ~1,776–1,788 (≈ 148 years) | below |

- On quality, no option pays off: the ~USD 20 plan already gives a frontier model (Opus, AA 59) that no local setup here reaches. Money-wise only the already-owned box with idle-off is cheaper per month.
- Not priced, but real: privacy (nothing leaves the house, health and private topics), the uncensored model, offline use, no plan limits or account, fixed cost.

## Sources
Result files on ai-server unless noted; all read 2026-12-17.

| Key | File |
|---|---|
| A | `/home/ai/bench/results/chain-a.log` (llama-bench Q4, idle window, censorship runs) |
| B | `results/chain-b.log` (llama-bench Q6, HumanEval+ full, replay v1, Aider run A) |
| C | `results/chain-c.log` and `results/aider/<run>/summary.json` (Aider A-nothink … D, per-model llama stats) |
| CC | `results/compat/20261214T094806Z/compat.csv` (Flash-Next / Laguna tuning, also in chain-c.log) |
| AI | `results/aider/<run>/benchmarks/**/.aider.results.json` (per task; common-subset numbers computed from these) |
| D | `results/chain-d.log`, `results/chain-d/20261216T005658Z/*-grade.txt`, `/home/ai/replay/runs/*-d-v2*/meta.json` |
| REF | `/home/ai/replay/claude-reference.md` (Claude's run from its session transcripts), replay v1 grading |
| E | `results/chain-e.log` |
| F | `results/chain-f/20261216T113403Z/` (`summary.txt`, `phases.log`, `requests.csv`, `power-marks.csv`) |
| G | `results/chain-g/20261216T123204Z/summary.txt` |
| HE | `results/evalplus/20261214T035943Z-q4-full/` (`summary.json`, `*_eval_results.json`) and dry runs |
| CB | `results/chat-budget-r1/results.json`, `results/chat-budget/results.json`, `chat-budget.log`; table in `docs/specs/default-chat.md` |
| CS | `results/coding-setup/*/summary.txt`, `clients/README.md` "Measured" |
| CEN | `results/censorship/*-qwen4-35b-a3b*/classification.json` |
| PL | `results/pill-live-20261216.txt` |
| LB | `results/llama-bench/20261217T224620Z-q4-before-v1.2.0/summary.json`, `…/20261217T231923Z-q4-after-v1.2.0/summary.json` |
| SA | `results/samples/r1/` … `r4/` (`result.txt`, `*/cline.jsonl`, `*/grade.log`) |
| DR | `results/dory/tune/` (`result.txt`, `speed.txt`), `results/dory/samples-q8-l2-b1024/result.txt`, `results/dory/20261225T123710Z-1/` (BF16); Qwen4's samples: `results/samples/r1/result.txt` |
| Q | `docs/specs/fair-queue.md` status (load tests, verifier) |
| T | tuning log 2026-12-14 00:20–01:09Z (`bench-runs-power.csv`, kept on fastpi; same rows as README "Tuning") |
| PW | `scripts/power-window.sh` over the windows above (Home Assistant `sensor.ai_power`), run 2026-12-17; standby/idle-no-model rows from [power-and-speed.md](power-and-speed.md); `results/power-phases.log` for the token counts |
| L | live readings 2026-12-16 23:13Z (`ps`, `free`, `du`, `df`, `lscpu`) |
| FR | frontier research 2026-12-14: artificialanalysis.ai leaderboards, model pages; vendor pricing pages |
| SR | search 2026-12-17: artificialanalysis.ai/models/claude-opus-5-5, …/claude-sonnet-5-5, …/claude-opus-5, …/qwen4-35b-a3b, …/methodology/progress-index; anthropic.com/news/claude-sonnet-4-5; aider polyglot_leaderboard.yml |
| TL | timeline research 2026-12-14: aider polyglot_leaderboard.yml, aider.chat edit leaderboard, evalplus results.json |
| HW | search 2026-12-17 for section 8/9 (URLs in the tables) |
