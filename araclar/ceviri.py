#!/usr/bin/env python3
"""KilitX çeviri aracı.

Kaynak dil Türkçedir; koddaki Türkçe metin aynı zamanda çeviri anahtarıdır:
  Rust:  tr!("Kilitle")   tr!("{n} bilgisayar kilitlendi", n = sayi)
  Dart:  tr('Kilitle')    tr('{n} bilgisayar kilitlendi', {'n': sayi})

Alanlar (her birinin kendi katalog klasörü vardır):
  masaustu  common/, yonetim/, istemci/  ->  locales/<dil>.json
  mobil     mobil/lib/                   ->  mobil/assets/locales/<dil>.json

Komutlar:
  cikar                   Koddaki tr!(...) / tr(...) metinlerini toplar, kaynak katalogları
                          (locales/_kaynak.json, locales/_kaynak_mobil.json: metin -> kullanıldığı
                          yerler) günceller.
  durum                   Her dil için çevrilmiş / eksik metin sayısı.
  denetle                 CI denetimi: JSON geçerli mi, yer tutucular eşleşiyor mu,
                          kaynak katalog kodla güncel mi. Hata varsa çıkış kodu 1.
  yeni-dil KOD AD         Yeni dil dosyalarını oluşturur (ör. yeni-dil de Deutsch).
  disa-aktar --dil KOD    Eksik (ya da --hepsi ile tüm) metinleri CSV olarak verir; herhangi bir
                          makine çevirisi servisine (DeepL, Google Translate...) ya da çevirmene
                          gönderilebilir. Sütunlar: kaynak, ceviri, yerler.
  ice-aktar --dil KOD DOSYA.csv
                          Doldurulmuş CSV'yi (yer tutucu denetimiyle) kataloğa işler.
  cevir --dil KOD         Eksik metinleri Claude ile çevirir (yapay zekâ çevirisi). Sözlük:
                          locales/_sozluk.json. Gerekenler: `pip install anthropic` ve
                          ANTHROPIC_API_KEY (ya da `ant auth login`).

Yalnızca `cevir` dış servise bağlanır; diğer komutlar standart kütüphaneyle çalışır.
"""

from __future__ import annotations

import argparse
import csv
import json
import re
import sys
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE_LANG = "tr"
GLOSSARY = ROOT / "locales" / "_sozluk.json"
PLACEHOLDER = re.compile(r"(?<!\{)\{([A-Za-z_][A-Za-z0-9_]*)\}(?!\})")


@dataclass(frozen=True)
class Domain:
    name: str
    roots: tuple[str, ...]
    ext: str
    catalog_dir: str
    source_file: str

    @property
    def dir(self) -> Path:
        return ROOT / self.catalog_dir

    @property
    def source(self) -> Path:
        return ROOT / self.source_file


DOMAINS = (
    Domain("masaustu", ("common/src", "yonetim/src", "istemci/src"), ".rs", "locales", "locales/_kaynak.json"),
    # Mobil kaynak katalog uygulama paketine girmesin diye kök locales/ klasöründedir.
    Domain("mobil", ("mobil/lib",), ".dart", "mobil/assets/locales", "locales/_kaynak_mobil.json"),
)


# ---------------------------------------------------------------- çıkarma

RUST_CALL = re.compile(r'\btr(?:_noop)?!\(\s*(r#*)?"')
DART_CALL = re.compile(r"(?<![\w.])tr\(\s*(r)?('''|\"\"\"|'|\")")


