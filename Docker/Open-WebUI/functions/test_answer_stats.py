import asyncio
import unittest

import answer_stats

from answer_stats import UNCENSORED_MODEL, KEPT, WARNING, FOOTER_END, FOOTER_START, Filter, format_stats, strip_footer

TIMINGS = {
    "cache_n": 0,
    "prompt_n": 7506,
    "prompt_ms": 9968.0,
    "prompt_per_second": 753.0,
    "predicted_n": 279,
    "predicted_ms": 8303.0,
    "predicted_per_second": 33.6,
    "draft_n": 100,
    "draft_n_accepted": 49,
    "input_tokens": 7506,
    "output_tokens": 279,
    "total_tokens": 7785,
}


LINE_SHORT = "⚡ 34 tok/s"


class FormatStats(unittest.TestCase):
    def test_owner_example(self):
        self.assertEqual(
            format_stats(TIMINGS),
            "⏱ 18.3 s total · ⚡ 33.6 tok/s · 279 tokens in 8.3 s · prompt 7,506 tokens at 753 tok/s (10.0 s) · draft 49 % accepted · cache 0",
        )

    def test_wall_time_shows_wait(self):
        self.assertTrue(format_stats(TIMINGS, wall=21.5).startswith("⏱ 21.5 s total (waited 3.2 s) · ⚡ 33.6 tok/s"))

    def test_small_wait_not_shown(self):
        self.assertTrue(format_stats(TIMINGS, wall=18.9).startswith("⏱ 18.9 s total · ⚡"))

    def test_without_draft(self):
        usage = {k: v for k, v in TIMINGS.items() if not k.startswith("draft")}
        self.assertNotIn("draft", format_stats(usage))

    def test_cached_prompt(self):
        self.assertTrue(format_stats({**TIMINGS, "cache_n": 6912}).endswith("cache 6,912"))

    def test_no_llama_timings(self):
        self.assertIsNone(format_stats({"input_tokens": 10, "output_tokens": 5, "total_tokens": 15}))
        self.assertIsNone(format_stats(None))

    def test_never_contains_text(self):
        self.assertNotIn("secret", format_stats({**TIMINGS, "content": "secret"}))


LINE = "⏱ 18.3 s total · ⚡ 33.6 tok/s · 279 tokens in 8.3 s · prompt 7,506 tokens at 753 tok/s (10.0 s) · draft 49 % accepted · cache 0"


class Outlet(unittest.TestCase):
    def run_outlet(self, body):
        return asyncio.run(Filter().outlet(body))

    def test_appends_marked_footer(self):
        body = {"messages": [{"role": "user", "content": "hi"}, {"role": "assistant", "content": "hello", "usage": TIMINGS}]}
        result = self.run_outlet(body)
        self.assertEqual(result["messages"][-1]["content"], "hello" + FOOTER_START + LINE + FOOTER_END)
        self.assertEqual(result["messages"][0]["content"], "hi")

    def test_reads_legacy_info_usage(self):
        body = {"messages": [{"role": "assistant", "content": "x", "info": {"usage": TIMINGS}}]}
        self.assertIn(LINE, self.run_outlet(body)["messages"][-1]["content"])

    def test_no_footer_without_timings(self):
        body = {"messages": [{"role": "assistant", "content": "x", "usage": {"total_tokens": 3}}]}
        self.assertEqual(self.run_outlet(body)["messages"][-1]["content"], "x")

    def test_footer_also_in_output_items(self):
        output = [
            {"type": "reasoning", "content": [{"type": "output_text", "text": "think"}]},
            {"type": "message", "content": [{"type": "output_text", "text": "hello"}]},
        ]
        body = {"messages": [{"id": "m1", "role": "assistant", "content": "hello", "output": output, "usage": TIMINGS}]}
        last = self.run_outlet(body)["messages"][-1]
        self.assertEqual(last["output"][1]["content"][0]["text"], "hello" + FOOTER_START + LINE + FOOTER_END)
        self.assertEqual(last["output"][0]["content"][0]["text"], "think")

    def test_replaces_old_footer_instead_of_stacking(self):
        body = {"messages": [{"role": "assistant", "content": "x" + FOOTER_START + "⚡ old" + FOOTER_END, "usage": TIMINGS}]}
        self.assertEqual(self.run_outlet(body)["messages"][-1]["content"], "x" + FOOTER_START + LINE + FOOTER_END)

    def test_the_plain_chat_has_a_short_line(self):
        for model in ("qwen4-35b-a3b-uncensored", "image-uncensored"):
            out = asyncio.run(Filter().outlet({"model": model, "messages": [{"role": "assistant", "content": "x", "usage": TIMINGS}]}))
            self.assertNotIn("prompt", out["messages"][-1]["content"].split("> [!")[0], model)
        body = {"model": "assistant", "messages": [{"role": "assistant", "content": "x", "usage": TIMINGS}]}
        self.assertEqual(self.run_outlet(body)["messages"][-1]["content"], "x" + FOOTER_START + "⚡ 34 tok/s" + FOOTER_END)

    def test_short_line_with_a_picture(self):
        line = answer_stats.short_stats(TIMINGS, 58.4, [("Z-Image-Turbo 6B", 44.2)])
        self.assertEqual(line, "⏱ 58 s · 🎨 Z-Image-Turbo 6B 44 s · ⚡ 34 tok/s")
        self.assertEqual(answer_stats.strip_footer("x" + FOOTER_START + line + FOOTER_END), "x")
        self.assertEqual(answer_stats.short_stats(None, None, []), "")


