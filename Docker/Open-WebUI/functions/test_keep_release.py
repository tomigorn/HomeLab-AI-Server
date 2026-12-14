import asyncio
import sys
import types
import unittest

CHATS = {}  # chat id -> {"user_id", "pinned", "messages"}
UPSERTS = []
LIVE = []  # (message id, content) sent to the open page
LLAMA_CALLS = []


class Chat:
    def __init__(self, id):
        self.id, self.pinned = id, CHATS[id]["pinned"]
        self.chat = {"history": {"messages": CHATS[id].get("messages", {})}}


class FakeChats:
    @staticmethod
    async def get_chat_by_id_and_user_id(id, user_id, db=None):
        return Chat(id) if id in CHATS and CHATS[id]["user_id"] == user_id else None

    @staticmethod
    async def get_chat_by_id(id, db=None):
        return Chat(id) if id in CHATS else None

    @staticmethod
    async def upsert_message_to_chat_by_id_and_message_id(id, message_id, message, *, touch=True):
        UPSERTS.append((id, message_id, touch))
        CHATS[id]["messages"][message_id] = message

    @staticmethod
    async def toggle_chat_pinned_by_id(id, db=None):
        CHATS[id]["pinned"] = not CHATS[id]["pinned"]
        return Chat(id)


for name in ("open_webui", "open_webui.models", "open_webui.models.chats"):
    sys.modules[name] = types.ModuleType(name)
sys.modules["open_webui.models.chats"].Chats = FakeChats


async def fake_get_event_emitter(info, update_db=True):
    async def emit(event):
        LIVE.append((info["message_id"], event["type"], event["data"]["content"], update_db))

    return emit


sys.modules["open_webui.socket"] = types.ModuleType("open_webui.socket")
sys.modules["open_webui.socket.main"] = types.ModuleType("open_webui.socket.main")
sys.modules["open_webui.socket.main"].get_event_emitter = fake_get_event_emitter

import keep_chat  # noqa: E402
import release_chat  # noqa: E402


