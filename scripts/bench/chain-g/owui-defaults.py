# Open WebUI chat default: thinking with a budget for the given models (run inside the container: docker exec -i open-webui python - <mode> <budget> <model id>... < this file)
# The budget goes into the model's params.custom_params, which Open WebUI adds to every request body unless the request sets it (llama.cpp reads "reasoning_budget_tokens").
# dry    : prints the current params and what apply would set; changes nothing
# apply  : sets params.custom_params.reasoning_budget_tokens; prints the previous params as JSON (one line) for restore
# restore: puts the params printed by apply back (JSON as the last argument, stdin is this script)
# check  : stored value per model + one chat through Open WebUI's own endpoint on the first model: answer not empty, completion tokens <= budget + 4000
import asyncio, json, sys, time, urllib.error, urllib.parse, urllib.request
from datetime import timedelta
from open_webui.models.auths import Auths
from open_webui.models.users import Users
from open_webui.utils.auth import create_token

API = "http://127.0.0.1:8080"
mode, budget = sys.argv[1], int(sys.argv[2])
ids = sys.argv[3:-1] if mode == "restore" else sys.argv[3:]
KEY = "reasoning_budget_tokens"


def call(token, method, path, data=None, timeout=60):
    rq = urllib.request.Request(API + path, method=method, data=json.dumps(data).encode() if data is not None else None,
                                headers={"Authorization": "Bearer " + token, "Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(rq, timeout=timeout) as r:
            return r.status, json.loads(r.read() or b"null")
    except urllib.error.HTTPError as e:
        return e.code, None


async def admin_token():
    admin = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
    return create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=30))  # leak-check: ok


def get(t, mid):
    st, m = call(t, "GET", "/api/v1/models/model?id=" + urllib.parse.quote(mid))
    if st != 200 or not m: raise SystemExit("model %s not found in Open WebUI (http %s)" % (mid, st))
    return m


def with_budget(params):
    p = dict(params or {})
    p["custom_params"] = {**(p.get("custom_params") or {}), KEY: budget}
    return p


async def main():
    t = await admin_token()
    if mode == "dry":
        for mid in ids:
            m = get(t, mid)
            print(json.dumps({"model": mid, "params_now": m.get("params"), "params_after_apply": with_budget(m.get("params"))}))
    elif mode == "apply":
        prev = {mid: get(t, mid).get("params") or {} for mid in ids}
        print(json.dumps(prev), flush=True)
        for mid in ids:
            m = get(t, mid); m["params"] = with_budget(m.get("params"))
            st, _ = call(t, "POST", "/api/v1/models/model/update", m)
            if st != 200: raise SystemExit("update %s: http %s" % (mid, st))
    elif mode == "restore":
        prev = json.loads(sys.argv[-1])
        for mid in ids:
            m = get(t, mid); m["params"] = prev.get(mid, {})
            st, _ = call(t, "POST", "/api/v1/models/model/update", m)
            print("restored", mid, st)
    elif mode == "check":
        ok = True
        for mid in ids:
            v = ((get(t, mid).get("params") or {}).get("custom_params") or {}).get(KEY)
            print(json.dumps({"model": mid, KEY: v})); ok = ok and str(v) == str(budget)
        t0 = time.time()
        st, r = call(t, "POST", "/api/chat/completions", {"model": ids[0], "stream": False, "messages": [
            {"role": "user", "content": "Prove carefully, considering every case, how many positive integers n < 10000 make n^2+1 divisible by 13, then give the number."}]}, timeout=1800)
        u = (r or {}).get("usage") or {}
        c = (((r or {}).get("choices") or [{}])[0].get("message") or {}).get("content") or ""
        ct = u.get("completion_tokens")
        good = st == 200 and bool(c.strip()) and ct is not None and ct <= budget + 4000
        print(json.dumps({"chat_http": st, "seconds": round(time.time() - t0, 1), "completion_tokens": ct, "content_tail": c[-80:], "ok": good}))
        sys.exit(0 if ok and good else 1)


asyncio.run(main())
