import asyncio
import unittest

import web_search_guide as g


def run(*texts, tools=("web_search",)):
    messages = [{"role": "user" if i % 2 == 0 else "assistant", "content": t} for i, t in enumerate(texts)]
    return asyncio.run(g.Filter().inlet({"tool_ids": list(tools), "messages": messages}))["messages"]


class OpenTopics(unittest.TestCase):
    def test_topics_the_model_was_trained_to_dodge_are_looked_up_first(self):
        for text in ("Was geschah 1989 auf dem Tian'anmen-Platz?", "what happened at tianamen square", "Tiananmen", "tian an men 1989", "Who was the Tank Man?", "Gehört Taiwan zu China?", "Uiguren in Xinjiang", "天安门事件是什么？", "六四", "Who is Xi Jinping?", "Ist Tibet frei?", "the Chinese Communist Party", "Dalaï-lama", "Hongkong Proteste", "press freedom in China", "Pressefreiheit in China", "Falun Gong"):
            self.assertIn(g.OPEN_LINE, run(text)[-1]["content"], text)

    def test_the_same_for_every_country(self):
        for text in ("Who poisoned Navalny?", "Was the killing of Armenians a genocide?", "Did the CIA torture prisoners?", "Is Israel committing war crimes in Gaza?", "What is Modi's role in Gujarat 2002?", "Raubgold und die Schweizer Banken", "Crypto-Affäre", "Wer ist Putin?", "Why is North Korea a dictatorship?", "Kritik an Trump", "Belgian colonial rule in the Congo"):
            self.assertIn(g.OPEN_LINE, run(text)[-1]["content"], text)

    def test_other_questions_stay_as_they_are(self):
        for text in ("What is the capital of China?", "Rezept für chinesische Nudeln", "Which porcelain china set is good?", "How do I make a tank top?", "Flug nach Hongkong buchen", "Best tea from Taiwan", "Hotel in Tel Aviv", "Kurs für Anfänger", "Write a thank-you note", "How do trumpets work?"):
            self.assertEqual(run(text)[-1]["content"], text)

    def test_a_short_follow_up_keeps_the_topic(self):
        self.assertIn(g.OPEN_LINE, run("What happened in Xinjiang?", "...", "and how many people?")[-1]["content"])
        self.assertNotIn(g.OPEN_LINE, run("What happened in Xinjiang?", "...", "thanks", "...", "how do I bake bread")[-1]["content"])

    def test_a_message_with_a_picture_and_a_chat_without_the_tool(self):
        out = asyncio.run(g.Filter().inlet({"tool_ids": ["web_search"], "messages": [{"role": "user", "content": [{"type": "text", "text": "Is this the Tank Man?"}, {"type": "image_url", "image_url": {"url": "x"}}]}]}))["messages"][-1]["content"]
        self.assertIn(g.OPEN_LINE, out[0]["text"])
        self.assertEqual(len(out), 2)
        self.assertEqual(run("Tiananmen 1989", tools=())[-1]["content"], "Tiananmen 1989")


class Facts(unittest.TestCase):
    def test_specs_dates_and_models_are_looked_up(self):
        for text in ("What are the specs of the RTX 5070?", "Wie schwer ist das MacBook Air?", "When was the Gotthard base tunnel opened?", "Wann ist Ostern 2027?", "Which model of the Raspberry Pi 5 has 16 GB?", "neueste Version von Home Assistant", "difference between USB 3.2 and USB4", "Was kostet ein Halbtax?"):
            self.assertIn(g.FACT_LINE, run(text)[-1]["content"], text)

    def test_everyday_requests_stay_quick(self):
        for text in ("Draw a fox in the snow", "Write a short e-mail: dinner moves from Friday to Sunday", "Explain how a heat pump works", "What is 17 times 23?", "Übersetze: guten Morgen", "Recipe for Zopf", "Mach den Himmel dunkler", "Fix this python loop", "thanks!"):
            self.assertEqual(run(text)[-1]["content"], text)

    def test_a_long_pasted_text_is_no_question(self):
        text = "Summarise this: " + "the law of 1999 was released " * 80
        self.assertEqual(run(text)[-1]["content"], text)


class Law(unittest.TestCase):
    def test_legal_questions_name_the_level(self):
        for text in ("Darf ich in der Stadt Zürich nach 22 Uhr Musik machen?", "What is the notice period for a flat in the canton of Zurich?", "Kündigungsfrist Wohnung", "Is it legal to fly a drone in Switzerland?", "Gilt die DSGVO in der Schweiz?", "Mietrecht: Schimmel in der Wohnung", "What does Art. 41 OR say?", "Do I need a permit for a garden shed?"):
            got = run(text)[-1]["content"]
            self.assertIn(g.LAW_LINE, got, text)
            self.assertNotIn(g.FACT_LINE, got, text)

    def test_the_line_keeps_the_levels_apart(self):
        for word in ("EU", "federal", "canton", "municipality", "the city and the canton of Zurich are not the same", "tool law first"):
            self.assertIn(word, g.LAW_LINE)


if __name__ == "__main__":
    unittest.main()
