# Checks, run inside the open-webui container with a JSON that test_setup.py or test_delete.py printed as argument.
# After purge.py (test_setup JSON): the old, archived and unpinned uncensored chats and all their traces are gone, the pinned, fresh and main-model chats survive.
# After the delete cleaner (test_delete JSON): the chat deleted by hand left no rows, file or vectors.
import json
import os
import sqlite3
import sys

t = json.loads(sys.argv[1])
db = sqlite3.connect("file:/app/backend/data/webui.db?mode=ro", uri=True)
one = lambda sql, *a: db.execute(sql, a).fetchone()[0]
checks = {}
for key in ("old", "archived", "unpinned", "deleted"):
    if key in t:
        cid = t[key]
        checks[f"{key} chat gone"] = one("select count(*) from chat where id = ?", cid) == 0
        checks[f"{key} messages gone"] = one("select count(*) from chat_message where chat_id = ?", cid) == 0
        checks[f"{key} view state gone"] = one("select count(*) from chat_view_state where chat_id = ?", cid) == 0
        checks[f"{key} tag links gone"] = one("select count(*) from resource_tag where resource_id = ?", cid) == 0
        checks[f"{key} chat_file gone"] = one("select count(*) from chat_file where chat_id = ?", cid) == 0
        checks[f"{key} feedback gone"] = one("select count(*) from feedback where json_extract(meta, '$.chat_id') = ?", cid) == 0
        checks[f"{key} notifications gone"] = one("select count(*) from notification where resource_id = ? or object_id = ?", cid, cid) == 0
checks["user's tags gone"] = one("select count(*) from tag where user_id = ?", t["user"]) == 0
checks["file row gone"] = one("select count(*) from file where id = ?", t["file"]) == 0
checks["file on disk gone"] = not os.path.exists(t["path"])
for key in ("fresh", "main", "pinned"):
    if key in t:
        checks[f"{key} chat kept"] = one("select count(*) from chat where id = ?", t[key]) == 1
if "pinned" in t:
    checks["pinned chat still pinned"] = one("select pinned from chat where id = ?", t["pinned"]) == 1
chroma = sqlite3.connect("file:/app/backend/data/vector_db/chroma.sqlite3?mode=ro", uri=True)
checks["vector collection gone"] = chroma.execute("select count(*) from collections where name = ?", (f"file-{t['file']}",)).fetchone()[0] == 0
for name, ok in checks.items():
    print("ok  " if ok else "FAIL", name)
sys.exit(0 if all(checks.values()) else 1)