def _rust_string(src: str, i: int, raw_hashes: str | None) -> tuple[str, int]:
    """`i` açılış tırnağından sonraki konum. (metin, kapanıştan sonraki konum)"""
    if raw_hashes is not None:
        end = src.index('"' + raw_hashes[1:], i)
        return src[i:end], end + len(raw_hashes)
    out, n = [], len(src)
    while i < n:
        c = src[i]
        if c == '"':
            return "".join(out), i + 1
        if c == "\\":
            nxt = src[i + 1]
            if nxt == "\n" or (nxt == "\r" and src[i + 2] == "\n"):
                i += 2 if nxt == "\n" else 3
                while i < n and src[i] in " \t\r\n":
                    i += 1
                continue
            if nxt == "u":
                end = src.index("}", i)
                out.append(chr(int(src[i + 3 : end], 16)))
                i = end + 1
                continue
            if nxt == "x":
                out.append(chr(int(src[i + 2 : i + 4], 16)))
                i += 4
                continue
            out.append({"n": "\n", "t": "\t", "r": "\r", "0": "\0"}.get(nxt, nxt))
            i += 2
            continue
        out.append(c)
        i += 1
    raise ValueError("kapanmamış dize")


def _dart_string(src: str, i: int, quote: str, raw: bool) -> tuple[str, int]:
    out, n = [], len(src)
    while i < n:
        if src.startswith(quote, i):
            return "".join(out), i + len(quote)
        c = src[i]
        if c == "\\" and not raw:
            nxt = src[i + 1]
            if nxt == "u":
                if src[i + 2] == "{":
                    end = src.index("}", i)
                    out.append(chr(int(src[i + 3 : end], 16)))
                    i = end + 1
                else:
                    out.append(chr(int(src[i + 2 : i + 6], 16)))
                    i += 6
                continue
            out.append({"n": "\n", "t": "\t", "r": "\r"}.get(nxt, nxt))
            i += 2
            continue
        if c == "$" and not raw:
            raise ValueError("tr() metninde $ ile değişken kullanılamaz; {ad} yer tutucusu kullanın")
        out.append(c)
        i += 1
    raise ValueError("kapanmamış dize")


def _dart_concat(src: str, text: str, i: int) -> tuple[str, int]:
    """Dart'ta yan yana yazılan dizeler ('a' 'b') tek dizedir."""
    pat = re.compile(r"\s*(r)?('''|\"\"\"|'|\")")
    while True:
        m = pat.match(src, i)
        if not m:
            return text, i
        part, i = _dart_string(src, m.end(), m.group(2), bool(m.group(1)))
        text += part


def extract(domain: Domain) -> tuple[dict[str, list[str]], list[str]]:
    found: dict[str, list[str]] = {}
    errors: list[str] = []
    for root in domain.roots:
        for path in sorted((ROOT / root).rglob(f"*{domain.ext}")):
            src = path.read_text(encoding="utf-8")
            rel = path.relative_to(ROOT).as_posix()
            pattern = RUST_CALL if domain.ext == ".rs" else DART_CALL
            for m in pattern.finditer(src):
                line = src.count("\n", 0, m.start()) + 1
                if "//" in src[src.rfind("\n", 0, m.start()) + 1 : m.start()]:
                    continue  # yorum satırındaki örnekler
                try:
                    if domain.ext == ".rs":
                        text, _ = _rust_string(src, m.end(), m.group(1))
                    else:
                        text, end = _dart_string(src, m.end(), m.group(2), bool(m.group(1)))
                        text, _ = _dart_concat(src, text, end)
                except (ValueError, IndexError) as e:
                    errors.append(f"{rel}:{line}: {e}")
                    continue
                if text.strip():
                    found.setdefault(text, []).append(f"{rel}:{line}")
    return dict(sorted(found.items())), errors


# ---------------------------------------------------------------- katalog dosyaları


