import json
import logging
import re
import shutil
import subprocess
from functools import lru_cache
from pathlib import Path
from typing import Optional

from app.config import settings

logger = logging.getLogger(__name__)

# Inline markup: [[display word|phonetic spelling]]
_INLINE_PHONETIC_RE = re.compile(r"\[\[([^|\]]+)\|([^\]]+)\]\]")

# Language-specific letter names for spelling out unknown acronyms
_LETTER_NAMES: dict[str, dict[str, str]] = {
    "fr": {
        "A": "a", "B": "bé", "C": "cé", "D": "dé", "E": "e",
        "F": "èf", "G": "gé", "H": "ach", "I": "i", "J": "ji",
        "K": "ka", "L": "èl", "M": "èm", "N": "èn", "O": "o",
        "P": "pé", "Q": "ku", "R": "èr", "S": "ès", "T": "té",
        "U": "u", "V": "vé", "W": "double vé", "X": "iks",
        "Y": "i grèk", "Z": "zèd",
    },
    "en": {
        "A": "A", "B": "B", "C": "C", "D": "D", "E": "E",
        "F": "F", "G": "G", "H": "H", "I": "I", "J": "J",
        "K": "K", "L": "L", "M": "M", "N": "N", "O": "O",
        "P": "P", "Q": "Q", "R": "R", "S": "S", "T": "T",
        "U": "U", "V": "V", "W": "W", "X": "X", "Y": "Y", "Z": "Z",
    },
}

# Acronyms that are normally pronounced as a single word rather than spelled out
_PRONOUNCEABLE_ACRONYMS = {
    "NASA", "UNESCO", "OTAN", "NATO", "SIDA", "AIDS", "COVID", "RADAR",
    "LASER", "SONAR", "SCUBA", "RAM", "ROM", "SIM", "PIN", "BIOS", "WIFI",
    "SAAS", "PAAS", "IAAS", "JSON", "YOLO", "FOMO", "ASAP", "GIFT", "GIF",
    "JPEG", "MPEG", "SWAT", "UNICEF", "FIFA", "UEFA", "BRICS", "OPEC",
    "OPEP", "CERN", "INSEE", "SMIC", "URSSAF", "CAF", "SNCF", "RATP",
}

# Known acronyms with explicit phonetic expansions per language
_ACRONYM_LEXICON: dict[str, dict[str, str]] = {
    "fr": {
        "API": "a pé i",
        "IA": "i a",
        "AI": "é aï",
        "CPU": "cé pé u",
        "GPU": "gé pé u",
        "URL": "u èr èl",
        "URI": "u èr i",
        "HTML": "ach té èm èl",
        "CSS": "cé ès ès",
        "SQL": "ès ku èl",
        "SSH": "ès ès ach",
        "VPN": "vé pé èn",
        "PDF": "pé dé èf",
        "TTS": "té té ès",
        "STT": "ès té té",
        "LLM": "èl èl èm",
        "UI": "u i",
        "UX": "u iks",
        "FAQ": "èf a ku",
        "CEO": "cé i o",
        "CTO": "cé té o",
        "PDG": "pé dé gé",
        "ONG": "o èn gé",
        "ONU": "o èn u",
        "USA": "u ès a",
        "HTTP": "ach té té pé",
        "HTTPS": "ach té té pé ès",
        "SSD": "ès ès dé",
        "USB": "u ès bé",
        "CLI": "cé èl i",
        "SDK": "ès dé ka",
        "IDE": "i dé e",
        "DOM": "dom",
        "JWT": "ji double vé té",
        "YAML": "yamèl",
        "TOML": "tomèl",
        "JSON": "ji sone",
        "SaaS": "sass",
        "Wi-Fi": "ouifi",
        "WiFi": "ouifi",
        "OK": "o ké",
        "MP3": "èm pé trois",
        "MP4": "èm pé quatre",
        "WAV": "ouav",
        "SRT": "ès èr té",
        "VTT": "vé té té",
        "FPS": "èf pé ès",
        "RGB": "èr gé bé",
        "HDR": "ach dé èr",
        "4K": "quatre ka",
        "HD": "ach dé",
        "TV": "té vé",
        "DVD": "dé vé dé",
        "CD": "cé dé",
        "PC": "pé cé",
        "MAC": "mak",
        "OS": "o ès",
        "IOS": "aïe o ès",
        "iOS": "aïe o ès",
        "macOS": "mak o ès",
    },
    "en": {
        "API": "A P I",
        "CPU": "C P U",
        "GPU": "G P U",
        "URL": "U R L",
        "URI": "U R I",
        "HTML": "H T M L",
        "CSS": "C S S",
        "SQL": "S Q L",
        "SSH": "S S H",
        "VPN": "V P N",
        "PDF": "P D F",
        "TTS": "T T S",
        "STT": "S T T",
        "LLM": "L L M",
        "UI": "U I",
        "UX": "U X",
        "FAQ": "F A Q",
        "CEO": "C E O",
        "CTO": "C T O",
        "HTTP": "H T T P",
        "HTTPS": "H T T P S",
        "SSD": "S S D",
        "USB": "U S B",
        "CLI": "C L I",
        "SDK": "S D K",
        "IDE": "I D E",
        "JWT": "J W T",
        "Wi-Fi": "why fie",
        "WiFi": "why fie",
        "iOS": "I O S",
        "macOS": "mac O S",
    },
}

