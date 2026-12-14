import asyncio
import os
import tempfile
import unittest

import delete_watch


class DeleteWatchTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        delete_watch.FLAG = os.path.join(self.dir.name, "cache", "purge-pending")

    def tearDown(self):
        self.dir.cleanup()

    def fire(self, name):
        asyncio.run(delete_watch.Event().event(__event_name__=name))

    def test_delete_events_set_the_flag(self):
        for name in ("chat.deleted", "chat.all_deleted", "message.deleted", "file.deleted", "folder.deleted", "user.deleted"):
            self.fire(name)
            self.assertTrue(os.path.exists(delete_watch.FLAG), name)
            os.remove(delete_watch.FLAG)

    def test_other_events_do_not(self):
        for name in ("chat.created", "chat.pinned", "chat.archived", "message.created"):
            self.fire(name)
        self.assertFalse(os.path.exists(delete_watch.FLAG))


if __name__ == "__main__":
    unittest.main()