class WallClock(unittest.TestCase):
    def test_inlet_to_outlet_time_per_message(self):
        import answer_stats

        clock = iter([100.0, 125.0])
        answer_stats.now = lambda: next(clock)
        meta = {"chat_id": "c1", "message_id": "m1"}
        f = Filter()
        asyncio.run(f.inlet({"messages": []}, __metadata__=meta))
        body = {"messages": [{"role": "assistant", "content": "x", "usage": TIMINGS}]}
        out = asyncio.run(f.outlet(body, __metadata__=meta))
        self.assertIn("⏱ 25.0 s total (waited 6.7 s)", out["messages"][-1]["content"])
        self.assertNotIn("m1", answer_stats.STARTED)


class Inlet(unittest.TestCase):
    def test_strips_footer_from_history(self):
        body = {
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "hello" + FOOTER_START + LINE + FOOTER_END},
                {"role": "user", "content": "more"},
            ]
        }
        result = asyncio.run(Filter().inlet(body))
        self.assertEqual([m["content"] for m in result["messages"]], ["hi", "hello", "more"])

    def test_leaves_user_text_alone_strips_assistant_parts(self):
        user_text = "quote:" + FOOTER_START + LINE + FOOTER_END
        parts = [{"type": "text", "text": "x" + FOOTER_START + LINE + FOOTER_END}]
        output = [{"type": "message", "content": [{"type": "output_text", "text": "y" + FOOTER_START + LINE + FOOTER_END}]}]
        body = {"messages": [{"role": "user", "content": user_text}, {"role": "assistant", "content": parts, "output": output}]}
        result = asyncio.run(Filter().inlet(body))
        self.assertEqual(result["messages"][0]["content"], user_text)
        self.assertEqual(result["messages"][1]["content"], [{"type": "text", "text": "x"}])
        self.assertEqual(result["messages"][1]["output"][0]["content"][0]["text"], "y")

    def test_strip_footer(self):
        self.assertEqual(strip_footer("a" + FOOTER_START + LINE + FOOTER_END), "a")
        self.assertEqual(strip_footer("a --- ⚡ not a footer"), "a --- ⚡ not a footer")


class LawText(unittest.TestCase):
    LAW = {"level": "federal", "place": "Schweiz", "title": "Obligationenrecht", "short": "OR", "number": "220", "since": "01.10.2026", "url": "https://www.fedlex.admin.ch/x"}
    READ = [(LAW, {"label": "Art. 266c", "text": "Bei Wohnungen drei Monate."}), (LAW, {"label": "Art. 266d", "text": "Bei Geschäftsräumen sechs."})]

    def test_named_articles_are_printed_word_for_word_with_their_source(self):
        out = answer_stats.law_block("Drei Monate, siehe Art. 266 c OR.", self.READ)
        self.assertIn("> **Art. 266c OR** · Bund · Stand 01.10.2026 · [Quelle](https://www.fedlex.admin.ch/x)\n>\n> Bei Wohnungen drei Monate.", out)
        self.assertNotIn("Geschäftsräumen", out)
        self.assertIn("keine amtliche Veröffentlichung", out)
        self.assertNotIn("nicht nachgelesen", out)

    def test_an_article_nobody_read_is_marked(self):
        self.assertIn("nicht nachgelesen: Art./§ 271a.", answer_stats.law_block("Art. 266c und Art. 271a OR", self.READ))
        self.assertIn("nicht nachgelesen: Art./§ 9", answer_stats.law_block("nur § 9", self.READ))
        self.assertEqual(answer_stats.law_block("Art. 5", []), "")

    def test_it_never_goes_back_to_the_model(self):
        text = "Antwort Art. 266c" + answer_stats.law_block("Art. 266c", self.READ) + FOOTER_START + "⏱ 9 s" + FOOTER_END
        self.assertEqual(strip_footer(text), "Antwort Art. 266c")


