# Power and speed log

All benchmark results, variants, power per phase and the comparison with Claude and other hardware: [benchmarks.md](benchmarks.md).

Wall power of ai-server from the Tuya plug in Home Assistant (`sensor.ai_power`), next to llama.cpp speed. Plug readings cover the whole box (PSU losses included). The plug reports on change only, so short windows are coarse; use runs of a minute or more.

## Power states

| State | Wall W | Source |
|---|---|---|
| Off, standby (PSU + BMC + WOL NIC) | 7.1 | 2026-12-13 22:20-22:24 UTC, 2 samples |
| Plug off | 0 (plug reads 0 when its relay is off) | the plug cannot measure its own off state; its self-draw is unknown without a second meter (assumed ~1.2 W in HA's vampire total) |
| Idle on, no model loaded | 90.2 | 2026-12-13 23:40 - 2026-12-14 00:15 UTC, one steady reading |
| Idle on, model loaded (llama-server, VRAM ~5-8 GB) | 84-89 | 2026-12-14 ~00:20-00:24 UTC, 2 short windows |
| Idle on, model loaded, 10 min | 86.4 | 2026-12-16 11:22:03-11:32:03 UTC (chain E, `power-window.sh`) |
| Prompt processing | 208.7 (max 224.2) | 2026-12-14 03:39:42-03:42:49 UTC, 1,057 tok/s, 0.055 Wh per 1k prompt tokens |
| Generation | 225.4 (max 237.9) | 2026-12-14 03:34:34-03:38:42 UTC, 36.4 tok/s, 1.73 Wh per 1k generated tokens |
| Vision (image input) | 218.3 (max 243.0) | 2026-12-14 03:43:49-03:46:51 UTC, 26.4 tok/s, 2.30 Wh per 1k generated tokens |
| Prompt + generation, baseline run | 178.6 | `moe=40 ub=512 b=2048 t=20 tb=20`, 2026-12-14 00:20:54-00:22:59 UTC |

## Speed vs setup

Wh per 1k generated tokens = wall W x 1000 / (gen tok/s x 3600).

| Setting | VRAM / RAM split | Prompt tok/s | Gen tok/s | Wall W | Wh per 1k gen tokens |
|---|---|---|---|---|---|
| `moe=40 ub=512 b=2048 t=20 tb=20` | VRAM 5009 MiB | 199.4 | 31.97 | 178.6 | 1.55 |
| | | | | | |

## Comparison

| Machine | Memory | Model / quant | Prompt tok/s | Gen tok/s | Wall W | Wh per 1k gen tokens |
|---|---|---|---|---|---|---|
| ai-server (RTX 3060 12 GB + 256 GB DDR4) | split VRAM/RAM | | | | | |
| Mac mini | unified | | | | | |
| MacBook | unified | | | | | |

## How to measure

Run on fastpi (needs the Home Assistant recorder DB, read via `sudo`). Times are UTC.

| Step | Command |
|---|---|
| Mean / min / max W of a window | `scripts/power-window.sh 2026-12-14T00:20:54Z 2026-12-14T00:22:59Z` |
| Add `wall_w_mean` to a run log | `scripts/power-annotate.sh bench-runs.csv > bench-runs-power.csv` (columns `start_utc,end_utc,...`) |

Log each run's start and end in UTC, let the window be at least 60 s, then copy the numbers into the tables above.