class KeepReleaseTest(unittest.TestCase):
    def setUp(self):
        CHATS.clear()
        CHATS["c1"] = {"user_id": "alice", "pinned": False, "messages": {}}
        UPSERTS.clear()
        LIVE.clear()
        self.events = []
        self.types = []

    async def emit(self, event):
        self.events.append(event["data"])
        self.types.append(event["type"])

    def press(self, mod, chat_id, user_id):
        asyncio.run(mod.Action().action({"chat_id": chat_id}, {"id": user_id}, self.emit))

    def test_keep_pins_and_is_idempotent(self):
        self.press(keep_chat, "c1", "alice")
        self.assertTrue(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1], {"type": "success", "content": keep_chat.DONE_TEXT})
        self.press(keep_chat, "c1", "alice")
        self.assertTrue(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1], {"type": "info", "content": keep_chat.NOOP_TEXT})
        self.assertIn("already kept", keep_chat.NOOP_TEXT)

    def test_release_unpins_and_is_idempotent(self):
        CHATS["c1"]["pinned"] = True
        self.press(release_chat, "c1", "alice")
        self.assertFalse(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1], {"type": "success", "content": release_chat.DONE_TEXT})
        self.assertIn("not deleted now", release_chat.DONE_TEXT)
        self.press(release_chat, "c1", "alice")
        self.assertFalse(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1], {"type": "info", "content": release_chat.NOOP_TEXT})
        self.assertIn("not kept", release_chat.NOOP_TEXT)

    def test_noop_rewrites_nothing(self):
        self.chat_with_answers()
        self.press(release_chat, "c1", "alice")
        self.assertEqual(UPSERTS, [])
        self.assertEqual(LIVE, [])
        self.assertEqual(self.types[-2:], ["status", "notification"])

    def test_other_user_cannot_change(self):
        for mod in (keep_chat, release_chat):
            self.press(mod, "c1", "mallory")
            self.assertEqual(self.events[-1]["type"], "error")
        self.assertFalse(CHATS["c1"]["pinned"])
        CHATS["c1"]["pinned"] = True
        self.press(release_chat, "c1", "mallory")
        self.assertTrue(CHATS["c1"]["pinned"])

    def test_unknown_or_unsaved_chat(self):
        for cid in ("nope", "local:abc", ""):
            self.press(keep_chat, cid, "alice")
            self.assertEqual(self.events[-1]["type"], "error")
        self.assertFalse(CHATS["c1"]["pinned"])

    def test_no_user_no_change(self):
        asyncio.run(keep_chat.Action().action({"chat_id": "c1"}, None, self.emit))
        self.assertFalse(CHATS["c1"]["pinned"])

    def chat_with_answers(self, box=None):
        box = box or keep_chat.WARNING
        out = [{"type": "message", "content": [{"type": "output_text", "text": "hi" + box}]}]
        CHATS["c1"]["messages"] = {
            "u1": {"role": "user", "content": "q"},
            "a1": {"role": "assistant", "content": "hi" + box, "output": out},
            "a2": {"role": "assistant", "content": "plain answer, other model"},
        }

    def test_keep_then_release_rewrite_boxes_in_all_answers(self):
        self.chat_with_answers()
        self.press(keep_chat, "c1", "alice")
        m = CHATS["c1"]["messages"]
        self.assertEqual(m["a1"]["content"], "hi" + keep_chat.KEPT)
        self.assertEqual(m["a1"]["output"][0]["content"][0]["text"], "hi" + keep_chat.KEPT)
        self.assertEqual(m["a2"]["content"], "plain answer, other model")
        self.assertEqual(m["u1"]["content"], "q")
        self.assertEqual([u[1] for u in UPSERTS], ["a1"])
        self.assertFalse(UPSERTS[0][2])
        self.press(release_chat, "c1", "alice")
        self.assertEqual(m["a1"]["content"], "hi" + keep_chat.WARNING)

    def test_old_text_variants_are_rewritten(self):
        old = "\n\n> [!WARNING]\n> **📌 KEPT FOREVER: this uncensored chat is pinned and will NOT be deleted automatically. Press 📌 again to unpin.**"
        self.chat_with_answers(old)
        CHATS["c1"]["pinned"] = True
        self.press(release_chat, "c1", "alice")
        self.assertEqual(CHATS["c1"]["messages"]["a1"]["content"], "hi" + release_chat.WARNING)

    def test_live_refresh_status_and_toast(self):
        self.chat_with_answers()
        self.press(keep_chat, "c1", "alice")
        self.assertEqual(LIVE, [("a1", "chat:message", "hi" + keep_chat.KEPT, False)])
        self.assertEqual(self.types[-2:], ["status", "notification"])
        self.assertEqual(self.events[-2], {"description": keep_chat.DONE_TEXT, "done": True})

    def test_box_texts(self):
        self.assertEqual(keep_chat.WARNING_LINE, "⚠️ UNCENSORED: this chat is deleted 7 days after the last message unless you press 📌 Keep. Deleting is final.")
        self.assertEqual(keep_chat.KEPT_LINE, "📌 KEPT FOREVER: this uncensored chat will NOT be deleted automatically. Press 🗑️ Release to let it be deleted 7 days after the last message.")

    def test_texts_match_answer_stats_and_each_other(self):
        import answer_stats

        for mod in (keep_chat, release_chat):
            self.assertEqual((mod.WARNING, mod.KEPT), (answer_stats.WARNING, answer_stats.KEPT))
            for box in (mod.WARNING, mod.KEPT):
                self.assertTrue(mod.BOX_RE.search("x" + box))
                self.assertEqual(answer_stats.strip_footer("x" + box), "x")
        self.assertEqual(keep_chat.BOX_RE.pattern, release_chat.BOX_RE.pattern)

    def test_metadata_and_icons(self):
        for mod, title, desc in (
            (keep_chat, "📌 Keep", "📌 Keep this chat (never deleted automatically)"),
            (release_chat, "🗑️ Release", "🗑️ Release: delete 7 days after the last message"),
        ):
            src = open(mod.__file__).read()
            self.assertIn("title: " + title + "\n", src)
            self.assertIn("description: " + desc + "\n", src)
            self.assertTrue(mod.Action.icon_url.startswith("data:image/png;base64,"))
            self.assertNotIn("llama", src.lower())
        self.assertNotEqual(keep_chat.ICON, release_chat.ICON)


if __name__ == "__main__":
    unittest.main()
