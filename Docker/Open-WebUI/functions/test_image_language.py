import asyncio
import inspect
import pathlib
import re
import unittest

import image_change
import image_generate as g
import image_hint as h
import image_setup as s

HERE = pathlib.Path(__file__).parent
BLOCK = "```image\nmodel: fast\nprompt: A red fox asleep in autumn leaves, watercolor\nnegative: blurry\nsize: 1024x1024\n```"
# the reported answer: the model wrote the closing line in Russian
DRIFTED = "\u0413\u043e\u0442\u043e\u0432\u043e — \u0436\u043c\u0438 🎨 \u0421\u0433\u0435\u043d\u0435\u0440\u0438\u0440\u043e\u0432\u0430\u0442\u044c \u043d\u0438\u0436\u0435, \u0438\u043b\u0438 ✏️ \u0418\u0437\u043c\u0435\u043d\u0438\u0442\u044c, \u0447\u0442\u043e\u0431\u044b \u043f\u043e\u043f\u0440\u0430\u0432\u0438\u0442\u044c."
CYRILLIC = re.compile(r"[\u0400-\u04ff]")


def outlet(user_text, answer, model="image"):
    body = {"model": model, "messages": [{"role": "user", "content": user_text}, {"role": "assistant", "content": answer, "output": [{"type": "message", "content": [{"type": "output_text", "text": answer}]}]}]}
    out = asyncio.run(h.Filter().outlet(body))
    last = out["messages"][-1]
    return last["content"], last["output"][0]["content"][0]["text"]


class Language(unittest.TestCase):
    def test_english_and_german_requests(self):
        for text in ("a red fox sleeping in autumn leaves, watercolor", "Make me a picture of a lighthouse at night", "fox", ""):
            self.assertEqual(h.language(text), "en", text)
        for text in ("Ein Fuchs, der im Herbstlaub schläft, als Aquarell", "mach mir ein Bild von einem Leuchtturm in der Nacht", "Bitte ein Foto mit einer Katze und dem Hund"):
            self.assertEqual(h.language(text), "de", text)

    def test_every_action_detects_the_language_the_same_way(self):
        self.assertEqual(inspect.getsource(h.language), inspect.getsource(g.language))
        self.assertEqual(inspect.getsource(h.language), inspect.getsource(image_change.language))
        for mod in (g, image_change):
            self.assertEqual((mod.GERMAN.pattern, mod.ENGLISH.pattern), (h.GERMAN.pattern, h.ENGLISH.pattern))


class Hint(unittest.TestCase):
    def test_closing_line_of_an_english_request_is_english(self):
        content, shown = outlet("a red fox sleeping in autumn leaves", "Here you go:\n\n" + BLOCK + "\n\n" + DRIFTED)
        self.assertEqual(content, "Here you go:\n\n" + BLOCK + "\n\n" + h.HINTS["en"])
        self.assertEqual(shown, content)
        self.assertIsNone(CYRILLIC.search(content))

    def test_closing_line_of_a_german_request_is_german(self):
        content, _ = outlet("Ein Fuchs, der im Herbstlaub schläft", BLOCK + "\nPress 🎨 Generate below.")
        self.assertEqual(content, BLOCK + "\n\n" + h.HINTS["de"])

    def test_edit_block_gets_the_hint_too(self):
        edit = "```image-edit\nmodel: editor\ninstruction: Make the sky dark blue, keep the rest\n```"
        self.assertEqual(outlet("make the sky dark blue", edit)[0], edit + "\n\n" + h.HINTS["en"])

    def test_without_the_users_message_the_hint_is_english(self):
        out = asyncio.run(h.Filter().outlet({"model": "image", "messages": [{"role": "assistant", "content": BLOCK}]}))
        self.assertEqual(out["messages"][-1]["content"], BLOCK + "\n\n" + h.HINTS["en"])

    def test_an_unclosed_block_is_closed(self):
        open_block = BLOCK[: -len("```")].rstrip()
        self.assertEqual(outlet("a fox", "Here:\n\n" + open_block)[0], "Here:\n\n" + open_block + "\n```\n\n" + h.HINTS["en"])
        self.assertIsNotNone(g.parse_block(outlet("a fox", open_block)[0]))

    def test_questions_without_a_block_stay_as_written(self):
        text = "Photo or painting? And which season?"
        self.assertEqual(outlet("a fox", text)[0], text)

    def test_runs_before_the_other_outlets(self):
        import answer_stats
        import code_hint

        prio = lambda f: getattr(getattr(f, "valves", None), "priority", 0)
        self.assertLess(prio(h.Filter()), min(prio(code_hint.Filter()), prio(answer_stats.Filter())))

    def test_presets_use_the_hint_filter(self):
        self.assertEqual([s.preset_form(pid, {}, [])["meta"]["filterIds"] for pid in ("image", "image-uncensored")], [["image_hint"], []])


class Prompts(unittest.TestCase):
    def test_chat_prompt_pins_the_language_and_leaves_the_closing_line_to_code(self):
        self.assertIn("language of the user's latest message", s.SYSTEM)
        self.assertNotIn("Press 🎨", s.SYSTEM)
        self.assertIn("nothing after it", s.SYSTEM)
        self.assertIn("closing ``` line", s.SYSTEM)

    def test_reviewer_writes_in_the_users_language(self):
        self.assertIn("language of the user's latest message", g.REVIEW_SYSTEM)

    def test_no_cyrillic_in_our_prompts_and_code(self):
        files = list(HERE.glob("*.py")) + list((HERE.parent.parent / "ComfyUI" / "prompting").glob("*.md"))
        self.assertTrue(files)
        for p in files:
            self.assertIsNone(CYRILLIC.search(p.read_text()), p.name)


class Texts(unittest.TestCase):
    def test_status_lines_follow_the_users_language(self):
        for mod in (g, image_change):
            self.assertEqual(set(mod.TEXTS), {"en", "de"})
            self.assertEqual(set(mod.TEXTS["en"]), set(mod.TEXTS["de"]), mod.__name__)
        self.assertEqual(g.text("ready", "ein Bild von einem Fuchs"), g.TEXTS["de"]["ready"])
        self.assertEqual(g.text("ready", "a fox"), g.TEXTS["en"]["ready"])


if __name__ == "__main__":
    unittest.main()