# Built-in pronunciation lexicon for words not pronounced as they are written
_WORD_LEXICON: dict[str, dict[str, str]] = {
    "fr": {
        # French irregular spellings / silent letters
        "oignon": "ognon",
        "oignons": "ognons",
        "monsieur": "messieu",
        "messieurs": "méssieu",
        "femme": "famme",
        "femmes": "famme",
        "août": "out",
        "seconde": "zegonde",
        "secondes": "zegondes",
        "second": "zegon",
        "seconds": "zegon",
        "seconder": "zegondé",
        "paon": "pan",
        "faon": "fan",
        "taon": "ton",
        "clef": "clé",
        "clefs": "clé",
        "baptême": "batême",
        "baptiser": "batizé",
        "fils": "fiss",
        "œuf": "euf",
        "oeuf": "euf",
        "œufs": "eu",
        "oeufs": "eu",
        "bœuf": "beuf",
        "boeuf": "beuf",
        "bœufs": "beu",
        "boeufs": "beu",
        "chœur": "keur",
        "choeur": "keur",
        "orchestre": "orkestre",
        "orchestres": "orkestre",
        "album": "albom",
        "albums": "albom",
        "maximum": "maksimom",
        "minimum": "minimom",
        "aquarium": "akwariom",
        "rhum": "rom",
        "agenda": "ajinda",
        "examen": "ègzamin",
        "examens": "ègzamin",
        "exact": "ègzakt",
        "exacte": "ègzakt",
        "exactement": "ègzakteman",
        "exercice": "ègzèrsiss",
        "exercices": "ègzèrsiss",
        "exemple": "ègzanple",
        "exemples": "ègzanple",
        # Common English / tech loanwords in French
        "streaming": "striming",
        "stream": "strim",
        "streams": "strim",
        "cloud": "klaoud",
        "podcast": "podkast",
        "podcasts": "podkast",
        "docker": "dokeur",
        "pipeline": "païplaïne",
        "pipelines": "païplaïne",
        "feedback": "fidbak",
        "feedbacks": "fidbak",
        "workflow": "weurkflo",
        "workflows": "weurkflo",
        "framework": "frèmeweurk",
        "frameworks": "frèmeweurk",
        "meeting": "miting",
        "meetings": "miting",
        "email": "imèlle",
        "emails": "imèlle",
        "e-mail": "imèlle",
        "e-mails": "imèlle",
        "smartphone": "smartfone",
        "smartphones": "smartfone",
        "design": "dizaïne",
        "designer": "dizaïneur",
        "browser": "braouzeur",
        "browsers": "braouzeur",
        "cookie": "kouki",
        "cookies": "kouki",
        "prompt": "pronpt",
        "prompts": "pronpt",
        "prompting": "pronpting",
        "weekend": "wikènd",
        "week-end": "wikènd",
        "software": "softwère",
        "hardware": "ardwère",
        "startup": "starteup",
        "startups": "starteup",
        "start-up": "starteup",
        "business": "biznèss",
        "marketing": "markèting",
        "benchmark": "bènchmark",
        "benchmarks": "bènchmark",
        "deploy": "diploye",
        "bug": "beug",
        "bugs": "beug",
        "feature": "fitcheur",
        "features": "fitcheur",
        "update": "eupdeït",
        "setup": "sèteup",
        "login": "loguinn",
        "dashboard": "dachbord",
        "upload": "euplod",
        "uploader": "euplodé",
        "download": "daounlod",
        "live": "laïv",
        "chat": "tchat",
        "dubbing": "deubing",
        "speaker": "spikeur",
        "speakers": "spikeur",
        "voice": "voïss",
        "python": "païtonne",
        "github": "guit-heub",
        "youtube": "youtioub",
        "google": "gougueul",
        "whatsapp": "ouatsap",
        "bluetooth": "bloutouss",
        "linux": "linuks",
        "typescript": "taïpscript",
        "rust": "reust",
        "nuxt": "neukst",
        "react": "riakt",
        "vue": "viou",
        "backend": "bakènd",
        "frontend": "frontènd",
        "opensource": "opeun sourss",
        "football": "foutbol",
        "goal": "gol",
        "manager": "manadjeur",
        "management": "manadjmeunt",
        "leader": "lideur",
        "leadership": "lideurchip",
        "challenge": "tchalèndj",
        "interview": "intèrviou",
        "newsletter": "niouzlèteur",
        "replay": "riplè",
        "spoiler": "spoïleur",
        "coaching": "kotching",
        "coach": "kotch",
        "burnout": "beurnaout",
        "freelance": "frilanss",
        "coworking": "kowearking",
        "networking": "nètweurking",
        "brainstorming": "brènstorming",
        "storytelling": "storitèling",
        "slide": "slaïd",
        "slides": "slaïd",
        "zoom": "zoum",
        "slack": "slak",
        "server": "sèrveur",
        "token": "tokeun",
        "tokens": "tokeun",
        "dataset": "datassèt",
        "datasets": "datassèt",
        "ngom": "ngôme",
    },
    "en": {
        "nginx": "engine X",
        "kubectl": "cube control",
        "sudo": "soo doo",
        "async": "ay sink",
        "sync": "sink",
        "regex": "redj ex",
        "oauth": "oh auth",
        "gif": "giff",
        "linux": "linn uks",
        "ubuntu": "oo boon too",
        "pytorch": "pie torch",
        "fastapi": "fast A P I",
        "github": "git hub",
        "youtube": "you tube",
        "whatsapp": "whats app",
        "ngom": "en gom",
    },
}


