#!/usr/bin/env python3
"""Downloads word frequencies and emoji data and writes the app's assets.

Dictionaries are "word<TAB>weight" lines, sorted the way Java compares strings so
that the app can binary search them. Weight is 1-255 on a log scale.
"""
import math
import pathlib
import unicodedata
import urllib.request
from xml.etree import ElementTree

ASSETS = pathlib.Path(__file__).resolve().parent.parent / "app/src/main/assets"
WORDS = "https://raw.githubusercontent.com/hermitdave/FrequencyWords/master/content/2018/{0}/{0}_{1}.txt"
EMOJI = "https://unicode.org/Public/emoji/latest/emoji-test.txt"
# The words people look an emoji up by, beyond its name.
KEYWORDS = "https://raw.githubusercontent.com/unicode-org/cldr/main/common/annotations/en.xml"
LIMIT = 30000
# Lists that only come complete.
FULL = {"ur", "hi"}
LANGUAGES = ["en", "ur", "hi", "es", "ar", "fr", "bn", "pt", "ru", "id"]
# Contractions, which the source lists split in two.
EXTRA = {
    "en": "don't can't won't isn't aren't wasn't didn't doesn't haven't hasn't couldn't wouldn't shouldn't "
    "i'm i've i'll i'd you're you've you'll we're we've we'll they're they've it's that's there's what's "
    "he's she's let's".split(),
    "fr": "c'est j'ai".split(),
}
# The same, but less common.
EXTRA_RARER = {
    "en": "i'd you'd he'd she'd we'd they'd he'll she'll it'll that'll who's who'll here's how's where's weren't "
    "hadn't mustn't ain't could've would've should've o'clock ma'am".split(),
    "fr": "n'ai n'as n'es n'est n'a n'ont n'êtes n'avez n'avais n'avait n'était n'en n'y n'aime n'importe j'avais j'étais "
    "j'aime j'aimerais j'aurais j'en j'y j'espère j'arrive j'adore t'ai t'as t'es t'en t'aime t'inquiète m'a m'as "
    "m'en m'appelle m'avez l'ai l'as l'a l'avez l'air l'argent l'heure l'homme l'amour l'eau l'école l'autre l'hôpital "
    "l'histoire l'aide l'intérieur l'un l'une l'on s'est s'il s'ils s'en s'appelle s'agit d'un d'une d'accord d'abord "
    "d'ici d'autres d'autre d'être d'avoir d'aller d'où d'argent d'habitude qu'il qu'elle qu'on qu'ils qu'un qu'une "
    "qu'est qu'à qu'en c'était jusqu'à quelqu'un".split(),
}
# Misspellings in the source that would stop autocorrect from fixing them.
MISSPELT = {"en": set("dont cant isnt arent wasnt didnt doesnt havent hasnt couldnt wouldnt shouldnt im ive youre youve thats theyre theyve".split())}
# The script each language is written in; other words in the lists are noise.
SCRIPTS = {"ur": "ARABIC", "ar": "ARABIC", "hi": "DEVANAGARI", "bn": "BENGALI", "ru": "CYRILLIC"}


def fetch(url):
    with urllib.request.urlopen(url) as response:
        return response.read().decode("utf-8")


def usable(word, script):
    if not 1 <= len(word) <= 24:
        return False
    for ch in word:
        if ch in "'\u200c":
            continue
        if unicodedata.category(ch)[0] not in "LM":
            return False
        if not unicodedata.name(ch, "").startswith(script):
            return False
    return word[0] not in "'\u200c"


def dictionary(language):
    script = SCRIPTS.get(language, "LATIN")
    found = []
    for line in fetch(WORDS.format(language, "full" if language in FULL else "50k")).splitlines():
        parts = line.split()
        # Contractions arrive split, as "'s" or "n't"; skip the fragments.
        if len(parts) == 2 and usable(parts[0], script) and parts[1].isdigit():
            if not parts[0].startswith("n't") and parts[0] not in MISSPELT.get(language, ()):
                found.append((parts[0], int(parts[1])))
        if len(found) == LIMIT:
            break
    extra = {w: found[1000][1] for w in EXTRA_RARER.get(language, [])}
    extra.update({w: found[100][1] for w in EXTRA.get(language, [])})
    found = [f for f in found if f[0] not in extra] + list(extra.items())
    top = math.log(found[0][1] + 1)
    found.sort(key=lambda item: item[0].encode("utf-16-be"))
    out = "".join(f"{w}\t{max(1, round(255 * math.log(n + 1) / top))}\n" for w, n in found)
    (ASSETS / "dict" / f"{language}.txt").write_text(out, encoding="utf-8")
    print(language, len(found))


def keywords():
    """Emoji, without variation selectors, to the single words that describe it."""
    found = {}
    for note in ElementTree.fromstring(fetch(KEYWORDS)).iter("annotation"):
        if note.get("type") != "tts":
            words = [w for phrase in note.text.split("|") for w in phrase.lower().split()]
            found[note.get("cp").replace("\ufe0f", "")] = " ".join(dict.fromkeys(words))
    return found


def emoji():
    words = keywords()
    groups = []
    for line in fetch(EMOJI).splitlines():
        if line.startswith("# group:"):
            name = line.split(":", 1)[1].strip()
            if name != "Component":
                groups.append((name, []))
        elif "; fully-qualified" in line:
            codes, rest = line.split(";", 1)
            points = [int(c, 16) for c in codes.split()]
            # Skin tone variants are left out; the app offers the base emoji.
            if any(0x1F3FB <= p <= 0x1F3FF for p in points):
                continue
            label = rest.split("#", 1)[1].split(" ", 3)[3]
            groups[-1][1].append(("".join(map(chr, points)), label))
    out = "".join(
        f"#{name}\n" + "".join(f"{e}\t{label}\t{words.get(e.replace(chr(0xfe0f), ''), '')}\n" for e, label in items)
        for name, items in groups
    )
    (ASSETS / "emoji.txt").write_text(out, encoding="utf-8")
    print("emoji", sum(len(items) for _, items in groups))


if __name__ == "__main__":
    (ASSETS / "dict").mkdir(parents=True, exist_ok=True)
    for code in LANGUAGES:
        dictionary(code)
    emoji()