def read_json(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def write_json(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")


def languages(domain: Domain) -> list[str]:
    if not domain.dir.is_dir():
        return []
    return sorted(p.stem for p in domain.dir.glob("*.json") if not p.stem.startswith("_") and p.stem != SOURCE_LANG)


def load_source(domain: Domain) -> dict[str, list[str]]:
    path = domain.source
    if not path.exists():
        return {}
    return {k: v.get("yerler", []) for k, v in read_json(path).items() if not k.startswith("_")}


def save_source(domain: Domain, found: dict[str, list[str]]) -> None:
    data: dict = {
        "_aciklama": "OTOMATİK ÜRETİLİR, elle düzenlemeyin: python araclar/ceviri.py cikar. "
        "Anahtar: koddaki Türkçe kaynak metin; yerler: kullanıldığı dosya:satır."
    }
    data.update({k: {"yerler": v} for k, v in found.items()})
    write_json(domain.source, data)


def load_catalog(domain: Domain, lang: str) -> dict:
    path = domain.dir / f"{lang}.json"
    return read_json(path) if path.exists() else {"_meta": {"name": lang, "source": SOURCE_LANG}}


def save_catalog(domain: Domain, lang: str, cat: dict, order: list[str]) -> None:
    meta = {k: v for k, v in cat.items() if k.startswith("_")}
    body = {k: v for k, v in cat.items() if not k.startswith("_")}
    ordered = {k: body[k] for k in order if k in body}
    ordered.update({k: v for k, v in sorted(body.items()) if k not in ordered})
    write_json(domain.dir / f"{lang}.json", {**meta, **ordered})


def placeholders(text: str) -> list[str]:
    return sorted(PLACEHOLDER.findall(text))


def selected(args) -> list[Domain]:
    return [d for d in DOMAINS if not args.alan or d.name == args.alan]


# ---------------------------------------------------------------- komutlar


def cmd_cikar(args) -> int:
    rc = 0
    for d in selected(args):
        found, errors = extract(d)
        for e in errors:
            print(f"HATA {e}", file=sys.stderr)
            rc = 1
        old = load_source(d)
        save_source(d, found)
        added = len(set(found) - set(old))
        removed = sorted(set(old) - set(found))
        print(f"[{d.name}] {len(found)} metin ({added} yeni, {len(removed)} kaldırıldı) -> {d.source_file}")
        if args.temizle:
            for lang in languages(d):
                cat = load_catalog(d, lang)
                stale = [k for k in cat if not k.startswith("_") and k not in found]
                for k in stale:
                    del cat[k]
                if stale:
                    save_catalog(d, lang, cat, list(found))
                    print(f"  {lang}: kodda artık olmayan {len(stale)} çeviri silindi")
    return rc


def cmd_durum(args) -> int:
    for d in selected(args):
        src = load_source(d)
        print(f"[{d.name}] {len(src)} kaynak metin")
        for lang in languages(d):
            cat = load_catalog(d, lang)
            done = sum(1 for k in src if cat.get(k))
            stale = sum(1 for k in cat if not k.startswith("_") and k not in src)
            pct = 100 * done // max(len(src), 1)
            print(f"  {lang:8} {cat.get('_meta', {}).get('name', ''):14} {done}/{len(src)} (%{pct})"
                  + (f", {stale} eski" if stale else ""))
    return 0


def cmd_denetle(args) -> int:
    errors: list[str] = []
    warnings: list[str] = []
    for d in selected(args):
        found, ex_errors = extract(d)
        errors += ex_errors
        if found != load_source(d):
            errors.append(f"[{d.name}] {d.source_file} kodla güncel değil: python araclar/ceviri.py cikar")
        for text, where in found.items():
            if text != text.strip():
                warnings.append(f"{where[0]}: metnin başında/sonunda boşluk var: {text!r}")
        for lang in languages(d):
            path = d.dir / f"{lang}.json"
            try:
                cat = read_json(path)
            except json.JSONDecodeError as e:
                errors.append(f"{path.relative_to(ROOT)}: geçersiz JSON: {e}")
                continue
            for k, v in cat.items():
                if k.startswith("_") or not v:
                    continue
                if not isinstance(v, str):
                    errors.append(f"{path.relative_to(ROOT)}: {k!r} değeri metin değil")
                elif placeholders(k) != placeholders(v):
                    errors.append(f"{path.relative_to(ROOT)}: yer tutucular farklı: {k!r} -> {v!r}")
    mob = {p.name for p in (ROOT / "mobil/assets/locales").glob("*.json") if not p.stem.startswith("_")}
    desk = {p.name for p in (ROOT / "locales").glob("*.json") if not p.stem.startswith("_")}
    if mob != desk and not args.alan:
        warnings.append(f"masaüstü ve mobil dilleri farklı: {sorted(desk ^ mob)} (yeni-dil ikisini birden oluşturur)")
    for w in warnings:
        print(f"UYARI {w}")
    for e in errors:
        print(f"HATA {e}", file=sys.stderr)
    print("Çeviri denetimi: " + ("başarısız" if errors else "tamam"))
    return 1 if errors else 0


def cmd_yeni_dil(args) -> int:
    code = args.kod
    if not re.fullmatch(r"[a-z]{2,3}(-[A-Z]{2})?", code):
        print("Dil kodu 'en', 'de', 'pt-BR' biçiminde olmalı.", file=sys.stderr)
        return 1
    for d in DOMAINS:
        path = d.dir / f"{code}.json"
        if path.exists():
            print(f"{path.relative_to(ROOT)} zaten var")
            continue
        write_json(path, {"_meta": {"name": args.ad, "source": SOURCE_LANG}})
        print(f"{path.relative_to(ROOT)} oluşturuldu")
    print(f"Sözlüğe ({GLOSSARY.relative_to(ROOT)}) '{code}' için terim ve üslup eklemeniz çeviri kalitesini artırır.")
    return 0


def _pending(d: Domain, lang: str, everything: bool) -> tuple[dict[str, list[str]], dict, list[str]]:
    src = load_source(d)
    cat = load_catalog(d, lang)
    todo = [k for k in src if everything or not cat.get(k)]
    return src, cat, todo


def cmd_disa_aktar(args) -> int:
    out = Path(args.cikti or f"ceviri-{args.dil}.csv")
    with out.open("w", encoding="utf-8-sig", newline="") as f:
        w = csv.writer(f)
        w.writerow(["alan", "kaynak", "ceviri", "yerler"])
        n = 0
        for d in selected(args):
            src, cat, todo = _pending(d, args.dil, args.hepsi)
            for k in todo:
                w.writerow([d.name, k, cat.get(k, ""), " ".join(src[k][:3])])
                n += 1
    print(f"{n} metin -> {out}")
    return 0


def cmd_ice_aktar(args) -> int:
    rows = list(csv.DictReader(Path(args.dosya).open(encoding="utf-8-sig", newline="")))
    rc = 0
    for d in selected(args):
        src = load_source(d)
        cat = load_catalog(d, args.dil)
        n = 0
        for r in rows:
            k, v = r.get("kaynak", ""), (r.get("ceviri") or "").strip()
            if r.get("alan", d.name) != d.name or not v or k not in src:
                continue
            if placeholders(k) != placeholders(v):
                print(f"ATLANDI (yer tutucular farklı): {k!r} -> {v!r}", file=sys.stderr)
                rc = 1
                continue
            cat[k] = v
            n += 1
        save_catalog(d, args.dil, cat, list(src))
        print(f"[{d.name}] {n} çeviri işlendi -> {d.catalog_dir}/{args.dil}.json")
    return rc


# ---------------------------------------------------------------- yapay zekâ çevirisi

SYSTEM_PROMPT = """You translate the user interface of KilitX, open-source software that schools use to \
lock, monitor and manage the computers in a computer lab and smart boards in classrooms. It has a \
management panel for the teacher, a client with a lock screen on student computers, and a mobile app \
that generates 5-digit unlock codes.

You receive Turkish source strings and translate them into the target language for end users \
(teachers, school IT staff, students).

Rules:
- Keep every placeholder in curly braces, like {n} or {ad}, exactly as written: same name, braces \
included, never translated. You may move it within the sentence to fit the target grammar.
- Keep emoji, symbols (such as ⬆ ✔ 📥), leading/trailing punctuation, line breaks and keyboard \
shortcuts as in the source.
- Keep the length close to the source: these are buttons, labels, menu items and short messages.
- Use the context (file and the code around the string) to decide whether a string is a button, \
title, label or message, and translate accordingly.
- Never translate the protected terms. Use the glossary terms consistently.
- Return one translation for every id you receive."""


def _snippet(where: list[str], radius: int = 1) -> str:
    if not where:
        return ""
    file, _, line = where[0].rpartition(":")
    try:
        lines = (ROOT / file).read_text(encoding="utf-8").splitlines()
        i = int(line) - 1
        return "\n".join(l.strip() for l in lines[max(0, i - radius) : i + radius + 1])[:400]
    except (OSError, ValueError):
        return ""


def _glossary_text(lang: str) -> str:
    if not GLOSSARY.exists():
        return ""
    g = read_json(GLOSSARY)
    base = lang.split("-")[0]
    terms = g.get("terimler", {}).get(lang) or g.get("terimler", {}).get(base) or {}
    style = g.get("uslup", {}).get(lang) or g.get("uslup", {}).get(base) or ""
    parts = []
    if g.get("cevrilmez"):
        parts.append("Protected terms (never translate): " + ", ".join(g["cevrilmez"]))
    if terms:
        parts.append("Glossary (Turkish -> target):\n" + "\n".join(f"- {k} -> {v}" for k, v in terms.items()))
    if style:
        parts.append("Style: " + style)
    return "\n\n".join(parts)


SCHEMA = {
    "type": "object",
    "properties": {
        "ceviriler": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"id": {"type": "integer"}, "ceviri": {"type": "string"}},
                "required": ["id", "ceviri"],
                "additionalProperties": False,
            },
        }
    },
    "required": ["ceviriler"],
    "additionalProperties": False,
}


