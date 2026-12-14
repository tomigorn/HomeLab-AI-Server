# Checks after purge.py, run inside the open-webui container with the JSON test_setup.py printed as argument: the old uncensored chat and all its traces are gone, the other two chats survive.
import json
import os
import sqlite3
import sys

t = json.loads(sys.argv[1])
db = sqlite3.connect("file:/app/backend/data/webui.db?mode=ro", uri=True)
one = lambda sql, *a: db.execute(sql, a).fetchone()[0]
checks = {
    "old chat gone": one("select count(*) from chat where id = ?", t["old"]) == 0,
    "old messages gone": one("select count(*) from chat_message where chat_id = ?", t["old"]) == 0,
    "view state gone": one("select count(*) from chat_view_state where chat_id = ?", t["old"]) == 0,
    "tag links gone": one("select count(*) from resource_tag where resource_id = ?", t["old"]) == 0,
    "tag gone": one("select count(*) from tag where user_id = ?", t["user"]) == 0,
    "chat_file gone": one("select count(*) from chat_file where chat_id = ?", t["old"]) == 0,
    "file row gone": one("select count(*) from file where id = ?", t["file"]) == 0,
    "file on disk gone": not os.path.exists(t["path"]),
    "feedback gone": one("select count(*) from feedback where user_id = ?", t["user"]) == 0,
    "fresh chat kept": one("select count(*) from chat where id = ?", t["fresh"]) == 1,
    "main chat kept": one("select count(*) from chat where id = ?", t["main"]) == 1,
}
chroma = sqlite3.connect("file:/app/backend/data/vector_db/chroma.sqlite3?mode=ro", uri=True)
checks["vector collection gone"] = chroma.execute("select count(*) from collections where name = ?", (f"file-{t['file']}",)).fetchone()[0] == 0
for name, ok in checks.items():
    print("ok  " if ok else "FAIL", name)
sys.exit(0 if all(checks.values()) else 1)
