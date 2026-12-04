"""Offline translator: downloaded models run with CTranslate2 (no torch, ~70 MB of libraries in the app).

Two kinds, both downloaded on request into HOME/offline:
* Language packs (Argos Translate): one model per direction, such as Russian -> English or Portuguese ->
  Spanish. Only pairs Argos publishes exist: every language <-> English, plus Portuguese <-> Spanish.
* The all-language model (M2M-100 418M, MIT licence, Meta AI): translates directly between ~100 languages.
  Used for every pair that has no pack of its own, and for Korean (the Argos Korean packs are poor).

Chat is always translated directly into the overlay language: a pack for that exact pair, else the
all-language model. Nothing goes through English."""
import hashlib
import os
import shutil
import threading
import urllib.request
import zipfile
from collections import OrderedDict
from pathlib import Path

from .paths import HOME

DIR = HOME / "offline"
ARGOS_URL = "https://argos-net.com/v1/"

M2M = "m2m100"
M2M_DIRNAME = "m2m100_418M"
M2M_MB = 468
# a CTranslate2 int8 conversion on Hugging Face, pinned to one revision and checked file by file
M2M_URL = "https://huggingface.co/jncraton/m2m100_418M-ct2-int8/resolve/7c1b2620a4e58dacecbd8bf89cfd6da7eb9eb7b0/"
M2M_FILES = {   # name: (bytes, sha256)
    "config.json": (189, "4244772990e30069563e3ddfb4ad6dc95bdfd2ac3de667ea8858c9b0a8433fa8"),
    "sentencepiece.bpe.model": (2423393, "d8f7c76ed2a5e0822be39f0a4f95a55eb19c78f4593ce609e2edbc2aea4d380a"),
    "shared_vocabulary.json": (2796509, "7eb5d0ff184c6095c7c10f9911c0aea492250abd12854f9c3d787c64b1c6397e"),
    "model.bin": (490667713, "d6703dd9f920ff896e45c3d97b490761bed5944937b90bbe6a7245f5652542d4"),
}
# languages the all-language model knows (its own codes), limited to ones the app can read or show
M2M_LANGS = {"en", "es", "pt", "fr", "de", "it", "pl", "tr", "ru", "uk", "vi", "ko", "ja", "zh", "nl", "ro", "cs",
             "hu", "el", "th", "id", "sv"}

# Argos pack id: (from, to, version, size MB); sizes measured from argos-net.com (December 2026)
PACKS = OrderedDict([
    ("es_en", ("es", "en", "1_9", 271)),
    ("pt_en", ("pt", "en", "1_9", 66)),
    ("fr_en", ("fr", "en", "1_9", 63)),
    ("de_en", ("de", "en", "1_3", 143)),
    ("it_en", ("it", "en", "1_0", 83)),
    ("pl_en", ("pl", "en", "1_9", 68)),
    ("tr_en", ("tr", "en", "1_5", 114)),
    ("ru_en", ("ru", "en", "1_9", 149)),
    ("vi_en", ("vi", "en", "1_9", 62)),
    ("ja_en", ("ja", "en", "1_1", 111)),
    ("zh_en", ("zh", "en", "1_9", 71)),
    ("pt_es", ("pt", "es", "1_0", 64)),
    ("es_pt", ("es", "pt", "1_0", 64)),
    ("en_es", ("en", "es", "1_0", 83)),
    ("en_pb", ("en", "pb", "1_9", 63)),
    ("en_fr", ("en", "fr", "1_9", 62)),
    ("en_de", ("en", "de", "1_3", 143)),
    ("en_it", ("en", "it", "1_0", 83)),
    ("en_pl", ("en", "pl", "1_9", 64)),
    ("en_tr", ("en", "tr", "1_5", 114)),
    ("en_ru", ("en", "ru", "1_9", 186)),
    ("en_vi", ("en", "vi", "1_9", 64)),
    ("en_ja", ("en", "ja", "1_1", 114)),
    ("en_zh", ("en", "zh", "1_9", 67)),
    ("en_zt", ("en", "zt", "1_9", 67)),
])
# Argos's Korean packs (ko_en, en_ko) are left out on purpose: on game chat they were mostly nonsense,
# while the all-language model (with the Korean slang list in translate.py) is usable.

