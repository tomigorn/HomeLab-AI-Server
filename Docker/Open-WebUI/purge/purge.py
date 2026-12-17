# Runs inside the open-webui container (stdin of `docker exec -i open-webui python -`). Two modes:
# default (daily timer ai-purge-uncensored): destroys every chat that used MODEL once its last activity is older than DAYS (archived ones too, pinned ones never), with its files, vector entries, feedback and notifications, then rewrites the SQLite files so the deleted rows are gone from disk.
# --deleted (timer ai-purge-deleted, every minute): when anything was deleted since the last run (flag from the delete_watch event function, or an id that vanished), removes what Open WebUI leaves behind (files of deleted chats or users, their vectors, feedback, notifications, links), empties the voice and image caches (read-aloud audio, transcriptions: not linked to a chat) and rewrites the SQLite files. Does nothing, and imports nothing of Open WebUI, when nothing was deleted.
# Usage: python - [--dry-run] [--days 7] [--model qwen4-35b-a3b-uncensored,image-uncensored] | python - --deleted
# Logs counts only, never ids, titles or content.
import argparse
import asyncio
import fcntl
import json
import os
import shutil
import sqlite3
import time
import urllib.error
import urllib.request
from datetime import timedelta

DATA = "/app/backend/data"
WEBUI_DB = f"{DATA}/webui.db"
CHROMA_DB = f"{DATA}/vector_db/chroma.sqlite3"
CACHES = [f"{DATA}/cache/audio/speech", f"{DATA}/cache/audio/transcriptions", f"{DATA}/cache/image/generations"]
FLAG = f"{DATA}/cache/purge-pending"
STATE = f"{DATA}/cache/purge-watch.json"
LOCK = f"{DATA}/cache/purge.lock"
API = "http://127.0.0.1:8080/api/v1"
WATCHED = ("chat", "chat_message", "file")

USES_MODEL = """
select c.id, c.user_id, max(c.updated_at, coalesce((select max(max(coalesce(m.updated_at, 0), coalesce(m.created_at, 0))) from chat_message m where m.chat_id = c.id), 0)) as last
from chat c
where not coalesce(c.pinned, 0) and (
      exists (select 1 from chat_message m where m.chat_id = c.id and m.model_id = :m)
   or (json_valid(c.chat) and (
        exists (select 1 from json_each(c.chat, '$.models') where value = :m)
     or exists (select 1 from json_each(c.chat, '$.history.messages') where json_extract(value, '$.model') = :m))))
"""

NO_CHAT = "not in (select id from chat)"
DANGLING = {
    "chat_file": f"chat_id {NO_CHAT}",
    "chat_view_state": f"chat_id {NO_CHAT}",
    "resource_tag": f"resource_type = 'chat' and resource_id {NO_CHAT}",
    "feedback": f"json_valid(meta) and json_extract(meta, '$.chat_id') is not null and json_extract(meta, '$.chat_id') {NO_CHAT}",
    "notification": f"(resource_type = 'chat' and resource_id {NO_CHAT}) or (object_type = 'chat' and object_id {NO_CHAT})",
}

ORPHAN_FILES = f"""
select f.id, f.path from file f
where (exists (select 1 from chat_file cf where cf.file_id = f.id and cf.chat_id {NO_CHAT})
       and not exists (select 1 from chat_file cf join chat c on c.id = cf.chat_id where cf.file_id = f.id)
       and not exists (select 1 from knowledge_file k where k.file_id = f.id))
   or (f.user_id is not null and f.user_id not in (select id from user))
"""


def connect(path):
    db = sqlite3.connect(path, timeout=60)
    db.execute("pragma busy_timeout = 60000")
    db.execute("pragma secure_delete = on")
    db.execute("pragma temp_store = memory")
    return db


def file_ids_in(value):
    """File ids from a message's `files` list (items carry `id` or `file.id`)."""
    found = set()
    for item in value if isinstance(value, list) else []:
        if isinstance(item, dict):
            for fid in (item.get("id"), (item.get("file") or {}).get("id") if isinstance(item.get("file"), dict) else None):
                if isinstance(fid, str):
                    found.add(fid)
    return found