class Uncensored(unittest.TestCase):
    def test_warning_only_for_uncensored_model(self):
        for model, expect in ((UNCENSORED_MODEL, True), ("image-uncensored", True), ("image", False), ("other-model", False)):
            body = {"model": model, "messages": [{"role": "assistant", "content": "x", "usage": TIMINGS}]}
            content = asyncio.run(Filter().outlet(body))["messages"][-1]["content"]
            self.assertEqual(content, "x" + FOOTER_START + (LINE_SHORT if expect else LINE) + FOOTER_END + (WARNING if expect else ""))

    def test_warning_without_timings_and_in_output_items(self):
        output = [{"type": "message", "content": [{"type": "output_text", "text": "hi"}]}]
        body = {"model": UNCENSORED_MODEL, "messages": [{"role": "assistant", "content": "hi", "output": output}]}
        last = asyncio.run(Filter().outlet(body))["messages"][-1]
        self.assertEqual(last["content"], "hi" + WARNING)
        self.assertEqual(last["output"][0]["content"][0]["text"], "hi" + WARNING)

    def test_message_model_field_also_counts(self):
        body = {"messages": [{"role": "assistant", "model": UNCENSORED_MODEL, "content": "x"}]}
        self.assertTrue(asyncio.run(Filter().outlet(body))["messages"][-1]["content"].endswith(WARNING))

    def test_no_stacking_and_stripped_from_history(self):
        body = {"model": UNCENSORED_MODEL, "messages": [{"role": "assistant", "content": "x" + FOOTER_START + "⚡ old" + FOOTER_END + WARNING, "usage": TIMINGS}]}
        self.assertEqual(asyncio.run(Filter().outlet(body))["messages"][-1]["content"], "x" + FOOTER_START + LINE_SHORT + FOOTER_END + WARNING)
        hist = {"messages": [{"role": "assistant", "content": "x" + FOOTER_START + LINE + FOOTER_END + WARNING}, {"role": "assistant", "content": "y" + WARNING}]}
        self.assertEqual([m["content"] for m in asyncio.run(Filter().inlet(hist))["messages"]], ["x", "y"])


    def test_pinned_chat_gets_amber_box_unpinned_gets_red(self):
        import answer_stats

        real = answer_stats.is_pinned
        self.addCleanup(setattr, answer_stats, "is_pinned", real)
        for pinned, box in ((True, KEPT), (False, WARNING)):
            async def fake(_m, p=pinned):
                return p

            answer_stats.is_pinned = fake
            body = {"model": UNCENSORED_MODEL, "messages": [{"role": "assistant", "content": "x"}]}
            self.assertEqual(asyncio.run(Filter().outlet(body, {"chat_id": "c"}))["messages"][-1]["content"], "x" + box)
        self.assertIn("[!WARNING]", KEPT)
        self.assertIn("[!CAUTION]", WARNING)

    def test_pinned_lookup_failure_means_red_box(self):
        import answer_stats

        self.assertFalse(asyncio.run(answer_stats.is_pinned({"chat_id": "c"})))
        self.assertFalse(asyncio.run(answer_stats.is_pinned({"chat_id": "local:x"})))

    def test_both_boxes_stripped_from_history_and_no_stacking(self):
        hist = {"messages": [{"role": "assistant", "content": "a" + KEPT}, {"role": "assistant", "content": "b" + FOOTER_START + LINE + FOOTER_END + WARNING}]}
        self.assertEqual([m["content"] for m in asyncio.run(Filter().inlet(hist))["messages"]], ["a", "b"])
        self.assertEqual(strip_footer("c" + KEPT), "c")
        old = "\n\n> [!WARNING]\n> **📌 KEPT FOREVER: this uncensored chat is pinned and will NOT be deleted automatically. Press 📌 again to unpin.**"
        self.assertEqual(strip_footer("d" + old), "d")

    def test_keep_release_status_lines_stripped_from_history(self):
        kept = "\n\n> [!NOTE]\n> **📌 Kept on 14 Dec 2026, 15:40 — this chat will NOT be deleted automatically.**"
        released = "\n\n> [!NOTE]\n> **🗑️ Released on 14 Dec 2026, 15:40 — this chat will be deleted 7 days after the last message (on 22 Dec 2026).**"
        variant = "\n\n> [!NOTE]\n> **📌 Kept: this chat is never deleted automatically.**"
        hist = {"messages": [
            {"role": "assistant", "content": "a" + FOOTER_START + LINE + FOOTER_END + KEPT + kept},
            {"role": "assistant", "content": "b" + WARNING + released},
            {"role": "assistant", "content": "c" + variant},
            {"role": "assistant", "content": "> [!NOTE]\n> **📌 Kept on purpose** in the middle\n\nmore"},
        ]}
        out = [m["content"] for m in asyncio.run(Filter().inlet(hist))["messages"]]
        self.assertEqual(out[:3], ["a", "b", "c"])
        self.assertEqual(out[3], "> [!NOTE]\n> **📌 Kept on purpose** in the middle\n\nmore")


if __name__ == "__main__":
    unittest.main()