_lock = threading.Lock()
_loaded = OrderedDict()     # model id -> loaded model; a few kept in memory
MAX_LOADED = 3


# chat languages the all-language model translated better than the Argos packs in our game-chat tests
PREFER_M2M = {"ru", "ja"}


# ---- codes
def _base(code):
    return code.split("-")[0].lower() if code else ""


def pack_target(target):
    """App target code -> the code Argos packs use for it as a destination."""
    return {"pt": "pb", "zh-Hans": "zh", "zh-Hant": "zt"}.get(target, _base(target))


def direct_pack(src, target):
    """The Argos pack for chat in `src` shown in `target` (or None). Portuguese <-> Spanish packs use 'pt'."""
    src = _base(src)
    for to in {pack_target(target), _base(target)}:
        pid = f"{src}_{to}"
        if pid in PACKS:
            return pid
    return None


def packs_into(target):
    """Every Argos pack that shows chat in `target`, in list order."""
    return [pid for pid in PACKS if direct_pack(PACKS[pid][0], target) == pid]


def m2m_code(code):
    c = _base(code)
    return c if c in M2M_LANGS else None


def size_mb(pid):
    return M2M_MB if pid == M2M else PACKS[pid][3]


# ---- what is on disk
def folder_name(pid):
    if pid == M2M:
        return M2M_DIRNAME
    f, t_, ver, _ = PACKS[pid]
    return f"translate-{f}_{t_}-{ver}"


def _candidates(pid):
    yield DIR / folder_name(pid)
    if pid != M2M:
        # a pack installed by the full argostranslate package (running from source)
        yield Path.home() / ".local" / "share" / "argos-translate" / "packages" / folder_name(pid)


def _tokenizer_file(d):
    for f in ("bpe.model", "sentencepiece.model"):
        if (d / f).exists():
            return d / f
    return None


def pack_dir(pid):
    for d in _candidates(pid):
        if pid == M2M:
            if all((d / f).exists() for f in M2M_FILES):
                return d
        elif (d / "model" / "model.bin").exists() and _tokenizer_file(d):
            return d
    return None


def is_ours(pid):
    """Downloaded by this app (so it may remove it), not by another program."""
    return pack_dir(pid) == DIR / folder_name(pid)


def libraries_ok():
    try:
        import ctranslate2  # noqa: F401
        import sacremoses  # noqa: F401
        import sentencepiece  # noqa: F401
        from argostranslate.tokenizer import BPETokenizer, SentencePieceTokenizer  # noqa: F401
        return True
    except Exception:
        return False


def installed_packs():
    """Ids of everything ready to use: Argos pack ids and/or M2M."""
    if not libraries_ok():
        return set()
    return {pid for pid in list(PACKS) + [M2M] if pack_dir(pid)}


def installed():
    return bool(installed_packs())


def route(src, target, have=None):
    """How chat in `src` would be shown in `target`: a pack id, M2M, or None."""
    have = installed_packs() if have is None else have
    if not src or _base(src) == _base(target):
        return None
    m2m_ok = M2M in have and m2m_code(src) and m2m_code(target)
    if m2m_ok and _base(src) in PREFER_M2M:
        return M2M
    pid = direct_pack(src, target)
    if pid in have:
        return pid
    return M2M if m2m_ok else None


# ---- running
def _model(pid):
    m = _loaded.get(pid)
    if m is not None:
        _loaded.move_to_end(pid)
        return m
    import ctranslate2
    d = pack_dir(pid)
    if d is None:
        raise RuntimeError(f"offline model {pid} not downloaded")
    if pid == M2M:
        import sentencepiece as spm
        tok = spm.SentencePieceProcessor(model_file=str(d / "sentencepiece.bpe.model"))
        m = (ctranslate2.Translator(str(d), device="cpu", inter_threads=1, intra_threads=2), tok)
    else:
        from argostranslate.tokenizer import BPETokenizer, SentencePieceTokenizer
        tf = _tokenizer_file(d)
        f, t_ = PACKS[pid][:2]
        tok = BPETokenizer(tf, f, t_) if tf.name == "bpe.model" else SentencePieceTokenizer(tf)
        m = (ctranslate2.Translator(str(d / "model"), device="cpu", inter_threads=1, intra_threads=2), tok)
    _loaded[pid] = m
    while len(_loaded) > MAX_LOADED:
        _loaded.popitem(last=False)
    return m


