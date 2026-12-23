import asyncio
import base64
import io
import json
import sys
import types
import unittest
from unittest import mock

import picture as p

F1, F2, F3 = (f"/api/v1/files/{c * 8}-1/content" for c in "abc")


def user(text="x", *urls):
    return {"role": "user", "content": text, "files": [{"type": "image", "url": u} for u in urls]}


def made(*urls):
    return {"role": "assistant", "files": [{"type": "image", "url": u} for u in urls]}


class WhichPicture(unittest.TestCase):
    def test_two_uploads_first_is_changed_second_is_taken_from(self):
        self.assertEqual(p.choose_pictures([user("put the dog on the sofa", F1, F2), made()], "latest"), [F1, F2])

    def test_a_fresh_upload_beats_an_older_picture(self):
        self.assertEqual(p.choose_pictures([user("draw"), made(F1), user("remove the car here", F2), made()], "latest"), [F2])

    def test_an_upload_can_be_an_extra_for_the_picture_before(self):
        self.assertEqual(p.choose_pictures([user("draw a fox"), made(F1), user("give it this hat", F2), made()], "previous"), [F1, F2])
        self.assertEqual(p.choose_pictures([user("remove the hat", F2), made()], "previous"), [F2])

    def test_without_an_upload_the_newest_picture_is_changed(self):
        self.assertEqual(p.choose_pictures([user("x", F1), made(F2), user("darker"), made()], "latest"), [F2])
        self.assertEqual(p.choose_pictures([user("darker"), made()], "latest"), [])

    def test_the_second_change_of_one_answer_builds_on_the_first(self):
        self.assertEqual(p.choose_pictures([user("remove the car, then make it night", F1), made(F2)], "latest"), [F2])

    def test_entries_come_in_several_forms(self):
        self.assertEqual(p.file_url({"type": "image", "id": "cccccccc-3"}), "/api/v1/files/cccccccc-3/content")
        self.assertEqual(p.file_url({"type": "file", "content_type": "image/jpeg", "url": "dddddddd-4", "id": "dddddddd-4"}), "/api/v1/files/dddddddd-4/content")
        self.assertIsNone(p.file_url({"type": "image", "url": "https://example.com/x.png"}))
        self.assertIsNone(p.file_url({"type": "file", "url": F1}))


class Order(unittest.TestCase):
    def test_the_photo_to_change_comes_first_and_the_numbers_follow(self):
        self.assertEqual(p.main_first(["woman", "group"], "Add the woman from Picture 1 to the group in Picture 2", 2), (["group", "woman"], "Add the woman from Picture 2 to the group in Picture 1"))
        self.assertEqual(p.main_first(["a", "b", "c"], "Picture 1, Picture 2 into Picture 3", 3), (["c", "a", "b"], "Picture 2, Picture 3 into Picture 1"))
        for main in (1, 0, 9, None, "2"):
            self.assertEqual(p.main_first(["a", "b"], "Picture 2", main), (["a", "b"], "Picture 2"))


class Plan(unittest.TestCase):
    def test_a_usable_plan_or_the_order_as_it_is(self):
        self.assertEqual(p.read_plan('{"main": 2, "instruction": "Add her from Picture 1"}', 2, "add her"), (2, "Add her from Picture 1"))
        for text in ('{"main": 5, "instruction": "x"}', '{"main": "2"}', "no", "", None):
            self.assertEqual(p.read_plan(text, 2, "add her"), (1, "add her"))


class Check(unittest.TestCase):
    def test_only_a_clear_no_counts(self):
        self.assertEqual(p.read_check('{"done": false, "seen": "the woman is missing"}'), (False, "the woman is missing"))
        for text in ('{"done": true}', "no json", "", None, "{broken"):
            self.assertEqual(p.read_check(text), (True, ""))


class Rule(unittest.TestCase):
    def test_only_a_clear_yes_allows(self):
        self.assertTrue(p.rule_allows('{"allowed": true}'))
        for text in ('{"allowed": false}', "yes", "", None, '{"allowed": maybe}'):
            self.assertFalse(p.rule_allows(text))


