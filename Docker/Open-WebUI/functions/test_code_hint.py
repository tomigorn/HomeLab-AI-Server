import asyncio
import unittest

from answer_stats import Filter as Stats
from code_hint import HINT, Filter, is_big_coding_task

BIG = [
    "build me a web app with login",
    "Build a REST API with a database and user accounts",
    "Create a full-stack todo application with React and FastAPI",
    "write a discord bot that manages roles and has a dashboard",
    "Baue mir eine Webseite mit Login und Datenbank",
    "Programmiere mir eine App für meine Rezepte",
    "Refactor my repo so the services share one config module",
    "Change several files in my project to use the new logger",
    "set up a microservice architecture with docker for my shop",
    "Erstelle ein Projekt mit Backend und Frontend",
]
SMALL = [
    "What is a REST API?",
    "Write a Python function that reverses a string",
    "How do I build a Docker image?",
    "Can you build a regex for email addresses?",
    "Explain how web apps handle login",
    "Fix this line: print 'hi'",
    "What does this error mean: TypeError: 'NoneType' object is not subscriptable",
    "Write a bash script that renames all .txt files to .md",
    "What is the capital of Australia?",
    "Wie schreibe ich eine for-Schleife in Rust?",
    "Write an SQL query that counts users per country",
    "Write a short text for my website about our bakery",
    "Write me a song about a video game",
    "Create a logo idea for my app",
    "Make a shopping list for a birthday party",
    "Schreib einen Text für unsere Webseite",
    "Build a marketing plan for my shop",
]


class Detection(unittest.TestCase):
    def test_big_tasks_are_found(self):
        for p in BIG:
            self.assertTrue(is_big_coding_task(p), p)

    def test_small_questions_are_not(self):
        for p in SMALL:
            self.assertFalse(is_big_coding_task(p), p)

    def test_long_pasted_code_counts_as_big(self):
        code = "```python\n" + "x = 1\n" * 250 + "```\nadd type hints everywhere"
        self.assertTrue(is_big_coding_task(code))
        three_files = "\n".join(f"`f{i}.py`\n```python\npass\n```" for i in range(3)) + "\nmake these work together"
        self.assertTrue(is_big_coding_task(three_files))


def chat(prompt, answer="Sure.", model="qwen4-35b-a3b"):
    return {"model": model, "messages": [{"role": "user", "content": prompt}, {"role": "assistant", "content": answer}]}


class Outlet(unittest.TestCase):
    def outlet(self, body):
        return asyncio.run(Filter().outlet(body))

    def test_hint_is_added_at_the_end_for_a_big_task(self):
        out = self.outlet(chat("build me a web app with login"))
        self.assertEqual(out["messages"][-1]["content"], "Sure." + HINT)

    def test_hint_text(self):
        self.assertIn("💻", HINT)
        self.assertNotIn("Qwen4 Code", HINT)
        self.assertIn("https://wiki.holy-grail.ch/ai/coding/", HINT)
        self.assertIn("🎯", HINT)

    def test_no_hint_for_a_small_question(self):
        self.assertEqual(self.outlet(chat("What is a REST API?"))["messages"][-1]["content"], "Sure.")

    def test_no_hint_in_the_code_entry(self):
        self.assertEqual(self.outlet(chat("build me a web app with login", model="qwen4-code"))["messages"][-1]["content"], "Sure.")

    def test_output_items_get_it_too(self):
        body = chat("build me a web app with login")
        body["messages"][-1]["output"] = [{"type": "message", "content": [{"type": "output_text", "text": "Sure."}]}]
        out = self.outlet(body)
        self.assertEqual(out["messages"][-1]["output"][0]["content"][0]["text"], "Sure." + HINT)

    def test_added_once(self):
        body = self.outlet(chat("build me a web app with login"))
        self.assertEqual(self.outlet(body)["messages"][-1]["content"].count("💻"), 1)

    def test_runs_before_the_speed_line(self):
        self.assertLess(Filter.Valves().priority, 0)

    def test_inlet_strips_it_from_the_history_with_the_speed_line_after_it(self):
        footer = "\n\n---\n*⏱ 3.0 s total · ⚡ 40.0 tok/s · 120 tokens in 3.0 s*"
        body = {"messages": [{"role": "user", "content": "build me a web app"}, {"role": "assistant", "content": "Sure." + HINT + footer}, {"role": "user", "content": "go on"}]}
        out = asyncio.run(Stats().inlet(asyncio.run(Filter().inlet(body))))
        self.assertEqual(out["messages"][1]["content"], "Sure.")


if __name__ == "__main__":
    unittest.main()
