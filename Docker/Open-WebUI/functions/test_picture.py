import asyncio
import base64
import datetime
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


class p_rules(Exception):
    pass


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

    CHAT = [user("more cats", F1), made(F2), user("bigger"), made(F3), user("red hats"), made("/api/v1/files/dddddddd-1/content"), user("hm"), made()]
    V3 = "/api/v1/files/dddddddd-1/content"

    def test_the_newest_picture_is_the_start_until_the_user_goes_back(self):
        self.assertEqual(p.choose_pictures(self.CHAT, "latest"), [self.V3])
        self.assertEqual(p.choose_pictures(self.CHAT, "original"), [F1])
        self.assertEqual(p.choose_pictures(self.CHAT, "1 back"), [F3])
        self.assertEqual(p.choose_pictures(self.CHAT, "2 back"), [F2])
        self.assertEqual(p.choose_pictures(self.CHAT, "3 back"), [F1], "before the first version comes the original")
        self.assertEqual(p.choose_pictures(self.CHAT, "9 back"), [F1])

    def test_the_original_of_several_uploads_is_all_of_them(self):
        self.assertEqual(p.choose_pictures([user("old", F3), made(F3), user("swap", F1, F2), made(self.V3), user("take the originals"), made()], "original"), [F1, F2])
        self.assertEqual(p.choose_pictures([user("draw a fox"), made(F1), user("bigger"), made(F2), user("the first one"), made()], "original"), [F1], "nothing uploaded: the first picture")

    def test_the_users_own_words_decide_where_to_go_on(self):
        for text, want in (
            ("I liked the version before better. but give the cat a hat", "1 back"), ("the previous one was nicer", "1 back"), ("die Version davor war besser", "1 back"), ("nimm das vorherige Bild", "1 back"), ("go back one", "1 back"),
            ("I liked the version 2 images ago", "2 back"), ("take the one two pictures back", "2 back"), ("das von vor 3 Bildern", "3 back"), ("zwei Versionen zurück", "2 back"),
            ("take the original again and add a book", "original"), ("nimm nochmal das Originalbild", "original"), ("start over with my photo", "original"), ("nochmal von vorne", "original"),
        ):
            self.assertEqual(p.wanted_start(text), want, text)
        for text in ("make them bigger", "put the cat before the window", "stell die Lampe davor", "an original Swiss clock on the wall", "a photo from 2 years ago", "remove the image in the background", "das Bild an der Wand soll weg"):
            self.assertIsNone(p.wanted_start(text), text)

    def test_a_described_picture_is_looked_for_among_all(self):
        self.assertTrue(p.described("the one with the red hat"))
        for known in ("latest", "previous", "original", "2 back", "", None, "newest"):
            self.assertFalse(p.described(known), known)
        self.assertEqual(p.all_pictures(self.CHAT), [F1, F2, F3, self.V3])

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
        self.assertEqual(p.read_plan('{"main": 2, "instruction": "Add her from Picture 1"}', 2, "add her"), (2, "Add her from Picture 1", None))
        for text in ('{"main": 5, "instruction": "x"}', '{"main": "2"}', "no", "", None):
            self.assertEqual(p.read_plan(text, 2, "add her"), (1, "add her", None))

    def test_a_swap_names_who_goes_and_who_comes(self):
        text = '{"main": 1, "instruction": "x", "swap": {"old": "man with glasses, 2nd from the left", "new": "the woman from Picture 2"}}'
        self.assertEqual(p.read_plan(text, 2, "x")[2], {"old": "man with glasses, 2nd from the left", "new": "the woman from Picture 2"})
        tall = '{"main": 1, "instruction": "x", "swap": {"old": "man", "new": "her from Picture 2", "height": "the top of her head reaches his chin"}}'
        self.assertEqual(p.read_plan(tall, 2, "x")[2]["height"], "the top of her head reaches his chin")
        self.assertNotIn("height", p.read_plan(tall.replace('"the top of her head reaches his chin"', "null"), 2, "x")[2])
        for swap in ('null', '{}', '"x"', '{"old": "a man", "new": ""}', '{"old": "a man", "new": "a woman"}', '{"old": 3, "new": "Picture 2"}'):
            self.assertIsNone(p.read_plan('{"main": 1, "instruction": "x", "swap": %s}' % swap, 2, "x")[2])