def _short_lang(lang: str) -> str:
    return (lang or "fr").lower().split("-")[0].split("_")[0].strip() or "fr"


def strip_phonetic_markup(text: str) -> str:
    """
    Remove inline [[display|phonetic]] markup, keeping only the display form
    for subtitles (.srt) and UI display.
    """
    if not text:
        return ""
    return _INLINE_PHONETIC_RE.sub(lambda m: m.group(1).strip(), text)


def apply_inline_phonetics(text: str) -> str:
    """
    Replace inline [[display|phonetic]] markup with the phonetic form for TTS.
    """
    if not text:
        return ""
    return _INLINE_PHONETIC_RE.sub(lambda m: m.group(2).strip(), text)


@lru_cache(maxsize=4)
def _load_lexicon_file(path_str: str) -> dict[str, dict[str, str]]:
    if not path_str:
        return {}
    path = Path(path_str)
    if not path.exists() or not path.is_file():
        return {}
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(raw, dict):
            return {}
        # Support either flat {"word": "phonetic"} or nested {"fr": {"word": "phonetic"}}
        if raw and all(isinstance(v, str) for v in raw.values()):
            return {"all": {k.lower(): v for k, v in raw.items()}}
        parsed: dict[str, dict[str, str]] = {}
        for lang_key, mapping in raw.items():
            if isinstance(mapping, dict):
                parsed[lang_key.lower()] = {
                    str(k).lower(): str(v) for k, v in mapping.items()
                }
        return parsed
    except Exception as exc:
        logger.warning("Failed to load pronunciation lexicon %s: %s", path_str, exc)
        return {}


