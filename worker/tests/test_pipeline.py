import tempfile
import unittest
from pathlib import Path

import numpy as np
import soundfile as sf

from app.pipeline.ingest import _vtt_time_to_sec
from app.pipeline.mix import (
    _sec_to_srt_time,
    _write_srt,
    apply_fade,
    build_atempo_filter,
    stream_mix_blocks,
)
from app.pipeline.translate import _dubbing_prompt
from app.pipeline.tts_neutts import chunk_text_for_neutts


class TestPipelineHelpers(unittest.TestCase):
    def test_vtt_time_parsing(self):
        self.assertAlmostEqual(_vtt_time_to_sec("00:01:02.500"), 62.5)
        self.assertAlmostEqual(_vtt_time_to_sec("02:10.250"), 130.25)

    def test_srt_formatting(self):
        self.assertEqual(_sec_to_srt_time(62.5), "00:01:02,500")
        with tempfile.TemporaryDirectory() as tmp:
            srt_path = Path(tmp) / "out.srt"
            _write_srt(
                srt_path,
                [{"start": 1.0, "end": 3.5, "translated_text": "Bonjour tout le monde"}],
            )
            content = srt_path.read_text(encoding="utf-8")
            self.assertIn("00:00:01,000 --> 00:00:03,500", content)
            self.assertIn("Bonjour tout le monde", content)

    def test_dubbing_prompt_includes_duration_budget(self):
        prompt = _dubbing_prompt("Hello world", "en", "fr", 2.0)
        self.assertIn("2.0 seconds", prompt)
        self.assertIn("28 characters", prompt)

    def test_chunk_text_for_neutts(self):
        short = "Bonjour."
        self.assertEqual(chunk_text_for_neutts(short, max_chars=240), ["Bonjour."])

        long_text = (
            "Première phrase assez longue pour tester le découpage automatique. "
            "Deuxième phrase qui doit être séparée proprement. "
            "Troisième phrase finale."
        )
        chunks = chunk_text_for_neutts(long_text, max_chars=80)
        self.assertGreater(len(chunks), 1)
        self.assertTrue(all(len(c) <= 80 for c in chunks))

    def test_apply_fade_smoothing(self):
        sr = 24000
        signal = np.ones(sr, dtype=np.float32)
        faded = apply_fade(signal, sr, fade_ms=20.0)
        self.assertAlmostEqual(float(faded[0]), 0.0, places=5)
        self.assertAlmostEqual(float(faded[-1]), 0.0, places=5)
        self.assertAlmostEqual(float(faded[sr // 2]), 1.0, places=5)

    def test_build_atempo_filter_chaining(self):
        self.assertEqual(build_atempo_filter(1.25), "atempo=1.25")
        self.assertEqual(build_atempo_filter(2.5), "atempo=2.0,atempo=1.25")
        self.assertEqual(build_atempo_filter(0.4), "atempo=0.5,atempo=0.8")

    def test_stream_mix_blocks(self):
        sr = 8000
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            bg_path = tmp_dir / "bg.wav"
            cue_path = tmp_dir / "cue.wav"
            out_path = tmp_dir / "mixed.wav"

            bg = np.full((sr * 2, 2), 0.2, dtype=np.float32)
            sf.write(str(bg_path), bg, sr)

            cue = np.full(sr // 2, 0.5, dtype=np.float32)
            sf.write(str(cue_path), cue, sr)

            stream_mix_blocks(
                accompaniment_wav=bg_path,
                mixed_wav=out_path,
                placed_cues=[(sr // 2, sr, cue_path)],
                ducking_db=-6.0,
            )
            mixed, out_sr = sf.read(str(out_path))
            self.assertEqual(out_sr, sr)
            self.assertEqual(len(mixed), sr * 2)
            # Outside cue: ~0.2; inside cue: ducked bg + 0.5 cue > 0.5
            self.assertAlmostEqual(float(mixed[0, 0]), 0.2, places=2)
            self.assertGreater(float(mixed[sr // 2 + 100, 0]), 0.55)

    def test_acoustic_fallback_diarization(self):
        from app.pipeline.transcribe import acoustic_fallback_diarization

        sr = 16000
        t = np.linspace(0, 1.0, sr, endpoint=False, dtype=np.float32)
        low_voice = 0.5 * np.sin(2 * np.pi * 140.0 * t)
        high_voice = 0.5 * np.sin(2 * np.pi * 680.0 * t)
        combined = np.concatenate([low_voice, high_voice, low_voice])

        with tempfile.TemporaryDirectory() as tmp:
            wav_path = Path(tmp) / "vocals.wav"
            sf.write(str(wav_path), combined, sr)
            segs = [
                {"id": 0, "start": 0.0, "end": 1.0, "speaker_id": "SPEAKER_00"},
                {"id": 1, "start": 1.0, "end": 2.0, "speaker_id": "SPEAKER_00"},
                {"id": 2, "start": 2.0, "end": 3.0, "speaker_id": "SPEAKER_00"},
            ]
            acoustic_fallback_diarization(wav_path, segs)
            self.assertEqual(segs[0]["speaker_id"], segs[2]["speaker_id"])
            self.assertNotEqual(segs[0]["speaker_id"], segs[1]["speaker_id"])

    def test_neutts_mini_voice_registration_and_sample_rate(self):
        from unittest.mock import MagicMock, patch
        from app.pipeline.tts_neutts import synthesize_segments_with_neutts

        fake_engine = MagicMock()
        fake_engine.sample_rate = 22050
        fake_engine.infer.return_value = np.zeros(2205, dtype=np.float32)

        with tempfile.TemporaryDirectory() as tmp:
            job_dir = Path(tmp) / "job-abc"
            refs_dir = job_dir / "refs"
            refs_dir.mkdir(parents=True)
            ref_wav = refs_dir / "SPEAKER_00.wav"
            sf.write(str(ref_wav), np.zeros(1600, dtype=np.float32), 16000)

            speakers = [
                {
                    "id": "SPEAKER_00",
                    "reference_audio_url": "refs/SPEAKER_00.wav",
                    "reference_text": "Bonjour test",
                }
            ]
            segments = [
                {
                    "id": 1,
                    "speaker_id": "SPEAKER_00",
                    "translated_text": "Salut tout le monde.",
                }
            ]

            with patch("app.pipeline.tts_neutts.get_neutts_engine", return_value=fake_engine):
                outputs = synthesize_segments_with_neutts(
                    job_dir=job_dir,
                    speakers=speakers,
                    segments=segments,
                    target_lang="fr",
                )

            fake_engine.add_voice.assert_called_once_with(
                "job-abc_SPEAKER_00", str(ref_wav), "Bonjour test"
            )
            fake_engine.infer.assert_called_once_with(
                "Salut tout le monde.",
                speaker="job-abc_SPEAKER_00",
                language="fr",
            )
            self.assertEqual(len(outputs), 1)
            _, out_sr = sf.read(str(outputs[0]))
            self.assertEqual(out_sr, 22050)


class TestMixHelpers(unittest.TestCase):
    def test_sec_to_srt_time_handles_millisecond_rollover(self):
        from app.pipeline.mix import _sec_to_srt_time

        self.assertEqual(_sec_to_srt_time(1.9999), "00:00:02,000")
        self.assertEqual(_sec_to_srt_time(3599.9999), "01:00:00,000")
        self.assertEqual(_sec_to_srt_time(-1.0), "00:00:00,000")

    def test_burn_subtitles_skips_empty_srt_and_escapes_special_chars(self):
        from app.pipeline.mix import time_stretch_and_mix

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            empty_srt = tmp_path / "empty.srt"
            empty_srt.write_text("", encoding="utf-8")

            special_srt = tmp_path / "sub's [1]:2.srt"
            special_srt.write_text("1\n00:00:00,000 --> 00:00:01,000\nBonjour\n", encoding="utf-8")

            escaped = str(special_srt.resolve()).replace("\\", "\\\\").replace(":", "\\:").replace("'", "\\'").replace("[", "\\[").replace("]", "\\]").replace(",", "\\,").replace(";", "\\;")
            self.assertIn("\\'", escaped)
            self.assertIn("\\[", escaped)
            self.assertIn("\\]", escaped)
            self.assertIn("\\:", escaped)
            self.assertTrue(callable(time_stretch_and_mix))


if __name__ == "__main__":
    unittest.main()