def _translate_batch(client, args, lang_name: str, items: list[tuple[int, str, list[str]]]) -> dict[int, str]:
    import anthropic

    payload = [
        {"id": i, "kaynak": text, "yer": where[0] if where else "", "kod": _snippet(where)}
        for i, text, where in items
    ]
    user = (
        f"Target language: {lang_name} ({args.dil})\n\n{_glossary_text(args.dil)}\n\n"
        "Translate the 'kaynak' field of each item. 'yer' is the file:line where the string is used "
        "and 'kod' the code around it (context only, do not translate).\n\n"
        + json.dumps(payload, ensure_ascii=False, indent=1)
    )
    try:
        response = client.beta.messages.create(
            model=args.model,
            max_tokens=16000,
            betas=["server-side-fallback-2026-07-01"],
            fallbacks="default",
            output_config={"effort": args.effort, "format": {"type": "json_schema", "schema": SCHEMA}},
            system=SYSTEM_PROMPT,
            messages=[{"role": "user", "content": user}],
        )
    except anthropic.AuthenticationError:
        sys.exit("Claude API kimlik doğrulaması başarısız: ANTHROPIC_API_KEY ayarlayın ya da `ant auth login` çalıştırın.")
    except anthropic.BadRequestError as e:
        print(f"İstek reddedildi: {e.message}", file=sys.stderr)
        return {}
    except anthropic.RateLimitError:
        print("Hız sınırına takıldı; bu grup atlandı, komutu yeniden çalıştırın.", file=sys.stderr)
        return {}
    except anthropic.APIStatusError as e:
        print(f"API hatası ({e.status_code}): {e.message}", file=sys.stderr)
        return {}
    except anthropic.APIConnectionError:
        print("Claude API'ye bağlanılamadı.", file=sys.stderr)
        return {}

    if response.stop_reason == "refusal":
        print("Model bu grubu çevirmeyi reddetti; atlandı.", file=sys.stderr)
        return {}
    if response.stop_reason == "max_tokens":
        print("Yanıt kesildi; daha küçük --grup ile yeniden deneyin.", file=sys.stderr)
        return {}
    text = next((b.text for b in response.content if b.type == "text"), "")
    try:
        data = json.loads(text)
    except json.JSONDecodeError:
        print("Yanıt JSON olarak okunamadı; grup atlandı.", file=sys.stderr)
        return {}
    return {int(e["id"]): e["ceviri"] for e in data.get("ceviriler", [])}