class Gap(unittest.TestCase):
    def test_a_box_is_read_or_there_is_none(self):
        self.assertEqual(p.read_box('```json [{"bbox_2d": [58, 149, 453, 1000], "label": "man"}]```'), [58, 149, 453, 1000])
        for text in ('{"bbox_2d": [453, 149, 58, 1000]}', '{"bbox_2d": [0, 0, 5, 5]}', '{"bbox_2d": [1, 2, 3]}', "none", "", None):
            self.assertIsNone(p.read_box(text))

    def test_the_box_follows_the_editors_own_scaling(self):
        self.assertEqual(p.fitted((1216, 832), [0, 0, 1000, 1000]), ((1248, 832), (0, 0, 1248, 832)))
        self.assertEqual(p.fitted((1024, 1024), [250, 500, 750, 1000]), ((1024, 1024), (256, 512, 512, 512)))
        (w, h), (x, y, bw, bh) = p.fitted((3000, 1000), [0, 0, 1000, 1000])
        self.assertTrue(x >= 0 and y >= 0 and x + bw <= w and y + bh <= h)

    def test_the_old_person_is_cut_out_and_only_the_gap_is_painted(self):
        entry = {"workflow": {
            "scale": {"class_type": "FluxKontextImageScale", "inputs": {"image": ["image", 0]}}, "enc": {"class_type": "VAEEncode", "inputs": {"pixels": ["scale", 0]}},
            "prompt": {"class_type": "TextEncodeQwenImageEditPlus", "inputs": {"image1": ["scale", 0], "image2": ["image2", 0]}},
            "sample": {"class_type": "KSampler", "inputs": {"latent_image": ["enc", 0]}}, "decode": {"class_type": "VAEDecode", "inputs": {}}, "save": {"class_type": "SaveImage", "inputs": {"images": ["decode", 0]}},
        }}
        wf = p.with_gap(entry, (1216, 832), [58, 149, 453, 1000])["workflow"]
        self.assertEqual((wf["enc"]["inputs"]["pixels"], wf["prompt"]["inputs"]["image1"], wf["prompt"]["inputs"]["image2"]), (["gap", 0], ["gap", 0], ["image2", 0]))
        self.assertEqual(wf["sample"]["inputs"]["latent_image"], ["room", 0])
        self.assertEqual(wf[wf["save"]["inputs"]["images"][0]]["inputs"]["destination"], ["scale", 0])
        self.assertNotIn("gap", entry["workflow"])
        for node in wf.values():
            for v in node["inputs"].values():
                if isinstance(v, list):
                    self.assertTrue(v[0] in wf or v[0].startswith("image"), v)

    def test_one_person_changes_without_being_cut_out(self):
        entry = {"workflow": {n: {"class_type": "KSampler" if n == "sample" else "TextEncodeQwenImageEditPlus" if n == "prompt" else n, "inputs": {"image1": ["scale", 0]} if n == "prompt" else {}} for n in ("scale", "enc", "sample", "decode", "save", "prompt")}}
        wf = p.with_gap(entry, (1216, 832), [58, 149, 453, 1000], cut=False)["workflow"]
        self.assertNotIn("gap", wf)
        self.assertEqual((wf["prompt"]["inputs"]["image1"], wf["sample"]["inputs"]["latent_image"], wf["save"]["inputs"]["images"]), (["scale", 0], ["room", 0], ["paste", 0]))

    def test_a_workflow_that_looks_different_is_left_alone(self):
        self.assertIsNone(p.with_gap({"workflow": {"sample": {"class_type": "KSampler", "inputs": {}}}}, (100, 100), [0, 0, 500, 500]))


class Check(unittest.TestCase):
    def test_only_a_clear_no_counts(self):
        self.assertEqual(p.read_check('{"done": false, "seen": "the woman is missing"}'), (False, "the woman is missing"))
        for text in ('{"done": true}', "no json", "", None, "{broken"):
            self.assertEqual(p.read_check(text), (True, ""))


