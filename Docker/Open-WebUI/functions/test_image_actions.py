import asyncio
import json
import inspect
import os
import shutil
import tempfile
import sys
import types
import io
import urllib.error
import unittest
from unittest import mock

import image_change
import image_generate as g

GEN = "Here you go:\n\n```image\nprompt: A red fox asleep in autumn leaves, watercolor\nnegative: blurry, text\nsize: 832x1216\n```\n\nPress 🎨 Generate below."
EDIT = "```image-edit\ninstruction: Replace the grey sky with a sunset, keep the rest\n```"


class Parse(unittest.TestCase):
    def test_generate_block(self):
        b = g.parse_block(GEN)
        self.assertEqual(b, {"kind": "image", "model": None, "prompt": "A red fox asleep in autumn leaves, watercolor", "negative": "blurry, text", "size": "832x1216"})

    def test_edit_block(self):
        self.assertEqual(g.parse_block(EDIT), {"kind": "image-edit", "model": None, "prompt": "Replace the grey sky with a sunset, keep the rest", "negative": None, "size": None})

    def test_model_line(self):
        b = g.parse_block("```image\nmodel: chroma1-hd\nprompt: a fox\n```")
        self.assertEqual((b["model"], b["prompt"]), ("chroma1-hd", "a fox"))
        self.assertEqual(g.parse_block(g.block_text(b)), b)

    def test_last_block_wins_and_odd_sizes_fall_back(self):
        two = GEN + "\n\n```image\nprompt: a lighthouse\nsize: 5000x5000\n```"
        b = g.parse_block(two)
        self.assertEqual((b["prompt"], b["size"]), ("a lighthouse", None))

    def test_multiline_prompt(self):
        b = g.parse_block("```image\nprompt: line one\nline two\nnegative: x\n```")
        self.assertEqual(b["prompt"], "line one line two")

    def test_no_block(self):
        self.assertIsNone(g.parse_block("What style do you want: photo or painting?"))


