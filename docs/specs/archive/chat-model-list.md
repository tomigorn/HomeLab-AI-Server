# Chat model list: only what a person picks, each with an info text

Status: ✅ live 2026-12-23; the bigger redesign is in [chat-ux](../chat-ux.md)

## Goal
The model picker in Open WebUI shows only models a person chooses directly, and every one has the ⓘ description.

## Today
| Entry | ⓘ | Who sees it | Why it is there |
|---|---|---|---|
| Qwen4 35B (default) | ❌ | every `ai-users` | main chat model |
| Qwen4 Deep, Qwen4 Code | ✅ | every `ai-users` | presets on the main weights |
| ⚠️ UNCENSORED Qwen4 35B | ✅ | every `ai-users` | second model |
| 🎨 Image, 🎨 Image ⚠️ UNCENSORED | ✅ | owner | image presets |
| qwen3.8-flash-next | ❌ | admins only (raw router model, no access entry) | planner of the 🎯 precise coding mode, called by the coding clients |
| laguna-s-2.1 | ❌ | admins only (same) | evaluated, not used |

## Change
| # | What | Where |
|---|---|---|
| 1 | Description for the main model: "The everyday model: quick answers, web search, reads links and pictures. Start here." | `Docker/Open-WebUI/functions/chat_models.py` |
| 2 | Flash-Next and Laguna switched off in Open WebUI only (`is_active` false, with a description that says why). The router, the API and the coding clients keep them | same |
| 3 | Test: every active model has a description; the two are inactive | `functions/test_chat_models.py`, post-update check |

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | Picker: 6 entries for the owner, each with ⓘ | ✅ read back from `/api/models` as the admin, 2026-12-23; owner look open |
| 2 | Flash-Next still offered by the API | ✅ `/v1/models` |
| 3 | A second run changes nothing | ✅ same output twice |

## Decisions (owner, 2026-12-23)
- Uncensored stays open to every `ai-users` member.
- Laguna's files stay for now (73.4 GB disk space, SSD).