class Estimate(unittest.TestCase):
    def setUp(self):
        p.TOOK.clear()

    def test_the_wait_for_others(self):
        for queue, want in (({}, 0), ({"running": 0, "waiting": 0}, 0), ({"running": 2, "waiting": 0}, 30), ({"running": 3, "waiting": 2}, 60), ({"running": 1, "waiting": 0, "image": True}, 90), ({"running": 1, "waiting": 1, "image": True}, 120)):
            self.assertEqual(p.wait_before(queue), want, queue)

    def test_it_learns_from_its_own_pictures(self):
        self.assertEqual(p.usual("part2"), 150)
        for s in (100, 110, 400):
            p.remember("part2", s)
        self.assertEqual((p.usual("part2"), p.usual("part")), (110, 100))
        for s in range(200, 220):
            p.remember("part2", s)
        self.assertEqual(p.usual("part2"), 214)

    def test_the_line_names_the_clock_time_and_the_wait(self):
        at = datetime.datetime(2026, 12, 23, 20, 10, tzinfo=datetime.timezone.utc)
        self.assertEqual(p.ready("en", 0, 150, at), "ready around 21:13 (about 3 min)")
        self.assertEqual(p.ready("en", 60, 150, at), "ready around 21:14 (about 4 min, 1 of them for other chats)")
        self.assertEqual(p.ready("de", 30, 50, at), "fertig etwa um 21:11 (rund 2 Min., davon 1 für andere Chats)")
        self.assertEqual(p.ready("de", 0, 40, at), "fertig etwa um 21:11 (rund 1 Min.)")