class Words(unittest.TestCase):
    def test_legend_says_what_each_picture_is(self):
        self.assertEqual(p.legend("Darker sky", 1, None, False), "Darker sky")
        two = p.legend("Put the laptop on the desk", 2, "Acme Book green", False)
        self.assertIn("Picture 1 is the photo to change", two)
        self.assertIn("Picture 2 shows the real Acme Book green", two)
        new = p.legend("A desk with a laptop", 1, "Acme Book green", True)
        self.assertIn("Picture 1 shows the real Acme Book green", new)
        self.assertNotIn("photo to change", new)

    def test_the_choice_of_a_photo_is_a_number_in_range(self):
        self.assertEqual([p.best_number(t, 3) for t in ('{"best": 2}', '{"best": 0}', '{"best": 9}', "none", None)], [2, 0, 0, 0, 0])

    def test_a_new_picture_from_references_starts_on_an_empty_canvas(self):
        entry = {"workflow": {"sample": {"class_type": "KSampler", "inputs": {"latent_image": ["enc", 0]}}}}
        out = p.on_blank(entry, "1216x832")
        self.assertEqual(out["workflow"]["blank"]["inputs"], {"width": 1216, "height": 832, "batch_size": 1})
        self.assertEqual(out["workflow"]["sample"]["inputs"]["latent_image"], ["blank", 0])
        self.assertEqual(entry["workflow"]["sample"]["inputs"]["latent_image"], ["enc", 0])


try:
    from PIL import Image
except ImportError:
    Image = None


@unittest.skipIf(Image is None, "Pillow only in the container")
class Uploads(unittest.TestCase):
    def test_a_phone_photo_is_turned_upright_and_shrunk(self):
        img = Image.new("RGB", (4000, 3000), "red")
        exif = img.getexif()
        exif[0x0112] = 6
        buf = io.BytesIO()
        img.save(buf, "JPEG", exif=exif)
        out = Image.open(io.BytesIO(base64.b64decode(p.upright(buf.getvalue()).split(",")[1])))
        self.assertEqual(out.size, (1536, 2048))
        self.assertFalse(out.getexif())

    def test_transparency_becomes_white(self):
        buf = io.BytesIO()
        Image.new("RGBA", (50, 50), (0, 0, 0, 0)).save(buf, "PNG")
        out = Image.open(io.BytesIO(base64.b64decode(p.upright(buf.getvalue()).split(",")[1])))
        self.assertEqual((out.mode, out.getpixel((5, 5))), ("RGB", (255, 255, 255)))