def _num_to_words(num_str: str, lang: str, to: str = "cardinal") -> str:
    """
    Convert a numeric string to spoken words via `num2words` when available,
    falling back to the original string if `num2words` is not installed.
    """
    try:
        from num2words import num2words

        normalized_num = num_str.replace(",", ".")
        value: int | float = float(normalized_num) if "." in normalized_num else int(normalized_num)
        return num2words(value, to=to, lang=lang)
    except Exception:
        return num_str


def _expand_symbols_and_units(text: str, lang: str) -> str:
    if lang == "fr":
        # Percentages: 50% -> cinquante pour cent
        text = re.sub(
            r"(\d+(?:[.,]\d+)?)\s*%",
            lambda m: f"{_num_to_words(m.group(1), 'fr')} pour cent",
            text,
        )
        # Currencies: 100€ / €100 -> cent euros ; 50$ / $50 -> cinquante dollars
        text = re.sub(
            r"(\d+(?:[.,]\d+)?)\s*€",
            lambda m: f"{_num_to_words(m.group(1), 'fr')} euros",
            text,
        )
        text = re.sub(
            r"€\s*(\d+(?:[.,]\d+)?)",
            lambda m: f"{_num_to_words(m.group(1), 'fr')} euros",
            text,
        )
        text = re.sub(
            r"(\d+(?:[.,]\d+)?)\s*\$",
            lambda m: f"{_num_to_words(m.group(1), 'fr')} dollars",
            text,
        )
        text = re.sub(
            r"\$\s*(\d+(?:[.,]\d+)?)",
            lambda m: f"{_num_to_words(m.group(1), 'fr')} dollars",
            text,
        )
        # Time: 14h30 -> quatorze heures trente ; 14h -> quatorze heures
        text = re.sub(
            r"\b(\d{1,2})h(\d{2})\b",
            lambda m: f"{_num_to_words(m.group(1), 'fr')} heures {_num_to_words(m.group(2), 'fr')}",
            text,
        )
        text = re.sub(
            r"\b(\d{1,2})h\b",
            lambda m: f"{_num_to_words(m.group(1), 'fr')} heures",
            text,
        )
        # Ordinals: 1er / 1ère / 2e / 2ème
        text = re.sub(r"\b1er\b", "premier", text)
        text = re.sub(r"\b1ère\b|\b1re\b", "première", text)
        text = re.sub(
            r"\b(\d+)(?:ème|e)\b",
            lambda m: _num_to_words(m.group(1), "fr", to="ordinal")
            if _num_to_words(m.group(1), "fr", to="ordinal") != m.group(1)
            else f"{m.group(1)}ième",
            text,
        )
        # Common abbreviations
        text = re.sub(r"\bM\.\s+", "monsieur ", text)
        text = re.sub(r"\bMme\.?\s+", "madame ", text)
        text = re.sub(r"\bMlle\.?\s+", "mademoiselle ", text)
        text = re.sub(r"\bDr\.?\s+", "docteur ", text)
        text = re.sub(r"\betc\.", "et cétéra", text, flags=re.IGNORECASE)
        # Symbols
        text = text.replace("&", " et ").replace("@", " arobase ").replace("+", " plus ")
    elif lang == "en":
        text = re.sub(
            r"(\d+(?:[.,]\d+)?)\s*%",
            lambda m: f"{_num_to_words(m.group(1), 'en')} percent",
            text,
        )
        text = re.sub(
            r"\$\s*(\d+(?:[.,]\d+)?)",
            lambda m: f"{_num_to_words(m.group(1), 'en')} dollars",
            text,
        )
        text = re.sub(
            r"(\d+(?:[.,]\d+)?)\s*\$",
            lambda m: f"{_num_to_words(m.group(1), 'en')} dollars",
            text,
        )
        text = re.sub(
            r"€\s*(\d+(?:[.,]\d+)?)",
            lambda m: f"{_num_to_words(m.group(1), 'en')} euros",
            text,
        )
        text = re.sub(
            r"(\d+(?:[.,]\d+)?)\s*€",
            lambda m: f"{_num_to_words(m.group(1), 'en')} euros",
            text,
        )
        text = re.sub(
            r"\b(\d+)(?:st|nd|rd|th)\b",
            lambda m: _num_to_words(m.group(1), "en", to="ordinal"),
            text,
            flags=re.IGNORECASE,
        )
        text = re.sub(r"\bDr\.\s+", "Doctor ", text)
        text = re.sub(r"\bMr\.\s+", "Mister ", text)
        text = re.sub(r"\bMrs\.\s+", "Missus ", text)
        text = re.sub(r"\betc\.", "et cetera", text, flags=re.IGNORECASE)
        text = re.sub(r"\be\.g\.", "for example", text, flags=re.IGNORECASE)
        text = re.sub(r"\bi\.e\.", "that is", text, flags=re.IGNORECASE)
        text = re.sub(r"\bvs\.?\b", "versus", text, flags=re.IGNORECASE)
        text = text.replace("&", " and ").replace("@", " at ").replace("+", " plus ")
    else:
        text = re.sub(r"(\d+)\s*%", r"\1 %", text)
    return text