def cmd_cevir(args) -> int:
    try:
        import anthropic
    except ImportError:
        sys.exit("Önce Anthropic SDK'yı kurun: pip install -r araclar/requirements.txt")

    client = anthropic.Anthropic(max_retries=4)
    rc = 0
    for d in selected(args):
        src, cat, todo = _pending(d, args.dil, args.hepsi)
        if args.sinir:
            todo = todo[: args.sinir]
        lang_name = cat.get("_meta", {}).get("name", args.dil)
        print(f"[{d.name}] {args.dil}: {len(todo)} metin çevrilecek")
        for start in range(0, len(todo), args.grup):
            batch = todo[start : start + args.grup]
            items = [(start + j, text, src[text]) for j, text in enumerate(batch)]
            result = _translate_batch(client, args, lang_name, items)
            ok = 0
            for i, text, _ in items:
                v = (result.get(i) or "").strip()
                if not v:
                    continue
                if placeholders(text) != placeholders(v):
                    print(f"  ATLANDI (yer tutucular farklı): {text!r} -> {v!r}", file=sys.stderr)
                    rc = 1
                    continue
                cat[text] = v
                ok += 1
            # Her gruptan sonra kaydet: yarıda kalırsa yapılan iş kaybolmaz.
            save_catalog(d, args.dil, cat, list(src))
            print(f"  {min(start + len(batch), len(todo))}/{len(todo)} (+{ok})")
    print("Bitti. Çevirileri gözden geçirip `python araclar/ceviri.py denetle` çalıştırın.")
    return rc


