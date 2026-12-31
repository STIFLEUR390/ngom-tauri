import logging
import numpy as np

logger = logging.getLogger(__name__)


def audit_tts_audio(audio: np.ndarray, sr: int) -> tuple[bool, list[str]]:
    """
    Single-pass WAV quality audit inspired by dub-studio's tts_audit.
    Detects empty/silent output, severe clipping, abrupt end_burst, and excessive padding.
    Returns (passed, issues).
    """
    issues: list[str] = []
    if audio is None or len(audio) == 0 or sr <= 0:
        return False, ["empty_audio"]

    mono = np.mean(audio, axis=1) if audio.ndim > 1 else audio
    mono = mono.astype(np.float32, copy=False)
    duration = len(mono) / float(sr)

    if duration < 0.08:
        issues.append("too_short")
        return False, issues

    peak = float(np.max(np.abs(mono)))
    if peak < 0.005:
        issues.append("near_silent")
        return False, issues

    # Clipping detection
    clip_count = int(np.sum(np.abs(mono) >= 0.995))
    if clip_count > max(16, int(0.002 * len(mono))):
        issues.append(f"clipping({clip_count})")

    # Frame-level RMS (20ms frames)
    frame_len = max(1, int(0.02 * sr))
    n_frames = len(mono) // frame_len
    if n_frames >= 5:
        trimmed = mono[: n_frames * frame_len].reshape(n_frames, frame_len)
        rms = np.sqrt(np.mean(trimmed * trimmed, axis=1))
        med_rms = float(np.median(rms))
        speech_frames = int(np.sum(rms > 0.015))
        speech_frac = speech_frames / float(n_frames)

        if duration > 1.2 and speech_frac < 0.20:
            issues.append(f"excessive_padding({speech_frac:.2f})")

        last_rms = float(rms[-1])
        if med_rms > 0.005 and last_rms > 0.18 and last_rms > 2.5 * med_rms:
            issues.append("end_burst")

    passed = len(issues) == 0
    if not passed:
        logger.warning("TTS audio audit flagged issues: %s", issues)
    return passed, issues
