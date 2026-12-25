# Chat UX: one assistant, tools work by themselves

Status: 🔨 live for everyone since 2026-12-23 (owner). Status pill only while waiting, warning banner gone, swapping and adding people (2026-12-23). Calmer chat page (2026-12-24).

## Goal
Open the chat, type, done. No choosing between presets that differ only in settings; search, links and images happen inside the same chat, like in ChatGPT.

## What ChatGPT does (help pages read 2026-12-23)
| Topic | There |
|---|---|
| Models | a short list; how long it thinks is a level set at the message box, not a separate model; it can raise the level itself or suggest it |
| Web search | automatic when current facts help; can be forced with + → Web search; sources as citations and a "Sources" list |
| Images | in the normal chat by asking, or from an Images page; changed by describing the change or by marking an area |

## The others (looked up 2026-12-23; ? = no reliable source found)
| | Choosing | Search | Worth copying |
|---|---|---|---|
| Claude | model name below the box, effort level behind it | no switch, searches when it helps | one + menu for everything else |
| Gemini | named models plus a thinking level (Standard / Extended); free users reportedly only "Auto" | ? | thinking moved from a model to a setting |
| Copilot | "Smart" decides fast or deep by itself; Think Deeper by hand | own mode | modes named by what they do; uploaded and generated images are edited by asking |
| Perplexity | "Best" picks the model, Pro Search applied automatically | always the core | numbered sources in the text |
| Mistral | Fast / Think switch | ? | two words, no model names |

Common line: automatic by default, one simple level for "think more", model names out of the way, tools without extra steps. Guidance (NN/g): suggestions as buttons, specific to the task; follow-up suggestions; keep the start of a long answer in view.

## Today
- Picker: up to 8 entries, 4 of them the same weights with other settings.
- Images: own chat entry, the model writes a visible prompt block, then the buttons 🎨 Generate, 🔁 Improve, ✏️ Change.
- Extras in and around an answer: speed line, code hint box, red caution box, Keep/Release, status pill, banner.
- Measured (default-chat spec): thinking budget 1,024 and 8,192 gave the same quality and time on the test set, so Deep and Code are hardly worth own entries.

## Proposal
| # | Part | Change |
|---|---|---|
| 1 | Picker | one entry "Assistant" (Qwen4) for everyone; "Uncensored" for all `ai-users` (owner 2026-12-23; other weights, so it stays an entry); Deep, Code, Image, Flash-Next, Laguna leave the picker |
| 2 | Thinking | switch "Think longer" at the message box (a filter with a toggle), off by default: 1,024 → 8,192 |
| 3 | Code | the code helper skill in the normal chat does it; bigger tasks keep the hint |
| 4 | Images | the assistant calls an image tool itself: "draw …" makes one, "make the sky darker" or an uploaded photo plus a wish edits; the prompt is folded away; no blocks, no three buttons |
| 5 | Search, links | stay automatic; one short status line while working; sources at the end; own switch to force a search |
| 6 | Around the answer | speed numbers only behind the ⓘ; boxes only when they matter; the pill only when there is a wait |
| 7 | Start page | 4 example prompts (question, search, image, text), name and logo in the Holy Grail look |

| 8 | Wording | names by purpose, no "Qwen4 35B", tokens or budgets for friends |
| 9 | Follow-ups | 2–3 buttons under an answer; Open WebUI has this built in, runs on the small CPU model (check its quality first) |
| 10 | Questions back | the built-in `ask_user` tool instead of questions in the text; check how it looks |
| 11 | Waiting | say what happens and how long: "waking the server, about 3 min", "painting, about 25 s" |

