import json
import logging
import subprocess
from pathlib import Path
from typing import Optional

from app.pipeline.phonetics import strip_phonetic_markup

logger = logging.getLogger(__name__)


def _sec_to_srt_time(sec: float) -> str:
    total_ms = max(0, int(round(sec * 1000)))
    total_s, ms = divmod(total_ms, 1000)
    s = total_s % 60
    m = (total_s // 60) % 60
    h = total_s // 3600
    return f"{h:02d}:{m:02d}:{s:02d},{ms:03d}"


def _group_segments_into_windows(
    segments: list[dict],
    max_clips: int = 3,
    min_dur: float = 15.0,
    max_dur: float = 60.0,
) -> list[dict]:
    """
    Deterministic fallback highlight extractor: groups contiguous speech cues
    into balanced 15-60s windows scored by speech density.
    """
    if not segments:
        return []
    windows: list[dict] = []
    cur_start: Optional[float] = None
    cur_end: float = 0.0
    cur_texts: list[str] = []

    for seg in segments:
        s_start = float(seg.get("start", 0.0))
        s_end = float(seg.get("end", s_start))
        txt = strip_phonetic_markup(seg.get("translated_text") or seg.get("original_text") or "")
        if cur_start is None:
            cur_start = s_start
            cur_end = s_end
            cur_texts = [txt] if txt else []
            continue

        if (s_end - cur_start) <= max_dur:
            cur_end = max(cur_end, s_end)
            if txt:
                cur_texts.append(txt)
        else:
            if (cur_end - cur_start) >= min_dur:
                windows.append({
                    "start": cur_start,
                    "end": cur_end,
                    "title": f"Clip {len(windows) + 1}",
                    "score": min(1.0, len(" ".join(cur_texts)) / 240.0),
                })
            cur_start = s_start
            cur_end = s_end
            cur_texts = [txt] if txt else []

    if cur_start is not None and (cur_end - cur_start) >= min(min_dur, 5.0):
        windows.append({
            "start": cur_start,
            "end": cur_end,
            "title": f"Clip {len(windows) + 1}",
            "score": min(1.0, len(" ".join(cur_texts)) / 240.0),
        })

    if not windows and segments:
        windows.append({
            "start": float(segments[0].get("start", 0.0)),
            "end": min(float(segments[-1].get("end", 30.0)), float(segments[0].get("start", 0.0)) + max_dur),
            "title": "Clip 1",
            "score": 0.8,
        })

    windows.sort(key=lambda w: w["score"], reverse=True)
    return sorted(windows[:max_clips], key=lambda w: w["start"])


def _llm_select_highlights(
    segments: list[dict],
    max_clips: int,
    min_dur: float,
    max_dur: float,
    llm_base_url: Optional[str],
    llm_model: Optional[str],
    api_key: Optional[str],
) -> Optional[list[dict]]:
    if not llm_base_url or not api_key:
        return None
    try:
        import httpx

        transcript_lines = [
            f"[{float(s['start']):.1f}s - {float(s['end']):.1f}s] "
            f"{strip_phonetic_markup(s.get('translated_text') or s.get('original_text') or '')}"
            for s in segments[:180]
        ]
        prompt = (
            f"Select up to {max_clips} viral short-video clips ({min_dur:.0f}-{max_dur:.0f}s each) "
            "from this transcript. Return ONLY a JSON array of objects with keys: "
            "start (number), end (number), title (string), score (0.0-1.0).\n\n"
            + "\n".join(transcript_lines)
        )
        url = llm_base_url.rstrip("/") + "/chat/completions"
        resp = httpx.post(
            url,
            headers={"Authorization": f"Bearer {api_key}"},
            json={
                "model": llm_model or "gpt-4o-mini",
                "messages": [{"role": "user", "content": prompt}],
                "temperature": 0.2,
            },
            timeout=45.0,
        )
        resp.raise_for_status()
        content = resp.json()["choices"][0]["message"]["content"].strip()
        start_idx = content.find("[")
        end_idx = content.rfind("]")
        if start_idx == -1 or end_idx == -1:
            return None
        items = json.loads(content[start_idx : end_idx + 1])
        valid = []
        for item in items[:max_clips]:
            s = float(item["start"])
            e = float(item["end"])
            if e > s + 3.0:
                valid.append({
                    "start": max(0.0, s),
                    "end": e,
                    "title": str(item.get("title") or f"Clip {len(valid) + 1}"),
                    "score": float(item.get("score") or 0.8),
                })
        return valid or None
    except Exception as exc:
        logger.warning("LLM highlight selection failed, falling back to heuristic: %s", exc)
        return None


def generate_autoclips_9_16(
    job_dir: Path,
    segments: list[dict],
    max_clips: int = 3,
    min_duration_sec: float = 15.0,
    max_duration_sec: float = 60.0,
    burn_subtitles: bool = True,
    llm_base_url: Optional[str] = None,
    llm_model: Optional[str] = None,
    api_key: Optional[str] = None,
) -> list[dict]:
    """
    Extract top 9:16 vertical short clips from dubbed.mp4 (or original.mp4)
    using LLM viral scoring (with deterministic fallback) and shifted SRT captions.
    """
    src_video = job_dir / "dubbed.mp4"
    if not src_video.exists():
        src_video = job_dir / "original.mp4"
    if not src_video.exists():
        raise FileNotFoundError("No video file found in job directory for Auto-Clip.")

    highlights = _llm_select_highlights(
        segments=segments,
        max_clips=max_clips,
        min_dur=min_duration_sec,
        max_dur=max_duration_sec,
        llm_base_url=llm_base_url,
        llm_model=llm_model,
        api_key=api_key,
    )
    if not highlights:
        highlights = _group_segments_into_windows(
            segments=segments,
            max_clips=max_clips,
            min_dur=min_duration_sec,
            max_dur=max_duration_sec,
        )

    clips_dir = job_dir / "clips"
    clips_dir.mkdir(parents=True, exist_ok=True)
    results: list[dict] = []

    for idx, clip in enumerate(highlights, start=1):
        start_s = float(clip["start"])
        end_s = float(clip["end"])
        duration_s = max(1.0, end_s - start_s)

        out_mp4 = clips_dir / f"clip_{idx:02d}.mp4"
        clip_srt = clips_dir / f"clip_{idx:02d}.srt"

        srt_lines: list[str] = []
        cue_idx = 1
        for seg in segments:
            seg_s = float(seg.get("start", 0.0))
            seg_e = float(seg.get("end", seg_s))
            if seg_e <= start_s or seg_s >= end_s:
                continue
            rel_s = max(0.0, seg_s - start_s)
            rel_e = min(duration_s, seg_e - start_s)
            txt = strip_phonetic_markup(seg.get("translated_text") or seg.get("original_text") or "")
            if txt and rel_e > rel_s:
                srt_lines.append(f"{cue_idx}\n{_sec_to_srt_time(rel_s)} --> {_sec_to_srt_time(rel_e)}\n{txt}\n")
                cue_idx += 1
        clip_srt.write_text("\n".join(srt_lines), encoding="utf-8")

        vf = "scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920"
        if burn_subtitles and srt_lines:
            escaped = (
                str(clip_srt)
                .replace("\\", "\\\\")
                .replace(":", "\\:")
                .replace("'", "\\'")
                .replace("[", "\\[")
                .replace("]", "\\]")
                .replace(",", "\\,")
                .replace(";", "\\;")
            )
            vf += f",subtitles={escaped}"

        subprocess.run(
            [
                "ffmpeg", "-y",
                "-ss", f"{start_s:.3f}",
                "-t", f"{duration_s:.3f}",
                "-i", str(src_video),
                "-vf", vf,
                "-c:v", "libx264",
                "-preset", "veryfast",
                "-crf", "22",
                "-c:a", "aac",
                "-movflags", "+faststart",
                str(out_mp4),
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=True,
        )

        results.append({
            "index": idx,
            "title": clip["title"],
            "start": round(start_s, 2),
            "end": round(end_s, 2),
            "duration": round(duration_s, 2),
            "score": round(float(clip.get("score", 0.8)), 2),
            "media_url": f"/media/clips/{out_mp4.name}",
        })

    return results
