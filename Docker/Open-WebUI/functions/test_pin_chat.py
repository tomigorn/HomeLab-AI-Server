import asyncio
import sys
import types
import unittest

CHATS = {}  # chat id -> {"user_id", "pinned"}


class Chat:
    def __init__(self, id):
        self.id, self.pinned = id, CHATS[id]["pinned"]


class FakeChats:
    @staticmethod
    async def get_chat_by_id_and_user_id(id, user_id, db=None):
        return Chat(id) if id in CHATS and CHATS[id]["user_id"] == user_id else None

    @staticmethod
    async def toggle_chat_pinned_by_id(id, db=None):
        CHATS[id]["pinned"] = not CHATS[id]["pinned"]
        return Chat(id)


for name in ("open_webui", "open_webui.models", "open_webui.models.chats"):
    sys.modules[name] = types.ModuleType(name)
sys.modules["open_webui.models.chats"].Chats = FakeChats

import pin_chat  # noqa: E402


class PinChatTest(unittest.TestCase):
    def setUp(self):
        CHATS.clear()
        CHATS["c1"] = {"user_id": "alice", "pinned": False}
        self.events = []

    async def emit(self, event):
        self.events.append(event["data"])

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

    def test_icon_is_png_data_uri(self):
        self.assertTrue(pin_chat.Action.icon_url.startswith("data:image/png;base64,"))


if __name__ == "__main__":
    unittest.main()