def _expand_standalone_numbers(text: str, lang: str) -> str:
    return re.sub(
        r"\b\d+(?:[.,]\d+)?\b",
        lambda m: _num_to_words(m.group(0), lang),
        text,
    )


def _expand_acronyms(text: str, lang: str) -> str:
    acronym_map = _ACRONYM_LEXICON.get(lang, _ACRONYM_LEXICON["en"])
    letter_map = _LETTER_NAMES.get(lang, _LETTER_NAMES["en"])

    # Replace exact known acronyms (case-sensitive for mixed-case like SaaS, iOS, Wi-Fi)
    for acr, spoken in acronym_map.items():
        pattern = re.compile(rf"(?<!\w){re.escape(acr)}(?!\w)")
        text = pattern.sub(spoken, text)

    # Spell out remaining all-caps 2-5 letter acronyms not in pronounceable whitelist
    def _spell_unknown(match: re.Match) -> str:
        token = match.group(0)
        if token in _PRONOUNCEABLE_ACRONYMS:
            return token.lower()
        # Avoid spelling Roman numerals like II, III, IV, VI
        if token in {"II", "III", "IV", "VI", "VII", "VIII", "IX", "XI", "XII"}:
            return token
        return " ".join(letter_map.get(ch, ch) for ch in token)

    text = re.sub(r"\b[A-Z]{2,5}\b", _spell_unknown, text)
    return text