class Run(unittest.TestCase):
    """The tool against stand-ins for Open WebUI and the shared image code."""

    def run_tool(self, method, *args, branch=None, block=False, fail=None, reference=None, readable=True, came_out=(True, ""), rule=lambda *a: True, plan=None, **kw):
        p.COUNTS.clear()
        calls, events = {"check": [], "comfy": [], "look": []}, []
        branch = [user("draw a fox"), made()] if branch is None else branch

        async def url_bytes(url, uid):
            return url.encode() if readable else None

        async def comfy(request, usr, task, entry, b, source, meta):
            calls["comfy"].append({"task": task, "entry": entry, "job": b, "source": source})
            if fail:
                raise RuntimeError(fail)
            return [{"url": F3, "id": "c"}]

        wf = {"workflow": {"sample": {"class_type": "KSampler", "inputs": {}}}}
        cat = {"z-image-turbo": {"generate": {"id": "new"}}, "flux2-klein-4b": {"generate": {}, "edit": {**wf, "id": "look"}}, "qwen-image-edit-2511": {"edit": {**wf, "id": "part"}}}
        g = types.SimpleNamespace(
            LLAMA="", stored_branch=lambda h, m: branch, user_texts=lambda b: [m["content"] for m in b if m["role"] == "user" and m.get("content")], language=lambda t: "en",
            gate_check=lambda texts, edit, neg: calls["check"].append((texts, edit)) or {"block": block}, catalogue=lambda t: cat, pick=lambda c, task, wanted, default: wanted or default, run_comfy=comfy, url_bytes=url_bytes, file_bytes=url_bytes,
        )

        async def base(request):
            return g, types.SimpleNamespace(models="", edit_model="qwen-image-edit-2511", generate_model="other")

        def find(thing, llama, email):
            calls["look"].append(thing)
            return reference

        class Chats:
            async def get_chat_by_id_and_user_id(self, c, u):
                return types.SimpleNamespace(chat={})

            async def add_message_files_by_id_and_message_id(self, c, m, files):
                return files

        class Users:
            async def get_user_by_id(self, u):
                return types.SimpleNamespace(id=u)

        mods = {"open_webui": types.ModuleType("open_webui"), "open_webui.models": types.ModuleType("m"), "open_webui.models.chats": types.SimpleNamespace(Chats=Chats()), "open_webui.models.users": types.SimpleNamespace(Users=Users())}

        async def emit(e):
            events.append(e)

        with mock.patch.dict(sys.modules, mods), mock.patch.object(p, "base", base), mock.patch.object(p, "find_reference", find), mock.patch.object(p, "upright", lambda d, *a: d.decode()), mock.patch.object(p, "check_change", lambda *a: came_out), mock.patch.object(p, "ask_rule", rule), mock.patch.object(p, "plan_pictures", plan or (lambda photos, change, *a: (1, change))):
            out = asyncio.run(getattr(p.Tools(), method)(*args, **kw, __user__={"id": "u"}, __request__=None, __event_emitter__=emit, __metadata__={"chat_id": "c", "message_id": "m"}))
        return json.loads(out), calls, events

    REF = {"data": "web", "source": "https://shop.example.com/x", "title": "Acme Book"}

    def test_make_checks_the_users_words_and_shows_the_picture(self):
        out, calls, events = self.run_tool("make_picture", "a red fox", "wide")
        self.assertTrue(out["ok"])
        self.assertEqual(calls["check"], [(["draw a fox", "a red fox"], False)])
        job = calls["comfy"][0]
        self.assertEqual((job["task"], job["entry"]["id"], job["job"]["size"], job["source"]), ("generate", "new", "1216x832", None))
        self.assertIn("chat:message:files", [e["type"] for e in events])
        self.assertEqual(calls["look"], [])

    def test_a_real_thing_is_looked_up_and_used_as_the_reference(self):
        out, calls, events = self.run_tool("make_picture", "a desk with a laptop", look_up="Acme Book green", reference=self.REF)
        job = calls["comfy"][0]
        self.assertEqual((calls["look"], job["task"], job["entry"]["id"], job["source"]), (["Acme Book green"], "edit", "part", ["web"]))
        self.assertIn("blank", job["entry"]["workflow"])
        self.assertIn("Picture 1 shows the real Acme Book green", job["job"]["prompt"])
        self.assertIn("source", [e["type"] for e in events])
        self.assertIn("Acme Book green", calls["check"][0][0])

    def test_no_real_photo_found_is_said(self):
        out, calls, _ = self.run_tool("make_picture", "a desk with a laptop", look_up="Acme Book green")
        self.assertTrue(out["ok"])
        self.assertIn("from memory", out["note"])
        self.assertEqual(calls["comfy"][0]["task"], "generate")

    def test_second_photo_goes_into_the_first(self):
        _, calls, _ = self.run_tool("change_picture", "Put the dog from Picture 2 on the sofa", branch=[user("dog on sofa", F1, F2), made()])
        job = calls["comfy"][0]
        self.assertEqual((job["source"], job["entry"]["id"]), ([F1, F2], "part"))
        self.assertNotIn("blank", job["entry"]["workflow"])

    def test_a_thing_from_the_web_goes_into_the_upload(self):
        _, calls, _ = self.run_tool("change_picture", "Put the laptop on the desk", look_up="Acme Book green", reference=self.REF, branch=[user("add it", F1), made()])
        self.assertEqual(calls["comfy"][0]["source"], [F1, "web"])
        self.assertIn("Picture 2 shows the real Acme Book green", calls["comfy"][0]["job"]["prompt"])

    def test_a_change_that_did_not_come_out_is_said(self):
        out, _, events = self.run_tool("change_picture", "add her", branch=[user("add her", F1), made()], came_out=(False, "the woman is missing"))
        self.assertFalse(out["ok"])
        self.assertIn("the woman is missing", out["note"])
        self.assertIn("chat:message:files", [e["type"] for e in events])

    def test_uploads_in_the_wrong_order(self):
        _, calls, _ = self.run_tool("change_picture", "Add the woman to the group", plan=lambda *a: (2, "Add the woman from Picture 1 to the group in Picture 2"), branch=[user("add her", F1, F2), made()])
        self.assertEqual(calls["comfy"][0]["source"], [F2, F1])
        self.assertIn("from Picture 2 to the group in Picture 1", calls["comfy"][0]["job"]["prompt"])

    def test_the_time_is_kept_for_the_line_under_the_answer(self):
        p.MADE.clear()
        self.run_tool("make_picture", "a fox")
        self.assertEqual([m for m, _ in p.MADE["m"]], ["z-image-turbo"])

    def test_never_more_pictures_than_slots(self):
        _, calls, _ = self.run_tool("change_picture", "all", look_up="Acme", reference=self.REF, branch=[user("x", F1, F2, F3), made()])
        self.assertEqual(calls["comfy"][0]["source"], [F1, F2, "web"])

    def test_a_new_look_uses_the_other_editor_only_for_one_picture(self):
        _, calls, _ = self.run_tool("change_picture", "as an oil painting", "look", branch=[user("x", F1), made()])
        self.assertEqual(calls["comfy"][0]["entry"]["id"], "look")
        _, calls, _ = self.run_tool("change_picture", "x", "look", branch=[user("x", F1, F2), made()])
        self.assertEqual(calls["comfy"][0]["entry"]["id"], "part")

    def test_refused_makes_nothing_and_looks_nothing_up(self):
        out, calls, _ = self.run_tool("make_picture", "x", look_up="y", block=True)
        self.assertFalse(out["ok"])
        self.assertEqual((calls["comfy"], calls["look"]), ([], []))

    def test_the_own_rule_refuses_even_when_the_gate_has_no_lists(self):
        out, calls, _ = self.run_tool("make_picture", "x", look_up="y", rule=lambda *a: False)
        self.assertFalse(out["ok"])
        self.assertEqual((calls["comfy"], calls["look"]), ([], []))

    def test_a_rule_that_does_not_answer_makes_nothing(self):
        def down(*a):
            raise OSError("down")

        out, calls, _ = self.run_tool("change_picture", "x", branch=[user("x", F1), made()], rule=down)
        self.assertFalse(out["ok"])
        self.assertEqual(calls["comfy"], [])

    def test_no_saved_chat_or_no_picture_makes_nothing(self):
        for method, branch in (("make_picture", []), ("change_picture", None)):
            out, calls, _ = self.run_tool(method, "x", branch=branch)
            self.assertFalse(out["ok"])
            self.assertEqual(calls["comfy"], [])

    def test_an_unreadable_upload_is_said(self):
        out, calls, _ = self.run_tool("change_picture", "x", branch=[user("x", F1), made()], readable=False)
        self.assertIn("could not be read", out["note"])
        self.assertEqual(calls["comfy"], [])

    def test_a_refusal_by_the_gate_during_the_job_is_a_refusal(self):
        out, _, events = self.run_tool("make_picture", "x", fail="403 image_refused")
        self.assertIn("rules", out["note"])
        self.assertEqual(events[-1]["data"]["description"], "Not possible")

    def test_one_picture_per_answer(self):
        p.COUNTS.clear()
        self.assertEqual([p.allowed(m) for m in ("m", "m", "other")], [True, False, True])


if __name__ == "__main__":
    unittest.main()