def main() -> int:
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--alan", choices=[d.name for d in DOMAINS], help="yalnızca bu alan")
    sub = p.add_subparsers(dest="komut", required=True)

    s = sub.add_parser("cikar", help="koddan kaynak metinleri topla")
    s.add_argument("--temizle", action="store_true", help="kodda artık olmayan çevirileri sil")
    s.set_defaults(fn=cmd_cikar)
    sub.add_parser("durum", help="çeviri durumu").set_defaults(fn=cmd_durum)
    sub.add_parser("denetle", help="CI denetimi").set_defaults(fn=cmd_denetle)

    s = sub.add_parser("yeni-dil", help="yeni dil ekle")
    s.add_argument("kod")
    s.add_argument("ad", help="dilin kendi dilindeki adı, ör. Deutsch")
    s.set_defaults(fn=cmd_yeni_dil)

    s = sub.add_parser("disa-aktar", help="makine çevirisi / çevirmen için CSV")
    s.add_argument("--dil", required=True)
    s.add_argument("--hepsi", action="store_true", help="çevrilmiş olanlar dahil")
    s.add_argument("--cikti")
    s.set_defaults(fn=cmd_disa_aktar)

    s = sub.add_parser("ice-aktar", help="doldurulmuş CSV'yi kataloğa işle")
    s.add_argument("--dil", required=True)
    s.add_argument("dosya")
    s.set_defaults(fn=cmd_ice_aktar)

    s = sub.add_parser("cevir", help="eksikleri Claude ile çevir")
    s.add_argument("--dil", required=True)
    s.add_argument("--hepsi", action="store_true", help="çevrilmiş olanları da yeniden çevir")
    s.add_argument("--grup", type=int, default=60, help="istek başına metin sayısı")
    s.add_argument("--sinir", type=int, default=0, help="en fazla bu kadar metin (deneme için)")
    s.add_argument("--model", default="claude-opus-5-5")
    s.add_argument("--effort", default="medium", choices=["low", "medium", "high", "xhigh", "max"])
    s.set_defaults(fn=cmd_cevir)

    args = p.parse_args()
    if getattr(args, "dil", None) and args.komut != "yeni-dil":
        if not any((d.dir / f"{args.dil}.json").exists() for d in selected(args)):
            sys.exit(f"'{args.dil}' dili yok. Önce: python araclar/ceviri.py yeni-dil {args.dil} <Ad>")
    return args.fn(args)


if __name__ == "__main__":
    sys.exit(main())