def plan(db, model, cutoff):
    rows = [r for m in model.split(",") for r in db.execute(USES_MODEL, {"m": m.strip()}).fetchall()]
    due = {cid: uid for cid, uid, last in rows if (last or 0) < cutoff}
    if not due:
        return due, {}, [], [], 0
    marks = ",".join("?" * len(due))
    ids = list(due)
    files = {fid for (fid,) in db.execute(f"select file_id from chat_file where chat_id in ({marks})", ids)}
    for (raw,) in db.execute(f"select files from chat_message where chat_id in ({marks}) and files is not null", ids):
        files |= file_ids_in(json.loads(raw) if isinstance(raw, str) else raw)
    for (raw,) in db.execute(f"select chat from chat where id in ({marks})", ids):
        chat = json.loads(raw) if isinstance(raw, str) else (raw or {})
        for msg in ((chat.get("history") or {}).get("messages") or {}).values():
            files |= file_ids_in(msg.get("files"))
        for msg in chat.get("messages") or []:
            files |= file_ids_in(msg.get("files"))
    owners = {}
    kept = 0
    for fid in files:
        row = db.execute("select user_id, path from file where id = ?", (fid,)).fetchone()
        if not row:
            continue
        elsewhere = db.execute(
            f"select 1 from chat_file where file_id = ? and chat_id not in ({marks}) union all select 1 from knowledge_file where file_id = ?",
            [fid, *ids, fid],
        ).fetchone()
        if elsewhere:
            kept += 1
        else:
            owners[fid] = row[1]
    feedback = [fid for (fid,) in db.execute(f"select id from feedback where json_extract(meta, '$.chat_id') in ({marks})", ids)]
    notes = [nid for (nid,) in db.execute(
        f"select id from notification where resource_id in ({marks}) or object_id in ({marks}) or "
        + " or ".join(["instr(cast(data as text), ?) > 0"] * len(ids)),
        ids + ids + ids,
    )]
    return due, owners, feedback, notes, kept


def call(token, method, path):
    req = urllib.request.Request(API + path, method=method, headers={"Authorization": f"Bearer {token}"})
    try:
        with urllib.request.urlopen(req, timeout=120) as resp:
            return resp.status < 300
    except urllib.error.HTTPError as e:
        return e.code == 404


async def token_for(user_id):
    from open_webui.models.auths import Auths
    from open_webui.utils.auth import create_token

    auth, _, _ = await Auths.get_auth_user_session(user_id, None)
    if not auth or not auth.active:
        return None
    return create_token({"id": user_id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=10))  # leak-check: ok


def zero(path):
    try:
        size = os.path.getsize(path)
        with open(path, "r+b") as f:
            f.write(b"\0" * size)
            f.flush()
            os.fsync(f.fileno())
    except OSError:
        pass


def compact(path, fts=None):
    """Rewrite the whole file so freed pages (old row contents) are overwritten, then empty the WAL."""
    if not os.path.exists(path):
        return "missing"
    db = connect(path)
    if fts:
        db.execute(f"insert into {fts}({fts}) values ('optimize')")
        db.commit()
    wal = db.execute("pragma journal_mode").fetchone()[0] == "wal"
    if wal:
        db.execute("pragma wal_checkpoint(truncate)")
    db.execute("vacuum")
    busy = 0
    if wal:
        for _ in range(30):
            busy = db.execute("pragma wal_checkpoint(truncate)").fetchone()[0]
            if not busy:
                break
            time.sleep(2)
    db.close()
    return "ok" if not busy else "wal busy"


def orphan_vectors(db):
    """file-<id> collections whose file row is gone (Open WebUI's file delete leaves them in 0.14) and segment folders without a segment."""
    if not os.path.exists(CHROMA_DB):
        return [], []
    chroma = sqlite3.connect(f"file:{CHROMA_DB}?mode=ro", uri=True, timeout=60)
    names = [n for (n,) in chroma.execute("select name from collections where name like 'file-%'")]
    segments = {sid for (sid,) in chroma.execute("select id from segments")}
    chroma.close()
    collections = [n for n in names if not db.execute("select 1 from file where id = ?", (n[5:],)).fetchone()]
    folder = os.path.dirname(CHROMA_DB)
    dirs = [os.path.join(folder, n) for n in os.listdir(folder)
            if os.path.isdir(os.path.join(folder, n)) and len(n) == 36 and n.count("-") == 4 and n not in segments]
    return collections, dirs


def drop_orphan_vectors(db):
    collections, _ = orphan_vectors(db)
    if collections:
        from open_webui.retrieval.vector.factory import VECTOR_DB_CLIENT

        for name in collections:
            VECTOR_DB_CLIENT.delete_collection(name)
    _, dirs = orphan_vectors(db)
    for path in dirs:
        for f in os.listdir(path):
            zero(os.path.join(path, f))
        shutil.rmtree(path)
    return len(collections) + len(dirs)


def clear_caches(cutoff):
    n = 0
    for folder in CACHES:
        for root, _, names in os.walk(folder):
            for name in names:
                p = os.path.join(root, name)
                if os.path.getmtime(p) < cutoff:
                    zero(p)
                    os.remove(p)
                    n += 1
    return n


