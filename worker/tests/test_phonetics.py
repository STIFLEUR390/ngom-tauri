import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from app.pipeline.phonetics import (
    apply_inline_phonetics,
    normalize_for_tts,
    resolve_segment_tts_input,
    strip_phonetic_markup,
)


class TestPhonetics(unittest.TestCase):
    def test_french_loanwords_and_irregular_words(self):
        text = "Monsieur mange un oignon pendant le streaming sur Docker."
        normalized = normalize_for_tts(text, lang="fr")
        self.assertIn("messieu", normalized)
        self.assertIn("ognon", normalized)
        self.assertIn("striming", normalized)
        self.assertIn("dokeur", normalized)

    def test_french_acronyms_and_symbols(self):
        text = "L'API IA utilise 50% du CPU à 14h30 pour 100€."
        normalized = normalize_for_tts(text, lang="fr")
        self.assertIn("a pé i", normalized)
        self.assertIn("i a", normalized)
        self.assertIn("cinquante pour cent", normalized)
        self.assertIn("cé pé u", normalized)
        self.assertIn("quatorze heures trente", normalized)
        self.assertIn("cent euros", normalized)

    def test_english_normalization(self):
        text = "Check the API & nginx at 50% for $20."
        normalized = normalize_for_tts(text, lang="en")
        self.assertIn("A P I", normalized)
        self.assertIn("engine X", normalized)
        self.assertIn("and", normalized)
        self.assertIn("fifty percent", normalized)
        self.assertIn("twenty dollars", normalized)

    def test_inline_phonetic_markup(self):
        raw = "Bienvenue sur [[Ngom|Ngôme]], le projet [[open source|opeun sourss]]."
        self.assertEqual(
            strip_phonetic_markup(raw),
            "Bienvenue sur Ngom, le projet open source.",
        )
        self.assertEqual(
            apply_inline_phonetics(raw),
            "Bienvenue sur Ngôme, le projet opeun sourss.",
        )
        normalized = normalize_for_tts(raw, lang="fr")
        self.assertIn("Ngôme", normalized)
        self.assertIn("opeun sourss", normalized)

    def test_resolve_segment_tts_input_with_override_and_ipa(self):
        seg = {
            "id": 1,
            "translated_text": "Bonjour Monsieur",
            "phonetic_text": "ipa:bɔ̃ʒuʁ məsjø",
        }
        kokoro_text, is_phonemes = resolve_segment_tts_input(seg, "fr", allow_ipa=True)
        self.assertTrue(is_phonemes)
        self.assertEqual(kokoro_text, "bɔ̃ʒuʁ məsjø")

        # NeuTTS does not accept raw IPA; should fall back to normalized translated_text
        neutts_text, is_phonemes_neutts = resolve_segment_tts_input(seg, "fr", allow_ipa=False)
        self.assertFalse(is_phonemes_neutts)
        self.assertEqual(neutts_text, "Bonjour messieu")

    def test_custom_lexicon_and_file_lexicon(self):
        with tempfile.TemporaryDirectory() as tmp:
            lex_path = Path(tmp) / "lexicon.json"
            lex_path.write_text(
                json.dumps({"fr": {"antigravity": "antigravité"}}),
                encoding="utf-8",
            )
            from app.config import settings
            from app.pipeline import phonetics

            old_path = settings.pronunciation_lexicon_path
            try:
                settings.pronunciation_lexicon_path = str(lex_path)
                phonetics._load_lexicon_file.cache_clear()
                res = normalize_for_tts(
                    "Antigravity et MonMot",
                    lang="fr",
                    custom_lexicon={"MonMot": "Mon-Mote"},
                )
                self.assertEqual(res, "antigravité et Mon-Mote")
            finally:
                settings.pronunciation_lexicon_path = old_path
                phonetics._load_lexicon_file.cache_clear()

    def test_num2words_integration(self):
        from unittest.mock import patch
        from app.pipeline import phonetics

        with patch.object(
            phonetics,
            "_num_to_words",
            side_effect=lambda n, lang, to="cardinal": {
                ("50", "fr", "cardinal"): "cinquante",
                ("2026", "fr", "cardinal"): "deux mille vingt-six",
            }.get((n, lang, to), n),
        ):
            res = normalize_for_tts("En 2026, 50% des vidéos.", lang="fr")
            self.assertIn("deux mille vingt-six", res)
            self.assertIn("cinquante pour cent", res)

    def test_text_to_ipa_uses_phonemizer_backend(self):
        from unittest.mock import MagicMock, patch
        from app.pipeline import phonetics

        mock_backend = MagicMock()
        mock_backend.phonemize.return_value = ["bɔ̃ʒuʁ"]
        with patch.object(phonetics, "_get_phonemizer_backend", return_value=mock_backend):
            ipa = phonetics.text_to_ipa("Bonjour", lang="fr")
            self.assertEqual(ipa, "bɔ̃ʒuʁ")
            mock_backend.phonemize.assert_called_once_with(["Bonjour"], strip=True)


if __name__ == "__main__":
    unittest.main()
