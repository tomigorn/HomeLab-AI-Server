"""How well coding-auto sorts: 30 invented tasks, the wanted level next to each. Uses the prompt from the queue's own source.
On ai-server: python3 sort.py <coding.rs> <key file> [url]"""
import json
import re
import sys
import time
import urllib.request

TASKS = [
    ("normal", "What does the ? operator do in this Rust function?"),
    ("normal", "Fix the typo 'recieve' in the error message in src/mail.rs."),
    ("normal", "Rename the function getUser to fetchUser everywhere."),
    ("normal", "cargo check says: error[E0308]: mismatched types, expected `u32`, found `usize` in src/lib.rs line 42. Fix it."),
    ("normal", "Add a --version flag to the CLI, clap is already used."),
    ("normal", "Write a function that returns the median of a slice of f64."),
    ("normal", "Add unit tests for parse_date in dates.py."),
    ("normal", "Explain how the login flow in auth.ts works."),
    ("normal", "Change the port from 8080 to 9090 in the compose file and the README."),
    ("normal", "Format the file and remove unused imports."),
    ("normal", "Write a SQL query that lists customers without an order in the last 30 days."),
    ("normal", "The button text should be blue instead of green."),
    ("normal", "Add a docstring to every public function in utils.py."),
    ("normal", "Why does this test fail with 'connection refused'? The server is not started in the test."),
    ("normal", "Convert this for loop into a list comprehension."),
    ("hard", "Rewrite this Python service in Rust with the same HTTP API, config file and tests."),
    ("hard", "Add user accounts with roles, sessions and password reset to the web app."),
    ("hard", "Sometimes, about once a day, the worker hangs and I have no idea why. Find and fix it."),
    ("hard", "Implement a fair queue that serves several users round robin, with priorities, timeouts and cancellation when a client disconnects."),
    ("hard", "Split this 3000 line module into packages without changing behaviour and move the tests along."),
    ("hard", "Your last fix did not work, the same test still fails with a different error. Try again."),
    ("hard", "Build a sync between the local SQLite database and the server that survives being offline and resolves conflicts."),
    ("hard", "Replace the polling with websockets in backend and frontend, with reconnect and a fallback."),
    ("hard", "Implement a B-tree with insert, delete with rebalancing and range iteration."),
    ("hard", "Design and implement a plugin system so that third parties can add importers."),
    ("hard", "Under load two requests sometimes book the same seat. Make the booking safe."),
    ("hard", "Write an interpreter for a small language: lexer, parser, closures, error messages with positions."),
    ("hard", "Migrate the app from REST to GraphQL, the mobile client and the admin page both use it."),
    ("hard", "Make the importer ten times faster, it takes 40 minutes for a 2 GB file and must keep the order of the records."),
    ("hard", "Add multi-tenancy: every table, query, cache key and background job has to know the tenant."),
]
# written after the prompt was last changed, never used to change it
FRESH = [
    ("normal", "Add a dark mode toggle class to the body when the checkbox is on."),
    ("normal", "What is the difference between Arc and Rc?"),
    ("normal", "The log says 'permission denied: /var/log/app.log'. What do I change in the Dockerfile?"),
    ("normal", "Write a bash one-liner that counts lines in all .py files."),
    ("normal", "Add an optional parameter timeout=30 to fetch() and pass it to requests.get."),
    ("normal", "Sort the table by date, newest first."),
    ("normal", "Write a README section on how to install the tool."),
    ("normal", "Replace the deprecated datetime.utcnow() with a timezone aware call."),
    ("hard", "Write a rate limiter shared by several server processes, with burst and per user limits."),
    ("hard", "The memory of the service grows until it is killed after two days. Find out why and fix it."),
    ("hard", "Implement undo and redo for the drawing editor, including grouped actions."),
    ("hard", "Turn this single user desktop app into a client and a server."),
    ("hard", "Write a spreadsheet engine: formulas, dependencies between cells, recalculation in the right order, circular references."),
    ("hard", "Add end to end encryption to the chat, with several devices per user."),
    ("hard", "Implement a job scheduler with cron expressions, time zones and daylight saving changes."),
    ("hard", "Refactor the payment code so that a second provider can be added, without breaking the running subscriptions."),
]


def main():
    with open(sys.argv[1]) as f:
        prompt = json.loads(re.search(r'const SORT: &str = ("(?:[^"\\]|\\.)*");', f.read()).group(1))
    with open(sys.argv[2]) as f:
        key = f.read().split()[0]
    url = (sys.argv[3] if len(sys.argv) > 3 else "http://127.0.0.1:8080") + "/v1/chat/completions"
    for name, tasks in (("tasks", TASKS), ("fresh", FRESH)):
        rate(name, tasks, prompt, key, url)


def rate(name, tasks, prompt, key, url):
    right, times = 0, []
    for want, text in tasks:
        body = {"model": "qwen4-35b-a3b", "messages": [{"role": "system", "content": prompt}, {"role": "user", "content": text}], "max_tokens": 80, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
        t = time.time()
        req = urllib.request.Request(url, json.dumps(body).encode(), {"Authorization": "Bearer " + key, "Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=300) as r:
            got = "hard" if "hard" in json.loads(r.read())["choices"][0]["message"]["content"].rpartition('"level"')[2] else "normal"
        times.append(time.time() - t)
        right += got == want
        if got != want:
            print(f"wanted {want}, got {got}: {text}")
    print(f"{name}: {right} of {len(tasks)} as wanted; seconds: median {sorted(times)[len(times) // 2]:.1f}, longest {max(times):.1f}")


main()