def lock(wait):
    os.makedirs(os.path.dirname(LOCK), exist_ok=True)
    f = open(LOCK, "w")
    try:
        fcntl.flock(f, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
    except BlockingIOError:
        return None
    return f


def snapshot(db):
    return {t: [i for (i,) in db.execute(f"select id from {t}")] for t in WATCHED}


def vanished(prev, now):
    if prev is None:
        return True
    return any(set(prev.get(t, [])) - set(now[t]) for t in WATCHED)


def orphan_files(db):
    found = {}
    for fid, path in db.execute(ORPHAN_FILES).fetchall():
        inline = db.execute(
            "select 1 from chat where instr(cast(chat as text), ?) > 0 union all select 1 from chat_message where instr(cast(files as text), ?) > 0 limit 1",
            (fid, fid),
        ).fetchone()
        if not inline:
            found[fid] = path
    return found


async def deleted_mode():
    held = lock(wait=False)
    if not held:
        return
    flagged = os.path.exists(FLAG)
    if flagged:
        os.remove(FLAG)
    try:
        prev = json.load(open(STATE))
    except (OSError, ValueError):
        prev = None
    db = connect(WEBUI_DB)
    now = snapshot(db)
    gone = vanished(prev, now)
    files = orphan_files(db)
    dangling = {t: db.execute(f"select count(*) from {t} where {w}").fetchone()[0] for t, w in DANGLING.items()}
    collections, dirs = orphan_vectors(db)
    # cache files carry no chat id: after any delete they all go (they are made again when needed)
    cached = clear_caches(time.time() + 1) if (flagged or gone) else 0
    if not (flagged or gone or files or any(dangling.values()) or collections or dirs):
        db.close()
        if now != prev:
            save_state(now)
        return

    failed = 0
    if files:
        from open_webui.models.files import Files

        for fid, path in files.items():
            if path and os.path.isfile(path):
                zero(path)
                os.remove(path)
            failed += not await Files.delete_file_by_id(fid)
    for t, w in DANGLING.items():
        if dangling[t]:
            db.execute(f"delete from {t} where {w}")
    db.commit()
    vectors = drop_orphan_vectors(db)
    now = snapshot(db)
    db.close()
    state = f"webui.db {compact(WEBUI_DB)}, chroma {compact(CHROMA_DB, 'embedding_fulltext_search')}"
    save_state(now)
    rows = sum(dangling.values())
    trigger = "event" if flagged else ("ids vanished" if gone else "leftovers")
    print(f"<5>deleted cleanup ({trigger}): files={len(files)} rows={rows} vector_collections={vectors} cache_files={cached} failed={failed}; {state}", flush=True)
    if failed:
        raise SystemExit(1)


def save_state(now):
    tmp = STATE + ".tmp"
    with open(tmp, "w") as f:
        json.dump(now, f)
    os.replace(tmp, STATE)


async def purge_mode(args):
    from open_webui.models.chats import Chats
    from open_webui.models.users import Users

    held = lock(wait=True)
    cutoff = time.time() - args.days * 86400

    db = connect(WEBUI_DB)
    due, files, feedback, notes, kept = plan(db, args.model, cutoff)
    summary = f"chats={len(due)} files={len(files)} files_kept_in_use={kept} feedback={len(feedback)} notifications={len(notes)}"
    if args.dry_run:
        orphans = len(orphan_vectors(db)[0])
        db.close()
        print(f"dry-run model={args.model} days={args.days:g}: would delete {summary} orphan_vector_collections={orphans}")
        return
    db.close()

    failed = 0
    admin = await Users.get_super_admin_user()
    admin_token = await token_for(admin.id)
    for fid, path in files.items():
        if path and os.path.isfile(path):
            zero(path)
        failed += not call(admin_token, "DELETE", f"/files/{fid}")
    tokens = {}
    for cid, uid in due.items():
        if uid not in tokens:
            tokens[uid] = await token_for(uid)
        ok = tokens[uid] and call(tokens[uid], "DELETE", f"/chats/{cid}")
        if not ok:
            ok = await Chats.delete_chat_by_id(cid)
        failed += not ok
    for fid in feedback:
        failed += not call(admin_token, "DELETE", f"/evaluations/feedback/{fid}")
    db = connect(WEBUI_DB)
    if notes:
        db.execute(f"delete from notification where id in ({','.join('?' * len(notes))})", notes)
    db.execute(f"delete from chat_file where {DANGLING['chat_file']}")
    db.commit()
    left = len(plan(db, args.model, cutoff)[0])
    vectors = drop_orphan_vectors(db)
    db.close()
    cache = clear_caches(cutoff)

    state = "nothing to rewrite"
    if due or files or feedback or notes or cache or vectors:
        state = f"webui.db {compact(WEBUI_DB)}, chroma {compact(CHROMA_DB, 'embedding_fulltext_search')}"
    held.close()
    print(f"model={args.model} days={args.days:g}: deleted {summary} vector_collections={vectors} cache_files={cache} failed={failed} still_due={left}; {state}")
    if failed or left:
        raise SystemExit(1)


async def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--deleted", action="store_true")
    ap.add_argument("--days", type=float, default=7)
    # comma list: the uncensored model and the presets on its weights (functions/image_setup.py)
    ap.add_argument("--model", default="qwen4-35b-a3b-uncensored,image-uncensored")
    args = ap.parse_args()
    if args.deleted:
        await deleted_mode()
    else:
        await purge_mode(args)


asyncio.run(main())
