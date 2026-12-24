# Law answers from the official text

Status: ✅ live since 2026-12-24 (owner's OK the same day)

## Goal
Legal questions in the chat are answered from the official text, read live for that question: the right article word for word, its level (federal, canton, municipality), the date it applies from, a link. Nothing is copied or stored in advance. An article that was not read is not named.

## Sources (each tried 2026-12-24)
| Level | Source | Tried |
|---|---|---|
| Finding a law, federal and all 26 cantons | LexFind (`lexfind.ch`), one search for all, only law in force | 0.4 s; dog leash ZH and BE, notice period OR, French hits for GE |
| Federal text | Fedlex open data: version in force by date, HTML with one block per article | Art. 114 StGB, 477 articles |
| Canton text | the PDF behind the LexFind hit, link to the canton's own page | ZH Hundeverordnung, BE Hundegesetz |
| City of Zurich | Amtliche Sammlung, PDF per law | PDF link of the Allgemeine Polizeiverordnung found, not read yet |
| Municipalities in LexFind | the 14 of Glarus and Zug | in its list |
| Other municipalities, EU | no official text here: web search, and the answer says so | – |

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | Terms of use of LexFind, Fedlex and the city read; use allowed, else stop and ask the owner | quote and link here |
| 2 | web-fetch `POST /law`: search (words, place) and read (law, article), only through the Web-VPN, same private-data filter and exit check as a search, fails closed | unit tests with recorded answers; capture |
| 3 | Tool `law` in every chat; the model picks place and words; status line "⚖️ reading: Art. 266c OR" | real chat |
| 4 | Answer: quote, level, law and article, in force since, link; city and canton kept apart; no article from memory | real chat, table below |
| 5 | The quote is checked by code against the text that was read; a changed quote or an article that was not read is marked in the answer | unit tests, one forced case |
| 6 | Any canton named in the question works, German, French, Italian; no place named: federal law first, then it asks for the canton when the answer depends on it | GE, TI, BE, ZH |
| 7 | Source down or nothing found: says so and offers web search, never a guess | unit tests |
| 8 | 20 questions, federal, four cantons, city: article and quote compared with the official page | table here, counts |
| 9 | Not slower than 60 s for a normal question | measured in 8 |
| 10 | Privacy page, wiki, README, update check | review |

## Result (2026-12-24)
| # | State | Evidence |
|---|---|---|
| 1 | ✅ | Fedlex: reuse free of charge under Art. 49 PublV (text unchanged, set apart, note "keine amtliche Veröffentlichung"), all three built in ([page](https://www.fedlex.admin.ch/de/broadcasters)); city: law texts exempt from copyright, download for own use allowed ([page](https://www.stadt-zuerich.ch/de/service/rechtliche-hinweise.html)); LexFind: no terms against it, only a no-guarantee notice |
| 2 | ✅ | web-fetch 1.7.0 `POST /law` (`law.rs`), 128 unit tests with real samples of federal law, BE, ZH, TI, GE and the city |
| 3, 4 | ✅ | tool `law.py` in every chat; the text block is written by the program (`law_block` in `answer_stats.py`), not by the model: it cannot be changed on the way |
| 5 | ✅ | articles named without having been read: "⚠️ Genannt, aber nicht nachgelesen" under the answer (seen in real chats) |
| 6 | ✅ | GE (French), TI (Italian), BE, ZH, LU, SG, city of Zurich |
| 7 | ✅ | says so; "not found" must never become "there is no rule" (a first round had claimed that for tree distances) |
| 8 | ⚠️ | 20 questions in the real chat: 17 right and complete; the others led to a better search and were asked again: BE, city of Zurich, TI, deposit right; dismissal while sick right (Art. 336c quoted); night rest city of Zurich right since the article that begins with an asked word is always read (Art. 19 APV). Can still happen: an article that matters is not among those read |
| 9 | ✅ | 24 to 73 s |
| 10 | ✅ | wiki, README, tech stack |

Page headers, margin notes and the title of the next section do not stick to a quote any more; checked on 17 PDF laws, no sentence was cut.

PDF laws (no structured source: ZH, GE, TI, VD, NE, JU, city): the article numbers of 17 real laws were compared with their sequence; what is missing are repealed articles.

## Untouched
Web search, picture tools, the owner's picture rules, the look-up rules for politics and facts.

## Not included
Court decisions, older versions of a law, laws not yet in force (named only when the source shows a coming change), legal advice.

## Known catches
- The sources see the search words, not who asks (VPN exit, private data removed).
- Fedlex asks crawlers to stay out of its file area, though its open data links there. One file per question is a visit, not a crawl; when unwanted, the same law comes from LexFind.
- LexFind's search interface is the one its own page uses, not a promised one: it may change, the update check notices.
- Canton texts are PDF: side notes can end up inside a sentence. The quote check (5) and the link cover it.

## Decisions
- 2026-12-24: read live for every question, no own copy.
- 2026-12-24: no EU texts, EU questions keep using web search.
- 2026-12-24: all cantons possible, nothing chosen or filled in beforehand.
- 2026-12-24: answers in the language of the question, quotes in the language of the law.