def translate_with(pid, text, src=None, target=None):
    """Translate with one model. The all-language model needs src and target."""
    with _lock:
        tr, tok = _model(pid)
        if pid == M2M:
            toks = [f"__{m2m_code(src)}__"] + tok.encode(text, out_type=str) + ["</s>"]
            r = tr.translate_batch([toks], target_prefix=[[f"__{m2m_code(target)}__"]], beam_size=4,
                                   max_decoding_length=200)
            return tok.decode(r[0].hypotheses[0][1:]).strip()
        hyp = tr.translate_batch([tok.encode(text)], beam_size=4, max_decoding_length=256)[0].hypotheses[0]
        return tok.decode(hyp).strip()


# ---- download / remove
def _fetch(url, dest, progress, cancelled, done_before=0, total_all=0):
    req = urllib.request.Request(url, headers={"User-Agent": "LanguageDiff"})
    with urllib.request.urlopen(req, timeout=30) as r, open(dest, "wb") as f:
        total = int(r.headers.get("Content-Length") or 0)
        done = 0
        while True:
            if cancelled():
                raise InterruptedError("cancelled")
            chunk = r.read(1 << 20)
            if not chunk:
                break
            f.write(chunk)
            done += len(chunk)
            if progress:
                progress(done_before + done, total_all or total)
    if total and done != total:
        raise IOError("download incomplete")
    return done


def _sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def _move_dir(src, dst):
    """Put folder src at dst (replacing it). A plain rename first; Windows refuses that in some folders (an
    encrypted %APPDATA% gave "WinError 17: cannot move the file to a different disk drive" on the same drive),
    so then copy and delete."""
    shutil.rmtree(dst, ignore_errors=True)
    try:
        os.rename(src, dst)
    except OSError:
        shutil.copytree(src, dst)
        shutil.rmtree(src, ignore_errors=True)


def download(pid, progress=None, cancelled=lambda: False):
    """Downloads one pack (or the all-language model) into DIR. progress(done_bytes, total_bytes).
    Raises on failure/cancel."""
    DIR.mkdir(parents=True, exist_ok=True)
    name = folder_name(pid)
    if pid == M2M:
        tmp = DIR / (name + ".part")
        shutil.rmtree(tmp, ignore_errors=True)
        tmp.mkdir()
        try:
            total = sum(n for n, _ in M2M_FILES.values())
            done = 0
            for f, (n, sha) in M2M_FILES.items():
                done += _fetch(M2M_URL + f, tmp / f, progress, cancelled, done, total)
                if (tmp / f).stat().st_size != n or _sha256(tmp / f) != sha:
                    raise IOError(f"{f} is not the expected file")
            _move_dir(tmp, DIR / name)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)
    else:
        part = DIR / (name + ".part")
        try:
            _fetch(ARGOS_URL + name + ".argosmodel", part, progress, cancelled)
            tmp = DIR / (name + ".unpack")
            shutil.rmtree(tmp, ignore_errors=True)
            with zipfile.ZipFile(part) as z:
                for m in z.namelist():          # the archive holds one folder; refuse paths that leave it
                    if m.startswith(("/", "\\")) or ".." in Path(m).parts:
                        raise IOError("unexpected file in the language pack")
                z.extractall(tmp)
            inner = next((p for p in tmp.iterdir() if p.is_dir()), tmp)
            _move_dir(inner, DIR / name)
            shutil.rmtree(tmp, ignore_errors=True)
            # the sentence splitter (stanza) isn't used: drop it to save space
            shutil.rmtree(DIR / name / "stanza", ignore_errors=True)
        finally:
            part.unlink(missing_ok=True)
    if pack_dir(pid) is None:
        raise IOError("the download is incomplete")


def remove(pid):
    with _lock:
        _loaded.pop(pid, None)
    if is_ours(pid):
        shutil.rmtree(DIR / folder_name(pid), ignore_errors=True)
