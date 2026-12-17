import asyncio
import inspect
import sys
import types
import unittest

import image_change
import image_generate as g

GEN = "Here you go:\n\n```image\nprompt: A red fox asleep in autumn leaves, watercolor\nnegative: blurry, text\nsize: 832x1216\n```\n\nPress 🎨 Generate below."
EDIT = "```image-edit\ninstruction: Replace the grey sky with a sunset, keep the rest\n```"


class Parse(unittest.TestCase):
    def test_generate_block(self):
        b = g.parse_block(GEN)
        self.assertEqual(b, {"kind": "image", "prompt": "A red fox asleep in autumn leaves, watercolor", "negative": "blurry, text", "size": "832x1216"})

    def test_edit_block(self):
        self.assertEqual(g.parse_block(EDIT), {"kind": "image-edit", "prompt": "Replace the grey sky with a sunset, keep the rest", "negative": None, "size": None})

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

        real, g.gate_check = g.gate_check, fake_check
        try:
            # the client leaves out the first message and sends a harmless prompt
            body = {"chat_id": "c1", "id": "a2", "messages": [{"role": "user", "content": "a lighthouse"}, {"id": "a2", "role": "assistant", "content": "```image\nprompt: a lighthouse\n```"}]}
            out = asyncio.run(g.Action().action(body, __user__={"id": "u"}))
        finally:
            g.gate_check = real
        self.assertEqual(seen["texts"], ["she is 15", "now a photo of her", "A red fox asleep in autumn leaves, watercolor"])
        self.assertIn("[!CAUTION]", out["messages"][0]["content"])
        self.assertTrue(seen.get("saved"))


if __name__ == "__main__":
    unittest.main()
