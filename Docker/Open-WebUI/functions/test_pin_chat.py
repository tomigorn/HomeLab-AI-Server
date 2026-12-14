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

import pin_chat  # noqa: E402


class PinChatTest(unittest.TestCase):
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

    def press(self, chat_id, user_id):
        asyncio.run(pin_chat.Action().action({"chat_id": chat_id}, {"id": user_id}, self.emit))

    def test_pins_then_unpins(self):
        self.press("c1", "alice")
        self.assertTrue(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1], {"type": "success", "content": pin_chat.PINNED_TEXT})
        self.press("c1", "alice")
        self.assertFalse(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1], {"type": "success", "content": pin_chat.UNPINNED_TEXT})

    def test_other_user_cannot_toggle(self):
        self.press("c1", "mallory")
        self.assertFalse(CHATS["c1"]["pinned"])
        self.assertEqual(self.events[-1]["type"], "error")

    def test_unknown_or_unsaved_chat(self):
        for cid in ("nope", "local:abc", ""):
            self.press(cid, "alice")
            self.assertEqual(self.events[-1]["type"], "error")
        self.assertFalse(CHATS["c1"]["pinned"])

    def test_no_user_no_toggle(self):
        asyncio.run(pin_chat.Action().action({"chat_id": "c1"}, None, self.emit))
        self.assertFalse(CHATS["c1"]["pinned"])

    def chat_with_answers(self):
        out = [{"type": "message", "content": [{"type": "output_text", "text": "hi" + pin_chat.WARNING}]}]
        CHATS["c1"]["messages"] = {
            "u1": {"role": "user", "content": "q"},
            "a1": {"role": "assistant", "content": "hi" + pin_chat.WARNING, "output": out},
            "a2": {"role": "assistant", "content": "plain answer, other model"},
        }

    def test_toggle_rewrites_box_in_all_answers_both_ways(self):
        self.chat_with_answers()
        self.press("c1", "alice")
        m = CHATS["c1"]["messages"]
        self.assertEqual(m["a1"]["content"], "hi" + pin_chat.KEPT)
        self.assertEqual(m["a1"]["output"][0]["content"][0]["text"], "hi" + pin_chat.KEPT)
        self.assertEqual(m["a2"]["content"], "plain answer, other model")
        self.assertEqual(m["u1"]["content"], "q")
        self.assertEqual([u[1] for u in UPSERTS], ["a1"])
        self.assertFalse(UPSERTS[0][2])
        self.press("c1", "alice")
        self.assertEqual(m["a1"]["content"], "hi" + pin_chat.WARNING)

    def test_live_refresh_status_and_toast(self):
        self.chat_with_answers()
        self.press("c1", "alice")
        self.assertEqual(LIVE, [("a1", "chat:message", "hi" + pin_chat.KEPT, False)])
        self.assertEqual(self.types[-2:], ["status", "notification"])
        self.assertEqual(self.events[-2], {"description": pin_chat.PINNED_TEXT, "done": True})

    def test_other_user_rewrites_nothing(self):
        self.chat_with_answers()
        self.press("c1", "mallory")
        self.assertEqual(UPSERTS, [])
        self.assertEqual(LIVE, [])
        self.assertIn(pin_chat.WARNING_LINE, CHATS["c1"]["messages"]["a1"]["content"])

    def test_texts_match_answer_stats(self):
        import answer_stats

        self.assertEqual((pin_chat.WARNING, pin_chat.KEPT), (answer_stats.WARNING, answer_stats.KEPT))
        for box in (pin_chat.WARNING, pin_chat.KEPT):
            self.assertTrue(pin_chat.BOX_RE.search("x" + box))
            self.assertEqual(answer_stats.strip_footer("x" + box), "x")

    def test_no_llama_import(self):
        with open(pin_chat.__file__) as f:
            src = f.read()
        self.assertNotIn("llama", src.lower())

    def test_icon_is_png_data_uri(self):
        self.assertTrue(pin_chat.Action.icon_url.startswith("data:image/png;base64,"))


if __name__ == "__main__":
    unittest.main()