def normalize_for_tts(
    text: str,
    lang: str = "fr",
    custom_lexicon: Optional[dict[str, str]] = None,
) -> str:
    """
    Normalize text into phonetic-friendly orthography for TTS engines (NeuTTS / Kokoro)
    so words not pronounced as written (loanwords, irregular spellings, acronyms,
    numbers via num2words, symbols, inline [[word|phonetic]] overrides) are spoken accurately.
    """
    if not text or not text.strip():
        return ""

    short = _short_lang(lang)

    # 1. Apply inline [[display|phonetic]] overrides first
    out = apply_inline_phonetics(text)

    # 2. Expand symbols, currencies, percentages, times, abbreviations
    out = _expand_symbols_and_units(out, short)

    # 3. Expand acronyms & initialisms (before standalone numbers so MP3/MP4/4K stay intact)
    out = _expand_acronyms(out, short)

    # 4. Convert remaining standalone numbers to spoken words via num2words
    out = _expand_standalone_numbers(out, short)

    # 5. Build merged word lexicon: built-in -> file lexicon -> request custom_lexicon
    merged_lexicon: dict[str, str] = {}
    merged_lexicon.update(_WORD_LEXICON.get(short, {}))

    file_lex = _load_lexicon_file(settings.pronunciation_lexicon_path)
    merged_lexicon.update(file_lex.get("all", {}))
    merged_lexicon.update(file_lex.get(short, {}))

    if custom_lexicon:
        for k, v in custom_lexicon.items():
            if k and v:
                merged_lexicon[k.strip().lower()] = v.strip()

    if merged_lexicon:
        # Sort longest keys first so multi-word or hyphenated terms match before sub-words
        sorted_keys = sorted(merged_lexicon.keys(), key=len, reverse=True)
        pattern = re.compile(
            r"(?<!\w)(" + "|".join(re.escape(k) for k in sorted_keys) + r")(?!\w)",
            flags=re.IGNORECASE,
        )
        out = pattern.sub(lambda m: merged_lexicon[m.group(1).lower()], out)

    # Collapse extra whitespace
    return " ".join(out.split())


@lru_cache(maxsize=8)
def _get_phonemizer_backend(voice: str):
    from phonemizer.backend import EspeakBackend

    return EspeakBackend(
        voice,
        preserve_punctuation=True,
        with_stress=True,
        language_switch="remove-flags",
    )


def text_to_ipa(text: str, lang: str = "fr") -> Optional[str]:
    """
    Convert text to IPA phonemes using `phonemizer` (EspeakBackend) when installed,
    falling back to the `espeak-ng` CLI if available.
    Returns None if neither is available or conversion fails.
    """
    if not text or not text.strip():
        return None
    voice_map = {
        "fr": "fr-fr",
        "en": "en-us",
        "es": "es",
        "it": "it",
        "pt": "pt-br",
    }
    voice = voice_map.get(_short_lang(lang), _short_lang(lang))

    try:
        backend = _get_phonemizer_backend(voice)
        phonemized = backend.phonemize([text], strip=True)
        if phonemized and phonemized[0]:
            return " ".join(phonemized[0].split())
    except Exception as exc:
        logger.debug("phonemizer EspeakBackend failed, trying espeak-ng CLI: %s", exc)

    if not shutil.which("espeak-ng"):
        return None
    try:
        proc = subprocess.run(
            ["espeak-ng", "-v", voice, "-q", "--ipa=3", text],
            capture_output=True,
            text=True,
            timeout=10,
            check=True,
        )
        ipa = " ".join(proc.stdout.split())
        return ipa or None
    except Exception as exc:
        logger.debug("espeak-ng IPA conversion failed: %s", exc)
        return None


def resolve_segment_tts_input(
    segment: dict,
    target_lang: str,
    custom_lexicon: Optional[dict[str, str]] = None,
    allow_ipa: bool = False,
) -> tuple[str, bool]:
    """
    Resolve the final input string and whether it is raw IPA phonemes (`is_phonemes`).
    - Uses `segment["phonetic_text"]` if provided, otherwise `translated_text` / `original_text`.
    - If `allow_ipa=True` and the text starts with `ipa:`, returns `(ipa_string, True)`.
    - Otherwise applies `normalize_for_tts(...)` and returns `(normalized_text, False)`.
    """
    phonetic_override = (segment.get("phonetic_text") or "").strip()
    raw_text = phonetic_override or (
        segment.get("translated_text") or segment.get("original_text", "")
    ).strip()
    if not raw_text:
        return "", False

    if raw_text.lower().startswith("ipa:"):
        ipa_body = raw_text[4:].strip()
        if allow_ipa:
            return ipa_body, True
        # Engine does not accept raw IPA directly; fall back to translated_text normalized
        fallback = (segment.get("translated_text") or segment.get("original_text", "")).strip()
        return normalize_for_tts(fallback, target_lang, custom_lexicon=custom_lexicon), False

    return normalize_for_tts(raw_text, target_lang, custom_lexicon=custom_lexicon), False