class Words(unittest.TestCase):
    def test_legend_says_what_each_picture_is(self):
        self.assertEqual(p.legend("Darker sky", 1, None, False), "Darker sky")
        two = p.legend("Put the laptop on the desk", 2, "Acme Book green", False)
        self.assertIn("Picture 1 is the photo to change", two)
        self.assertIn("Picture 2 shows the real Acme Book green", two)
        self.assertEqual(p.legend("Replace only the man", 2, None, False, planned=True), "Replace only the man. ".strip())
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

    def run_tool(self, method, *args, branch=None, block=False, fail=None, reference=None, readable=True, came_out=lambda n: (True, ""), rule=lambda *a: [], plan=None, found=None, model="assistant", **kw):
        p.COUNTS.clear()
        p.TOLD.clear()
        checks = []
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
            LLAMA="", RulesProblem=p_rules, ask_rules=rule, stored_branch=lambda h, m: branch, user_texts=lambda b: [m["content"] for m in b if m["role"] == "user" and m.get("content")], language=lambda t: "en",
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

        with mock.patch.dict(sys.modules, mods), mock.patch.object(p, "base", base), mock.patch.object(p, "find_reference", find), mock.patch.object(p, "upright", lambda d, *a: d.decode()), mock.patch.object(p, "check_change", lambda *a: checks.append(1) or came_out(len(checks))), mock.patch.object(p, "ask_queue", lambda: {"running": 1, "waiting": 0}), mock.patch.object(p, "plan_pictures", plan or (lambda photos, change, *a: (1, change, None))), mock.patch.object(p, "locate", lambda photo, what, *a: calls["look"].append(what) or found), mock.patch.object(p, "with_gap", lambda entry, size, box, cut=True: {**entry, "gap" if cut else "inside": box}):
            out = asyncio.run(getattr(p.Tools(), method)(*args, **kw, __user__={"id": "u"}, __request__=None, __event_emitter__=emit, __metadata__={"chat_id": "c", "message_id": "m"}, __model__={"id": model} if model else None))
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
        out, _, events = self.run_tool("change_picture", "add her", branch=[user("add her", F1), made()], came_out=lambda n: (False, "the woman is missing"))
        self.assertFalse(out["ok"])
        self.assertIn("the woman is missing", out["note"])
        self.assertIn("chat:message:files", [e["type"] for e in events])

    def test_a_failed_change_is_painted_again_with_what_went_wrong(self):
        out, calls, events = self.run_tool("change_picture", "add her", branch=[user("add her", F1), made()], came_out=lambda n: (n > 1, "the woman is missing"))
        self.assertTrue(out["ok"])
        self.assertEqual(len(calls["comfy"]), 2)
        self.assertIn("the woman is missing", calls["comfy"][1]["job"]["prompt"])
        self.assertEqual([e["type"] for e in events].count("chat:message:files"), 1)

    def test_the_status_says_when_it_is_ready(self):
        _, _, events = self.run_tool("change_picture", "add her", branch=[user("add her", F1), made()], came_out=lambda n: (n > 1, "missing"))
        lines = [e["data"]["description"] for e in events if e["type"] == "status"]
        self.assertRegex(lines[0], r"Working on the picture, ready around \d\d:\d\d \(about 3 min, 1 of them for other chats\)")
        self.assertRegex(lines[1], r"Not right yet, painting it once more, ready around \d\d:\d\d")

    def test_a_new_picture_is_painted_once(self):
        _, calls, _ = self.run_tool("make_picture", "a fox", came_out=lambda n: (False, "x"))
        self.assertEqual(len(calls["comfy"]), 1)

    def test_asked_again_the_tool_repeats_what_it_said(self):
        first, _, _ = self.run_tool("change_picture", "add her", branch=[user("add her", F1), made()], came_out=lambda n: (False, "missing"))
        told = p.TOLD["m"]
        self.assertFalse(first["ok"])
        self.assertEqual(json.loads(told), first)

    def test_uploads_in_the_wrong_order(self):
        _, calls, _ = self.run_tool("change_picture", "Add the woman to the group", plan=lambda *a: (2, "Add the woman from Picture 1 to the group in Picture 2", None), branch=[user("add her", F1, F2), made()])
        self.assertEqual(calls["comfy"][0]["source"], [F2, F1])
        self.assertIn("from Picture 2 to the group in Picture 1", calls["comfy"][0]["job"]["prompt"])

    SWAP = staticmethod(lambda *a: (2, "Replace the man in Picture 2 with the woman from Picture 1", {"old": "man with glasses", "new": "the woman from Picture 1"}))

    def test_a_swap_paints_only_where_the_old_person_stood(self):
        _, calls, _ = self.run_tool("change_picture", "swap", plan=self.SWAP, found=((1216, 832), [1, 2, 300, 400]), branch=[user("swap him", F1, F2), made()])
        job = calls["comfy"][0]
        self.assertEqual((calls["look"], job["source"], job["entry"]["gap"]), (["man with glasses"], [F2, F1], [1, 2, 300, 400]))
        self.assertIn("Put the woman from Picture 2 exactly there", job["job"]["prompt"])
        self.assertNotIn("Replace", job["job"]["prompt"])

    def test_a_swap_is_planned_whatever_the_model_says_about_an_earlier_picture(self):
        kw = {"onto": "previous", "plan": self.SWAP, "found": ((1216, 832), [1, 2, 300, 400])}
        _, calls, _ = self.run_tool("change_picture", "swap", branch=[user("swap him", F1, F2), made()], **kw)
        self.assertEqual((calls["comfy"][0]["source"], "gap" in calls["comfy"][0]["entry"]), ([F2, F1], True))

    def test_the_picture_before_stays_the_one_that_is_changed(self):
        before = [user("draw a group"), made(F3), user("swap him for her", F1), made()]
        _, calls, _ = self.run_tool("change_picture", "swap", onto="previous", plan=self.SWAP, found=((1216, 832), [1, 2, 300, 400]), branch=before)
        self.assertEqual((calls["comfy"][0]["source"], "gap" in calls["comfy"][0]["entry"]), ([F3, F1], False))
        right = lambda *a: (1, "Replace the man in Picture 1 with her from Picture 2", {"old": "man", "new": "her from Picture 2"})
        _, calls, _ = self.run_tool("change_picture", "swap", onto="previous", plan=right, found=((1216, 832), [1, 2, 300, 400]), branch=before)
        self.assertEqual((calls["comfy"][0]["source"], "gap" in calls["comfy"][0]["entry"]), ([F3, F1], True))

    TALL = staticmethod(lambda *a: (1, "x", {"old": "man", "new": "the woman from Picture 2", "height": "shorter: the top of her head reaches his chin"}))

    def test_a_wanted_height_is_set_in_a_second_pass_on_the_swapped_picture(self):
        kw = {"plan": self.TALL, "found": ((1216, 832), [1, 2, 300, 400]), "branch": [user("swap him, she is 155 cm", F1, F2), made()]}
        out, calls, events = self.run_tool("change_picture", "swap", **kw)
        first, second = calls["comfy"]
        self.assertTrue(out["ok"])
        self.assertEqual((first["source"], second["source"], "gap" in second["entry"]), ([F1, F2], [F3], False))
        self.assertIn("Make the woman shorter: the top of her head reaches his chin, the whole body smaller", second["job"]["prompt"])
        self.assertNotIn("Picture 2", second["job"]["prompt"])
        self.assertEqual([e["type"] for e in events].count("chat:message:files"), 1)

    def test_a_height_that_did_not_come_out_keeps_the_swap_and_is_said(self):
        kw = {"plan": self.TALL, "found": ((1216, 832), [1, 2, 300, 400]), "branch": [user("swap him, she is 155 cm", F1, F2), made()]}
        out, _, events = self.run_tool("change_picture", "swap", came_out=lambda n: (n == 1, "same height"), **kw)
        self.assertTrue(out["ok"])
        self.assertIn("height", out["note"])
        self.assertIn("chat:message:files", [e["type"] for e in events])

    def test_a_swap_without_a_place_goes_the_normal_way(self):
        _, calls, _ = self.run_tool("change_picture", "swap", plan=self.SWAP, branch=[user("swap him", F1, F2), made()])
        self.assertNotIn("gap", calls["comfy"][0]["entry"])
        self.assertIn("Replace the man in Picture 1", calls["comfy"][0]["job"]["prompt"])

    def test_new_clothes_for_one_stay_inside_their_outline(self):
        kw = {"branch": [user("a jacket for her", F1), made()], "found": ((1216, 832), [1, 2, 300, 400])}
        _, calls, _ = self.run_tool("change_picture", "black jacket for the woman with red hair", only="the woman with red hair", **kw)
        self.assertEqual((calls["look"], calls["comfy"][0]["entry"].get("inside")), (["the woman with red hair"], [1, 2, 300, 400]))
        self.assertIn("black jacket", calls["comfy"][0]["job"]["prompt"])
        _, calls, _ = self.run_tool("change_picture", "remove the car", **kw)
        self.assertNotIn("inside", calls["comfy"][0]["entry"])

    def test_back_to_a_described_picture(self):
        seen = []
        with mock.patch.object(p, "find_described", lambda photos, what, *a: seen.append((photos, what)) or 2):
            _, calls, _ = self.run_tool("change_picture", "blue sky", onto="the one with the hat", branch=[user("x", F1), made(F2), user("y"), made(F3), user("the one with the hat, blue sky"), made()])
        self.assertEqual((calls["comfy"][0]["source"], seen), ([F2], [([F1, F2, F3], "the one with the hat")]))

    def test_going_back_works_even_when_the_model_forgets(self):
        chat = [user("x", F1), made(F2), user("y"), made(F3)]
        _, calls, _ = self.run_tool("change_picture", "red hat", branch=[*chat, user("the version before was better, red hat"), made()])
        self.assertEqual(calls["comfy"][0]["source"], [F2])
        _, calls, _ = self.run_tool("change_picture", "red hat", branch=[*chat, user("the version before was better", "/api/v1/files/eeeeeeee-1/content"), made()])
        self.assertEqual(calls["comfy"][0]["source"], ["/api/v1/files/eeeeeeee-1/content"], "a fresh upload is what is meant")

    def test_the_answer_knows_which_picture_was_the_start(self):
        chat = [user("x", F1), made(F2), user("y"), made(F3)]
        out, _, _ = self.run_tool("change_picture", "hat", onto="1 back", branch=[*chat, user("z"), made()])
        self.assertIn("made from version 1 of 2", out["note"])
        out, _, _ = self.run_tool("change_picture", "hat", onto="original", branch=[*chat, user("z"), made()])
        self.assertIn("made from the user's original upload", out["note"])
        out, _, _ = self.run_tool("change_picture", "hat", branch=[*chat, user("z"), made()])
        self.assertNotIn("made from", out["note"])

    def test_sizes_and_groups_are_never_kept_inside_one_outline(self):
        for change, only in (("Make the three cats bigger", "the cats"), ("make her taller", "the woman"), ("a red hat for each cat", "the three cats"), ("Katze grösser", "die Katze")):
            _, calls, _ = self.run_tool("change_picture", change, only=only, branch=[user("x", F1), made()], found=((1216, 832), [1, 2, 300, 400]))
            self.assertNotIn("inside", calls["comfy"][0]["entry"], change)

    def test_which_rules_count_depends_on_the_chat(self):
        for model, family in (("assistant", True), ("qwen4-35b-a3b-uncensored", True), ("", True), ("image-uncensored", False)):
            seen = []
            self.run_tool("make_picture", "a fox", model=model, rule=lambda *a: seen.append(a[-1]) or [])
            self.assertEqual(seen, [family], model)

    def test_missing_rules_are_named(self):
        def broken(*a):
            raise p_rules("the folder rules is missing")

        out, calls, _ = self.run_tool("make_picture", "a fox", rule=broken)
        self.assertIn("the folder rules is missing", out["note"])
        self.assertEqual(calls["comfy"], [])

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
        out, calls, _ = self.run_tool("make_picture", "x", look_up="y", rule=lambda *a: ["children/meaning"])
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
