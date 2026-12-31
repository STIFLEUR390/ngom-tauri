import shutil
import subprocess
import sys
from pathlib import Path

from app.config import settings


def separate_vocals_and_music(job_dir: Path, audio_wav: Path) -> tuple[Path, Path]:
    """
    Use Demucs on CPU to split audio into clean vocals and background accompaniment/music.
    Returns: (vocals_wav_path, accompaniment_wav_path)
    """
    sep_out = job_dir / "separated"
    sep_out.mkdir(parents=True, exist_ok=True)

    demucs_args = [
        "--two-stems=vocals",
        "-n", settings.demucs_model,
        "--device", "cpu",
        "-j", "1",
        "--segment", "7",
        "-o", str(sep_out),
        str(audio_wav),
    ]
    if getattr(sys, "frozen", False):
        from demucs.separate import main as demucs_main

        try:
            demucs_main(demucs_args)
        except SystemExit as exc:
            if exc.code not in (0, None):
                raise RuntimeError(f"Demucs exited with code {exc.code}") from exc
    else:
        demucs_bin = shutil.which("demucs")
        cmd = [demucs_bin] if demucs_bin else [sys.executable, "-m", "demucs"]
        cmd += demucs_args
        proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if proc.returncode != 0:
            detail = (proc.stderr or proc.stdout or "").strip()
            if not detail:
                detail = "no output (likely killed, e.g. out of memory)"
            raise RuntimeError(f"Demucs failed (exit {proc.returncode}): {detail[-1000:]}")

    stem_dir = sep_out / settings.demucs_model / audio_wav.stem
    vocals = stem_dir / "vocals.wav"
    accompaniment = stem_dir / "no_vocals.wav"

    if not vocals.exists() or not accompaniment.exists():
        raise FileNotFoundError(f"Expected Demucs outputs not found in {stem_dir}")

    return vocals, accompaniment