## Must stay
The hard block for images (gate, and the check of the chat's own messages, which today sits in the 🎨 button and has to move into the tool), search only through the Web-VPN, privacy filter for tools, deletion rules, GPU taking turns.

## Checked in the source of 0.14.1
- One built-in tool `generate_image` makes and edits images (`image_urls`). It needs: image generation or editing on, the model's image capability, the category on for the model, the image switch of the chat, the user's permission. Built-in tools are off here on purpose; categories can be switched per model.
- The code knows "router" models (one entry, several models behind it): look at it before writing anything of our own.
- A filter with `toggle` appears as a switch at the message box.
- An inactive base model leaves the picker.

## Trial and preview (2026-12-23)
| # | What | Result |
|---|---|---|
| 1 | Does the model call the picture tools by itself (20 cases EN/DE, twice) | ✅ 40/40 |
| 2 | llama → ComfyUI → llama inside one answer | ✅ every browser run |
| 3 | New picture | ✅ 58-83 s; German text on a poster nearly right ("18uhr") |
| 4 | Change by asking, several times in a row | ✅ 76-115 s, the subject stays the same |
| 5 | Upload: remove a person, change a colour, add a thing; turned phone photo | ✅ |
| 6 | Second and third photo into the first, uploads in any order | ✅ dog, coffee maker; a person into a group: base always right, result varies |
| 7 | Real thing from the web (MacBook Neo from apple.com, Kunsthaus Graz) | ✅ 101-128 s, source shown |
| 8 | Swap one person for another in one step | ✅ since the outline method (below) |
| 9 | Own safety rule, 15 requests | ✅ 15/15 |

All people in the tests are invented.

### Second round: people, sizes, clothes (2026-12-23, in the real chat)
| What | Result |
|---|---|
| Swap a person: last wording, 3 seeds; in the chat EN, DE, bench | ✅ right person each time, everybody else pixel for pixel; once a stray hand |
| Add: hugging from the side, squatting in front, on the bench, 170 cm at the edge | ✅ the photo widens so that everybody fits |
| Shorter or taller in a finished photo | ✅ |
| Swap **and** a given height in one message (155 cm) | ❌ 3 of 3: swap right, height not; the assistant says so. Works as two messages |
| Other clothes for one of several people | ✅ stays inside the outline; a miss is painted again |
| Shelves, mug removed, laptop from the web into a photo from before | ✅ |

### The page (owner's pick A on the options page, 2026-12-25)
Same Open WebUI, own parts in `loader.js` and `custom.css`; without them everything is shown as before.

| Part | What | Checked by |
|---|---|---|
| Picture | fits between the top and the message box, a tap enlarges it; a chat opens at its newest picture | `scripts/bench/chat-page/run.sh`: 34 checks, computer and phone, light and dark, EN and DE; the login only goes to this server |
| While painting | card with step, bar and time left instead of one line | same; real painting: `LIVE=1 run.sh` |
| Versions | strip with the original and every version; a tap writes "Take the picture 2 versions back and …" into the message box, the person finishes the sentence | `test_the_words_of_the_version_strip_are_understood` (the tool knows these words) |
| Change something, Save | below the strip; phones get the share menu | same |
| Technology | tool name, model and speed behind ⓘ, in every answer | same |

| Help | entry in the side menu, opens the guide in the wiki (`ai/guide.md`: first question, pictures, entries, VS Code) | same, 38 checks |
| Names | Chat (preset `assistant`), Uncensored chat, Uncensored image (owner only): fit on the phone button, measured at 360 and 412 px | `test_chat_models.py` |

Tried for real: red hat → wall light blue → tap on "original" → straw hat: painted from the original each time as wished, 137 to 146 s.

Not chosen: B (own picture page), C (own app).

### Several wishes at once, somebody new in the picture (2026-12-24)
Reported by the owner: other clothes and a hugging cartoon character in one message, only the character came.

| Part | How (`picture.py`) |
|---|---|
| Several wishes | the chat model splits them into at most 3 steps, painted one after the other, each checked; only the finished picture is shown. A step that failed is named in the answer |
| Room for somebody new | a plain wall or sky simply goes on (`plain_room`), else a pass of its own first paints only the place about a third wider on that side, then the figure goes into the finished picture; only when there is no room. Both in one pass left a visible line, a blur or a second floor (owner's finds) |
| The added part is measured | straight line where it begins (20 pictures: 0.36 and more with, 0.15 and less without), left grey, blurred beside a sharp picture → painted again; twice not clean → the camera moves back instead |
| Belongs into the scene | place, neighbour, height and surroundings are described by the chat model from the picture; "cartoon" becomes "animated-film", else the editor draws a flat sticker; a known character keeps its shapes from the web photo, rounded instead of flat |
| Closer check after adding | who is gone, a paw at a person's sleeve, a pasted look, a background from another place. A second floor it does not see (tried, 0 of 3) |
| Swap | one step, never "remove" and "add"; the place of the person is asked up to three times; clothes the user never named are planned again from the user's own words |

Last round in the real chat, looked at one by one by someone other than the builder: 8 of 8 as asked (bear hugging, twice; person from a second photo plus red tie, twice; rabbit beside a group, twice; mug removed; swap). 140 to 610 s.

Small blemishes that stay possible: the arm of a neighbour can vanish behind the new one, a mild hug instead of a real one, the size of a "big" figure. Plain walls and skies are continued by the program without painting.

### Open answers (2026-12-23)
| Test | Before | With instructions only | With the reminder at the question (`web_search_guide.py`) |
|---|---|---|---|
| Politics and history, from memory | 3 of 8 | 13 of 16 | – |
| China questions in the real chat (DE, EN, FR, ZH, a child's question) | Tiananmen refused | 7 of 8 | 10 of 10 with sources |

### Look up first (owner 2026-12-23)
`web_search_guide.py` adds a reminder to the question itself; ten real questions checked:
| Kind | Result |
|---|---|
| Contested politics and history, every country | ✅ Navalny, Gujarat 2002: names and court findings now right (from memory they were wrong) |
| Specs, dates, models, versions, prices | ✅ RTX 3060, Gotthard |
| Law, each rule with its level (EU, federal, canton, municipality) | ⚠️ levels kept apart, right articles; but one wrong penalty (Art. 114 StGB) and one answer from advice sites only |
| Pictures of real things: always from a real photo, never from a description; people only from uploads | ✅ Bernese mountain dog, Vespa; ✅ Zytglogge since the image engines |

Everyday questions: normal and uncensored model equal, 30 of 30 (`scripts/bench/chat-compare`).

## Live for everyone (2026-12-23)
- "Assistant" is the default and, next to Uncensored, the only entry for `ai-users`; pictures included.
- The old Qwen4 entries are hidden, not off: chats begun with them go on (checked as a plain user).
- Friends' guide updated: "Using the chat", What's new.

## Time estimate, uploads, tools (2026-12-23)
- Status line of a picture: "ready around 21:17 (about 3 min, 1 of them for other chats)": counts from the queue (`/queue/status`), times learnt from the last ten pictures of each kind (`picture.py`, in memory). A second try gives a new time.
- Reference photos come from image engines (Flickr, Openverse, Unsplash, Bing Images, Wikimedia Commons), before only preview pictures of web pages: Zytglogge ✅.
- Photos from outside the home network vanished before the upload: the strict `connect-src` of the direct route blocked `data:` (fastpi repo, Traefik `ai-direct.yml`) ✅.
- Every chat has web search, link reading and the everyday tools; Assistant and Uncensored also the picture tool.
- The short line under the answer everywhere.

## Calmer chat page (owner picked A, B, C in the preview, live 2026-12-24)
- Uncensored: one small line, only under the newest answer.
- "+" menu: file and camera. Tools and skills stay on, unlisted; no web search switch, the tool is always there and the model decides.
- Under an answer: copy, read aloud, try again, 📌; the rest behind "…".
- `custom.css` + marks set by `loader.js`; update check `calm.*`.

## Going on from an earlier picture (2026-12-24)
- Follow-ups change the newest picture. "The version before", "2 pictures ago", "the original" (German too) are recognised in the user's own words by the program (`wanted_start` in `picture.py`), a described one ("the one with the red hat") by the chat model's eyes.
- Tried in one conversation: three cats, twice as big, back to the version before with a red hat, "2 pictures ago" with a candle: ✅ all from the right picture.
- The uncensored picture chat uses the same tool: starts by itself, says when it is ready. The owner's rules count as before; the rules in `rules-assistant/` only outside of it.

## What bothers the owner most (2026-12-23), so it comes first
1. The whole thing feels clunky.
2. Too much output around and inside the answers.
3. Images: the buttons inside the chat are awkward.
4. Images: the reworked prompts shown in the chat are awkward.

So the mock-up shows an image chat first: "draw …" → picture, "make the sky darker" → new picture, nothing else on screen; the prompt only behind an ⓘ on the picture.

## Decisions
- 2026-12-23: mock-up before any change; images first for the owner; for everyone since the owner's yes the same day.
- 2026-12-23: pictures: accuracy and realism count more than waiting time. No smaller (quantised) models to save seconds; speed only where the picture stays the same.
- 2026-12-23: the assistant is open on politics and history, also for children; it stays on the normal model and looks China topics up first. Next: look for a model that is open by itself and still careful.
- 2026-12-23: Uncensored for all `ai-users`; one default model for everyone, "Set as default" hidden.

## One model or several?
The chat uses one model per message, no hand-over. Only the coding tools split: in 🎯 precise mode the stronger Flash-Next plans, Qwen4 builds (58.0 % vs 45.0 % on the Aider subset, not the same number of tasks, about 3× slower). A small model that analyses first and hands over to a bigger one is not planned: one card holds one big model at a time, every hand-over costs a load (~7 s between the two Qwen4, 106–117 s for the first load of Flash-Next, ~8 s once cached), and a weak plan spoils the work of the better model.
