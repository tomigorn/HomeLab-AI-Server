import os
import unittest

import chat_models

from chat_models import CHAT_BUDGET, DEEP_BUDGET, MAIN_DESCRIPTION, NOT_IN_CHAT, PRESETS, SKILLS, TOOLS, chat_meta, chat_params, off_form, preset_form, read_skill

HERE = os.path.dirname(os.path.abspath(__file__))
BUILTIN = {"knowledge": True, "skills": True, "time": True, "web_search": True}


class Meta(unittest.TestCase):
    def test_the_three_names_can_be_told_apart_on_a_phone(self):
        import assistant
        import image_setup

        names = [assistant.NAME, chat_models.UNCENSORED_NAME, image_setup.PRESETS["image-uncensored"]["name"]]
        self.assertEqual(names, ["Chat", "Uncensored chat", "Uncensored image"])
        # measured 2026-12-25: 125 px fit on the phone button
        self.assertTrue(all(len(n) <= 17 for n in names))
        for text in (chat_models.UNCENSORED_DESCRIPTION, image_setup.PRESETS["image-uncensored"]["description"]):
            self.assertIn("Deleted 7 days after the last message unless 📌 Keep", text)

    def test_tools_skills_and_no_builtin_tools(self):
        m = chat_meta({"builtinTools": BUILTIN, "capabilities": {"vision": True}, "actionIds": ["keep_chat"], "description": "x"})
        self.assertEqual(m["toolIds"], ["web_search", "read_link", "everyday", "picture", "law"])
        self.assertEqual(m["skillIds"], ["web-research", "explain-learn", "writing-email", "code-helper"])
        self.assertEqual(m["capabilities"], {"vision": True, "builtin_tools": False, "web_search": False})
        self.assertEqual(set(m["builtinTools"].values()), {False})
        self.assertEqual((m["actionIds"], m["description"]), (["keep_chat"], "x"))

    def test_empty_meta(self):
        m = chat_meta(None)
        self.assertEqual((m["toolIds"], m["skillIds"]), (TOOLS, SKILLS))

    def test_params_keep_other_custom_params(self):
        p = chat_params({"temperature": 0.7, "custom_params": {"top_k": 20, "reasoning_budget_tokens": 8192}}, CHAT_BUDGET)  # leak-check: ok
        self.assertEqual(p, {"temperature": 0.7, "function_calling": "native", "custom_params": {"top_k": 20, "reasoning_budget_tokens": CHAT_BUDGET}})  # leak-check: ok

    def test_chat_budget_is_short(self):
        self.assertTrue(1000 <= CHAT_BUDGET <= 2048, CHAT_BUDGET)
        self.assertEqual(DEEP_BUDGET, 8192)


class Presets(unittest.TestCase):
    def test_same_weights_no_extra_model(self):
        self.assertEqual(set(PRESETS), {"qwen4-deep", "qwen4-code"})
        for pid in PRESETS:
            f = preset_form(pid, {})
            self.assertEqual(f["base_model_id"], "qwen4-35b-a3b")
            self.assertEqual(f["access_grants"], [{"principal_type": "user", "principal_id": "*", "permission": "read"}])
            self.assertEqual(f["meta"]["toolIds"], TOOLS)

    def test_deep_thinks_long_and_code_has_its_prompt(self):
        deep, code = preset_form("qwen4-deep", {}), preset_form("qwen4-code", {})
        self.assertEqual(deep["name"], "Qwen4 Deep")
        self.assertEqual(code["name"], "Qwen4 Code")
        self.assertEqual(deep["params"]["custom_params"]["reasoning_budget_tokens"], 8192)
        self.assertGreater(code["params"]["custom_params"]["reasoning_budget_tokens"], CHAT_BUDGET)
        self.assertNotIn("system", deep["params"])
        self.assertIn("test", code["params"]["system"].lower())


class Assistant(unittest.TestCase):
    def test_everyone_gets_it_with_every_tool_and_the_thinking_choice(self):
        import assistant

        f = assistant.form({"capabilities": {"vision": True}, "hidden": True, "description": "x"})
        self.assertEqual((f["id"], f["access_grants"][0]["principal_id"], f["is_active"]), ("assistant", "*", True))
        self.assertEqual(f["meta"]["toolIds"], TOOLS)
        self.assertNotIn("hidden", f["meta"])
        options = f["params"]["model_controls"]["thinking"]["options"]
        self.assertEqual([o["params"]["reasoning_budget_tokens"] for o in options.values()], [CHAT_BUDGET, DEEP_BUDGET])


class Picker(unittest.TestCase):
    def test_the_old_entries_are_hidden_not_gone(self):
        for pid in PRESETS:
            f = preset_form(pid, {})
            self.assertEqual((f["meta"]["hidden"], f["is_active"]), (True, True))

    def test_every_entry_has_an_info_text(self):
        self.assertTrue(MAIN_DESCRIPTION)
        for pid in PRESETS:
            self.assertTrue(preset_form(pid, {})["meta"]["description"], pid)

    def test_planner_and_unused_model_are_off_for_everyone(self):
        self.assertEqual(set(NOT_IN_CHAT), {"qwen3.8-flash-next", "laguna-s-2.1"})
        for mid in NOT_IN_CHAT:
            f = off_form(mid)
            self.assertEqual((f["id"], f["base_model_id"], f["is_active"], f["access_grants"]), (mid, None, False, []))
            self.assertTrue(f["meta"]["description"])


class Skills(unittest.TestCase):
    def test_every_skill_file_is_short_and_named(self):
        for sid in SKILLS:
            name, description, content = read_skill(os.path.join(HERE, "skills", sid + ".md"))
            self.assertTrue(name and description, sid)
            self.assertNotIn("---", content)
            self.assertLess(len(content.split()), 110, sid)


if __name__ == "__main__":
    unittest.main()