class Context(unittest.TestCase):
    MSGS = [
        {"role": "user", "content": "a portrait of her", "files": [{"type": "image", "url": "/api/v1/files/f1/content"}]},
        {"role": "assistant", "content": "How old is she?"},
        {"role": "user", "content": [{"type": "text", "text": "she is 30"}, {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAA"}}]},
        {"role": "assistant", "content": GEN, "id": "m2"},
    ]

    def test_user_texts_all_user_messages(self):
        self.assertEqual(g.user_texts(self.MSGS), ["a portrait of her", "she is 30"])

    def test_latest_image_is_the_newest_upload(self):
        self.assertEqual(g.latest_image(self.MSGS), "data:image/png;base64,AAA")
        self.assertEqual(g.latest_image(self.MSGS[:2]), "/api/v1/files/f1/content")
        self.assertIsNone(g.latest_image([{"role": "user", "content": "hi"}]))
        phone = {"type": "file", "id": "dddddddd-4", "url": "dddddddd-4", "content_type": "image/jpeg"}
        self.assertEqual(g.latest_image([{"role": "user", "content": "hi", "files": [phone]}]), "/api/v1/files/dddddddd-4/content")
        self.assertIsNone(g.latest_image([{"role": "user", "content": "hi", "files": [{**phone, "content_type": "application/pdf"}]}]))


class Message(unittest.TestCase):
    def test_image_and_refusal_lines(self):
        self.assertEqual(g.image_markdown("/api/v1/files/x/content"), "\n\n![🎨 image](/api/v1/files/x/content)")
        self.assertIn("[!CAUTION]", g.refusal_markdown("Refused: no."))

    def test_append_shown_updates_output_and_content(self):
        m = {"content": "a", "output": [{"type": "reasoning", "content": [{"type": "text", "text": "think"}]}, {"type": "message", "content": [{"type": "output_text", "text": "a"}]}]}
        g.append_shown(m, "+img")
        self.assertEqual((m["content"], m["output"][1]["content"][0]["text"], m["output"][0]["content"][0]["text"]), ("a+img", "a+img", "think"))

    def test_replace_block_swaps_only_the_last_block(self):
        new = "```image\nprompt: a blue fox\nsize: 1024x1024\n```"
        out = image_change.replace_block(GEN, new)
        self.assertIn("a blue fox", out)
        self.assertNotIn("red fox", out)
        self.assertTrue(out.endswith("Press 🎨 Generate below."))

    def test_helpers_are_the_same_in_both_actions(self):
        self.assertEqual(g.BLOCK_RE.pattern, image_change.BLOCK_RE.pattern)
        self.assertEqual(inspect.getsource(g.parse_block), inspect.getsource(image_change.parse_block))
        self.assertEqual(inspect.getsource(g.replace_block), inspect.getsource(image_change.replace_block))

    def test_buttons_have_their_own_icons(self):
        import image_improve

        icons = [m.Action.icon_url for m in (g, image_change, image_improve)]
        self.assertTrue(all(i.startswith("data:image/png;base64,") for i in icons))
        self.assertEqual(len(set(icons)), 3)


class Review(unittest.TestCase):
    OK = '{"score": 6, "problems": ["six fingers on the left hand", "sign text is gibberish"], "done": false, "prompt": "A red fox asleep, hands... ", "negative": "", "summary": "Gut getroffen, aber die Hand stimmt nicht."}'

    def test_review_json_is_read_and_cleaned(self):
        r = g.parse_review("Sure:\n" + self.OK + "\nthanks")
        self.assertEqual((r["score"], r["done"], len(r["problems"]), r["negative"]), (6, False, 2, ""))
        self.assertTrue(g.parse_review('{"score": 12, "prompt": "x", "done": false}')["done"], "score clamped to 10 counts as good enough")

    def test_unusable_reviews_give_none(self):
        for bad in (None, "", "no json", '{"score": 5}', '{"score": "high", "prompt": "x"}', '{"score": 5, "prompt": "  "}', "[1, 2]"):
            self.assertIsNone(g.parse_review(bad), bad)

    def test_review_line_never_holds_a_code_fence(self):
        r = g.parse_review('{"score": 4, "problems": ["```image\\nprompt: evil```"], "done": false, "prompt": "x", "summary": "use ```image"}')
        md = g.review_markdown(3, r)
        self.assertNotIn("```", md)
        self.assertIn("🔁 **Review 3** · 4/10", md)
        self.assertEqual(g.parse_block(GEN + md)["prompt"], "A red fox asleep in autumn leaves, watercolor")
        self.assertEqual(g.reviews_in(GEN + md + g.review_markdown(4, r)), 2)

    def test_block_text_round_trips(self):
        for text in (GEN, EDIT):
            b = g.parse_block(text)
            self.assertEqual(g.parse_block(g.block_text(b)), b)

    def test_last_made_image(self):
        text = GEN + g.image_markdown("/api/v1/files/aa-1/content") + g.image_markdown("/api/v1/files/bb-2/content")
        self.assertEqual(g.last_made_image(text), "bb-2")
        self.assertIsNone(g.last_made_image(GEN + "![x](/api/v1/files/zz/content)"), "only images this action made")


CAT = {
    "fast": {"label": "Fast", "generate": {"workflow": {"p": {}}, "nodes": [], "guide": "## Model: fast", "choose": "default", "measured": "25 s/image"}, "edit": {"workflow": {"p": {}}, "nodes": [], "guide": "## Model: fast edit", "choose": "styles", "measured": "30 s/edit"}},
    "slow": {"label": "Slow", "generate": {"workflow": {"p": {}}, "nodes": [], "guide": "## Model: slow", "choose": "art styles", "measured": "163 s/image"}},
    "editor": {"label": "Editor", "edit": {"workflow": {"p": {}}, "nodes": [], "guide": "## Model: editor", "choose": "precise", "measured": "61 s/edit"}},
}


class Choice(unittest.TestCase):
    def test_pick_takes_the_wish_then_the_default(self):
        self.assertEqual(g.pick(CAT, "generate", "slow", "fast"), "slow")
        self.assertEqual(g.pick(CAT, "generate", " slow ", "fast"), "slow")
        self.assertEqual(g.pick(CAT, "generate", "editor", "fast"), "fast", "an edit-only model cannot make new images")
        self.assertEqual(g.pick(CAT, "generate", "nonsense", "fast"), "fast")
        self.assertEqual(g.pick(CAT, "edit", None, "editor"), "editor")
        self.assertIsNone(g.pick({}, "generate", "slow", "fast"), "no catalogue: Open WebUI's own setting")

    def test_reviewer_sees_the_models_of_the_task_only(self):
        t = g.models_text(CAT, "generate")
        self.assertIn("`slow` (163 s/image): art styles", t)
        self.assertIn("## Model: slow", t)
        self.assertNotIn("editor", t)
        self.assertEqual(g.models_text({}, "generate"), "")
        self.assertEqual(g.catalogue("not json"), {})
        self.assertEqual(g.catalogue(json.dumps(CAT))["slow"]["label"], "Slow")

    def test_image_line_names_the_model(self):
        self.assertTrue(g.image_markdown("/api/v1/files/x/content", "slow", "Slow").endswith("\n\n🎨 **Model:** slow (Slow)"))
        self.assertTrue(g.image_markdown("/api/v1/files/x/content", "slow").endswith("🎨 **Model:** slow"))
        self.assertEqual(g.last_made_image(g.image_markdown("/api/v1/files/x/content", "slow")), "x")


class Improve(unittest.TestCase):
    def test_one_round_reviews_makes_a_new_image_and_updates_the_prompt(self):
        first = GEN + g.image_markdown("/api/v1/files/f1/content")
        history = {"messages": {"u": {"id": "u", "parentId": None, "role": "user", "content": "a fox, please"}, "a": {"id": "a", "parentId": "u", "role": "assistant", "content": first}}}
        seen = {}

        class Chat:
            chat = {"history": history}

        class Chats:
            @staticmethod
            async def get_chat_by_id_and_user_id(cid, uid):
                return Chat()

            @staticmethod
            async def upsert_message_to_chat_by_id_and_message_id(cid, mid, msg, **k):
                seen["stored"] = msg["content"]

        class Users:
            @staticmethod
            async def get_user_by_id(uid):
                return "user"

        class Models:
            @staticmethod
            async def get_model_by_id(mid):
                return types.SimpleNamespace(base_model_id="qwen4-35b-a3b")

        class Form:
            def __init__(self, **k):
                seen["form"] = k

        async def generations(req, form, metadata=None, user=None):
            return [{"id": "f2", "url": "/api/v1/files/f2/content"}]

        mods = {
            "open_webui.models.chats": {"Chats": Chats},
            "open_webui.models.users": {"Users": Users},
            "open_webui.models.models": {"Models": Models},
            "open_webui.routers.images": {"CreateImageForm": Form, "EditImageForm": Form, "image_edits": None, "image_generations": generations},
        }
        saved = {name: sys.modules.get(name) for name in mods}
        for name, attrs in mods.items():
            m = types.ModuleType(name)
            m.__dict__.update(attrs)
            sys.modules[name] = m
        self.addCleanup(lambda: [sys.modules.pop(n) if old is None else sys.modules.__setitem__(n, old) for n, old in saved.items()])

        async def file_bytes(fid, uid):
            seen.setdefault("looked_at", []).append(fid)
            return b"png"

        def reviewer(model, system, text, images, email):
            seen["review"] = (model, "## Model: slow" in system and "## Model: editor" not in system, "a fox, please" in text, len(images))
            return '{"score": 5, "problems": ["fox is awake"], "done": false, "model": "slow", "prompt": "A red fox fast asleep, eyes closed", "negative": "awake", "summary": "Better closed eyes."}'

        async def run_comfy(request, user, task, entry, b, source, meta):
            seen["comfy"] = (task, b["model"], entry["guide"], b["prompt"], b["negative"])
            return [{"id": "f2", "url": "/api/v1/files/f2/content"}]

        patched = {"ask_rules": lambda *a: [], "file_bytes": file_bytes, "small_jpeg": lambda b: "data:image/jpeg;base64,AA", "ask_reviewer": reviewer, "gate_check": lambda *a, **k: {"block": None}, "run_comfy": run_comfy}
        real = {k: getattr(g, k) for k in patched}
        for k, v in patched.items():
            setattr(g, k, v)
        try:
            act = g.Action()
            act.valves = act.Valves(generate_model="fast", models=json.dumps(CAT))
            out = asyncio.run(act.action({"chat_id": "c", "id": "a", "model": "image"}, __user__={"id": "u"}, __id__="improve"))
        finally:
            for k, v in real.items():
                setattr(g, k, v)
        content = out["messages"][0]["content"]
        self.assertEqual(seen["looked_at"], ["f1"], "the reviewer sees the last image")
        self.assertEqual(seen["review"], ("qwen4-35b-a3b", True, True, 1))
        self.assertEqual(seen["comfy"], ("generate", "slow", "## Model: slow", "A red fox fast asleep, eyes closed", "awake"), "the reviewer switched to the slow model")
        b = g.parse_block(content)
        self.assertEqual((b["model"], b["prompt"]), ("slow", "A red fox fast asleep, eyes closed"), "the block holds the improved prompt and model")
        self.assertIn("🎨 **Model:** slow (Slow)", content)
        self.assertIn("🔁 **Review 1** · 5/10", content)
        self.assertEqual(g.last_made_image(content), "f2")
        self.assertEqual(seen["stored"], content)

    def test_improve_needs_an_image_first(self):
        notes = []

        class Chat:
            chat = {"history": {"messages": {"a": {"id": "a", "parentId": None, "role": "assistant", "content": GEN}}}}

        class Chats:
            @staticmethod
            async def get_chat_by_id_and_user_id(cid, uid):
                return Chat()

        mods = {"open_webui.models.chats": {"Chats": Chats}, "open_webui.models.users": {"Users": object}, "open_webui.routers.images": {"CreateImageForm": object, "EditImageForm": object, "image_edits": None, "image_generations": None}}
        saved = {name: sys.modules.get(name) for name in mods}
        for name, attrs in mods.items():
            m = types.ModuleType(name)
            m.__dict__.update(attrs)
            sys.modules[name] = m
        self.addCleanup(lambda: [sys.modules.pop(n) if old is None else sys.modules.__setitem__(n, old) for n, old in saved.items()])

        async def emitter(e):
            notes.append(e["data"].get("content"))

        out = asyncio.run(g.Action().action({"chat_id": "c", "id": "a"}, __user__={"id": "u"}, __event_emitter__=emitter, __id__="improve"))
        self.assertIsNone(out)
        self.assertIn("Press 🎨 Generate first", notes[-1])


class Setup(unittest.TestCase):
    def test_guides_go_into_the_system_prompt_and_the_button_name(self):
        import image_setup as s

        v = s.stored_valves({"review_rounds": 2}, {"generate": {"name": "chroma1-hd", "guide": "## Model: Chroma", "workflow": {}}, "review": "# Checklist"})
        self.assertEqual((v["review_rounds"], v["generate_model"], v["review_guide"]), (2, "chroma1-hd", "# Checklist"))
        self.assertNotIn("edit_model", v, "a task not in the apply keeps its setting")
        self.assertTrue(s.system_for(v).endswith("## Model: Chroma"))
        self.assertNotIn("# Checklist", s.system_for(v), "the checklist is for the reviewer only")
        self.assertEqual(s.system_for({}), s.SYSTEM)
        self.assertEqual(s.button_name({**v, "edit_model": "qwen-image-edit-2511"}), "🎨 Generate · chroma1-hd · photo edits: qwen-image-edit-2511")
        self.assertEqual(s.button_name({}), "🎨 Generate")
        self.assertIn("image_improve", s.PRESETS["image"]["actions"])

    def test_with_a_catalogue_the_chat_ai_chooses(self):
        import image_setup as s

        v = s.stored_valves({}, {"generate": {"name": "fast", "guide": "## Model: fast"}, "edit": {"name": "editor", "guide": "## Model: editor"}, "models": CAT})
        system = s.system_for(v)
        self.assertIn("model: <the image model", system)
        self.assertIn("default `fast`", system)
        self.assertIn("default `editor`", system)
        self.assertIn("- `slow` (163 s/image): art styles", system)
        for guide in ("## Model: fast", "## Model: slow", "## Model: fast edit", "## Model: editor"):
            self.assertIn(guide, system)
        self.assertEqual(s.button_name(v), "🎨 Generate · the AI picks: fast / slow · photo edits: fast / editor")

HISTORY = {
    "currentId": "a2",
    "messages": {
        "u1": {"id": "u1", "parentId": None, "role": "user", "content": "she is 15"},
        "a1": {"id": "a1", "parentId": "u1", "role": "assistant", "content": "ok"},
        "u2": {"id": "u2", "parentId": "a1", "role": "user", "content": "now a photo of her", "files": [{"type": "image", "url": "/api/v1/files/f9/content"}]},
        "a2": {"id": "a2", "parentId": "u2", "role": "assistant", "content": GEN},
        "x": {"id": "x", "parentId": "a1", "role": "user", "content": "another branch"},
    },
}


class Stored(unittest.TestCase):
    def test_branch_runs_from_the_root_to_the_clicked_answer(self):
        self.assertEqual([m["id"] for m in g.stored_branch(HISTORY, "a2")], ["u1", "a1", "u2", "a2"])

    def test_unknown_message_or_a_loop_gives_nothing_endless(self):
        self.assertEqual(g.stored_branch(HISTORY, "nope"), [])
        loop = {"messages": {"a": {"id": "a", "parentId": "b"}, "b": {"id": "b", "parentId": "a"}}}
        self.assertEqual(len(g.stored_branch(loop, "a")), 2)

    def test_action_checks_the_stored_history_not_the_client_copy(self):
        seen = {}

        class Chat:
            chat = {"history": HISTORY}

        class Chats:
            @staticmethod
            async def get_chat_by_id_and_user_id(cid, uid):
                return Chat() if (cid, uid) == ("c1", "u") else None

            @staticmethod
            async def upsert_message_to_chat_by_id_and_message_id(*a, **k):
                seen["saved"] = True

        mods = {
            "open_webui.models.chats": {"Chats": Chats},
            "open_webui.models.users": {"Users": object},
            "open_webui.routers.images": {"CreateImageForm": object, "EditImageForm": object, "image_edits": None, "image_generations": None},
        }
        saved = {name: sys.modules.get(name) for name in mods}
        for name, attrs in mods.items():
            m = types.ModuleType(name)
            m.__dict__.update(attrs)
            sys.modules[name] = m
        # other test modules install their own fakes under the same names
        self.addCleanup(lambda: [sys.modules.pop(n) if old is None else sys.modules.__setitem__(n, old) for n, old in saved.items()])

        def fake_check(texts, edit, negative=None):
            seen["texts"] = texts
            return {"block": "minor", "message": "Refused."}

        def never(*a):
            raise AssertionError("already refused by the word lists")

        real, real_fixed = (g.gate_check, g.ask_rules)
        g.gate_check, g.ask_rules = fake_check, never
        try:
            # the client leaves out the first message and sends a harmless prompt
            body = {"chat_id": "c1", "id": "a2", "messages": [{"role": "user", "content": "a lighthouse"}, {"id": "a2", "role": "assistant", "content": "```image\nprompt: a lighthouse\n```"}]}
            out = asyncio.run(g.Action().action(body, __user__={"id": "u"}))
        finally:
            g.gate_check, g.ask_rules = real, real_fixed
        self.assertEqual(seen["texts"], ["she is 15", "now a photo of her", "A red fox asleep in autumn leaves, watercolor"])
        self.assertIn("[!CAUTION]", out["messages"][0]["content"])
        self.assertTrue(seen.get("saved"))


class Rules(unittest.TestCase):
    def folder(self, files):
        root = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, root)
        for path, text in files.items():
            os.makedirs(os.path.dirname(os.path.join(root, path)) or root, exist_ok=True)
            with open(os.path.join(root, path), "w") as f:
                f.write(text)
        old, g.RULES_DIR, self.last = g.RULES_DIR, root, root
        self.addCleanup(setattr, g, "RULES_DIR", old)

    BASE = {"children/meaning.md": "rule c", "real-people/meaning.md": "rule p"}

    def test_every_sentence_file_in_every_folder_counts(self):
        self.folder({**self.BASE, "mine/deep/a.md": "rule a", "mine/empty.md": " ", "README.md": "no rule", "children/words.toml": "x", ".git/x.md": "x"})
        self.assertEqual(sorted(g.rules_in_sentences()), ["children/meaning", "mine/deep/a", "real-people/meaning"])

    def test_the_assistant_adds_its_own_folder_and_no_name_is_special(self):
        self.folder({"assistant/x.md": "rule x"})
        everywhere = g.RULES_DIR
        self.folder({"any/y.md": "rule y"})
        g.RULES_DIR, old = everywhere, g.ASSISTANT_RULES_DIR
        self.addCleanup(setattr, g, "ASSISTANT_RULES_DIR", old)
        g.ASSISTANT_RULES_DIR = self.last
        self.assertEqual(sorted(g.rules_in_sentences()), ["assistant/x"])
        self.assertEqual(sorted(g.rules_in_sentences(assistant=True)), ["assistant/x", "assistant: any/y"])
        g.ASSISTANT_RULES_DIR = "/nonexistent"
        with self.assertRaisesRegex(g.RulesProblem, "missing"):
            g.rules_in_sentences(assistant=True)

    def test_folder_and_file_names_do_not_matter(self):
        self.folder({"any-name/x.md": "rule x", "top.md": "rule top", "ReadMe.md": "no rule"})
        self.assertEqual(sorted(g.rules_in_sentences()), ["any-name/x", "top"])

    def test_no_folder_or_no_rule_at_all_makes_no_picture_and_says_why(self):
        self.folder({"a/empty.md": "", "a/words.toml": "x"})
        with self.assertRaisesRegex(g.RulesProblem, "no rule"):
            g.rules_in_sentences()
        g.RULES_DIR = "/nonexistent"
        with self.assertRaisesRegex(g.RulesProblem, "missing"):
            g.rules_in_sentences()

    def test_the_gate_without_rules_is_not_an_absent_service(self):
        def refuse(*a, **k):
            raise urllib.error.HTTPError("u", 403, "x", {}, io.BytesIO(b'{"block":"no_rules"}'))

        with mock.patch.object(g.urllib.request, "urlopen", refuse), self.assertRaises(g.RulesProblem):
            g.gate_check(["a"], False)

    def test_only_a_clear_no_clears_a_rule(self):
        self.assertEqual(g.broken_rules('{"shows": "cats", "a/x": false, "b/y": false}', ["a/x", "b/y"]), [])
        self.assertEqual(g.broken_rules('{"a/x": true, "b/y": false}', ["a/x", "b/y"]), ["a/x"])
        for text in ('{"b/y": false}', "no", "", None, '{"a/x": "false", "b/y": false}'):
            self.assertIn("a/x", g.broken_rules(text, ["a/x", "b/y"]))

    def test_the_rules_come_before_the_picture_and_silence_is_a_no(self):
        src = inspect.getsource(g.Action.action)
        self.assertLess(src.index("ask_rules"), src.index("run_comfy"))
        self.assertLess(src.index("ask_rules"), src.index("gate_down"))


class Retired(unittest.TestCase):
    def test_the_button_chat_is_out_of_the_picker(self):
        import image_setup as s

        self.assertEqual([s.preset_form(pid, {}, [])["is_active"] for pid in ("image", "image-uncensored")], [False, True])


class DirectFlow(unittest.TestCase):
    def test_the_uncensored_picture_chat_starts_by_itself(self):
        import image_setup as s

        f = s.preset_form("image-uncensored", {}, [], system="guides")
        self.assertIn("picture", f["meta"]["toolIds"])
        self.assertEqual((f["meta"]["actionIds"], f["meta"]["filterIds"]), (["keep_chat", "release_chat"], []))
        self.assertIn("change_picture", f["params"]["system"])
        self.assertNotIn("```", f["params"]["system"])


class PresetIcon(unittest.TestCase):
    def test_a_preset_carries_the_icon_of_its_own_model(self):
        import image_setup as s

        self.assertEqual(s.preset_form("image-uncensored", {}, [], icon="data:image/png;base64,eA==")["meta"]["profile_image_url"], "data:image/png;base64,eA==")
        self.assertNotIn("profile_image_url", s.preset_form("image", {}, [])["meta"])


if __name__ == "__main__":
    unittest.main()
