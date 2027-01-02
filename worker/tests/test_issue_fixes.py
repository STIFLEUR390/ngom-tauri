import io
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


class _BrokenPipeStream(io.StringIO):
    def write(self, s):
        raise BrokenPipeError(32, "Broken pipe")

    def flush(self):
        raise BrokenPipeError(32, "Broken pipe")


class TestSafeStdio(unittest.TestCase):
    def test_safe_text_stream_swallows_broken_pipe(self):
        from app.main import _SafeTextStream

        stream = _SafeTextStream(_BrokenPipeStream())
        written = stream.write("progress 50%\n")
        self.assertEqual(written, len("progress 50%\n"))
        stream.flush()
        self.assertFalse(stream.isatty())
        # Subsequent writes after pipe closed also succeed silently
        self.assertEqual(stream.write("done\n"), len("done\n"))


class TestIngestRotations(unittest.TestCase):
    def test_ingest_rotates_cookieless_and_classifies_403(self):
        from app.pipeline.ingest import MediaIngestError, ingest_media

        calls = []

        def fake_run(cmd, timeout=600):
            calls.append(cmd)
            raise RuntimeError("ERROR: unable to download video data: HTTP Error 403: Forbidden")

        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            cookies = tmp_dir / "cookies.txt"
            cookies.write_text("# Netscape HTTP Cookie File\n", encoding="utf-8")

            with patch("app.pipeline.ingest._run", side_effect=fake_run):
                with self.assertRaises(MediaIngestError) as ctx:
                    ingest_media(
                        job_dir=tmp_dir / "job",
                        source_url="https://www.youtube.com/watch?v=amQoe19QI5E",
                        cookies_path=str(cookies),
                    )

            self.assertIn("HTTP 403 Forbidden", str(ctx.exception))
            # Should never use android_vr, and should include cookieless fallback attempts
            joined = [" ".join(c) for c in calls]
            self.assertTrue(any("--cookies" in s for s in joined))
            self.assertTrue(any("--cookies" not in s for s in joined))
            self.assertFalse(any("android_vr" in s for s in joined))


if __name__ == "__main__":
    unittest.main()
