#!/usr/bin/env python3
"""Counts which words follow which in film subtitles and writes assets/next/*.bin.

Run after make_assets.py, whose dictionaries it numbers the words by. Downloads
are kept in ~/.cache/keyboard-plus. Takes a few minutes.

    make_next.py [--limit BYTES] [--out DIR] [language ...]

A file is big-endian, with n the size of the dictionary, and n itself standing
for the start of a sentence as a word:

    int n, int contexts, float slope, float base
    int[n + 2]         where the followers of each single word start
    int[n + 2]         where the contexts ending in each word start
    int[contexts + 1]  where the followers of each context start
    short[contexts]    the word before the context's last one, ascending
    short[]            the followers, likeliest first
    byte[]             how unlikely each follower is: -16 log2(probability)

A dictionary word is itself exp(slope * weight + base) likely.
"""
import argparse
import bz2
import collections
import itertools
import math
import multiprocessing
import os
import pathlib
import re
import struct
import sys
import unicodedata
import urllib.request
import zlib
from array import array

import make_assets

ASSETS = make_assets.ASSETS
CACHE = pathlib.Path(os.environ.get("XDG_CACHE_HOME", pathlib.Path.home() / ".cache")) / "keyboard-plus"
SUBTITLES = "https://object.pouta.csc.fi/OPUS-OpenSubtitles/v2018/mono/{}.txt.gz"
# The start of each compressed file, which is plenty.
SAMPLE = 80_000_000
TRAINING = 0.98
# More sentences, for languages with few subtitles.
TATOEBA = "https://downloads.tatoeba.org/exports/per_language/{0}/{0}_sentences.tsv.bz2"
TATOEBA_CODES = {"ur": "urd", "hi": "hin", "bn": "ben"}
RUDE = "https://raw.githubusercontent.com/LDNOOBW/List-of-Dirty-Naughty-Obscene-and-Otherwise-Bad-Words/master/{}"
RUDE_LISTS = {"en", "es", "ar", "fr", "hi", "pt", "ru"}
# Never suggested as the next word, beyond those lists.
RUDER = {
    "en": "hell damn damned goddamn goddamned fucked fucker fuckin motherfucker shitty bullshit bastards crap dick ass "
    "asshole assholes bitches whore whores kill dead die piss pissed",
    "es": "mierda puta puto putas joder jodido jodida cabrón cabrones coño culo pendejo maldita maldito matar",
    "fr": "merde putain connard connards conne con salope foutre foutu cul bordel tuer enculé",
    "pt": "merda porra puta caralho foda foder cu bunda maldito maldita desgraçado matar",
    "ru": "блядь блять сука хуй дерьмо ублюдок черт чёрт задница хрен хрена убить",
    "id": "sialan bajingan brengsek keparat jalang bangsat anjing tahi kontol memek ngentot persetan bunuh",
    "ar": "اللعنة اللعين اللعينة تبا تباً عاهرة العاهرة سحقا سحقاً",
    "ur": "لعنت کتیا حرامی کمینے",
    "hi": "साला साले साली कमीने कमीना हरामी कुतिया बकवास",
    "bn": "শালা মাগি বেশ্যা হারামি বাল",
}
# Lone letters that are words; the others are initials or scraps.
SINGLE = {"en": "ai", "es": "aeoyu", "fr": "àaôy", "pt": "aeoàé", "id": ""}
CREDITS = re.compile(r"subtitle|subtítul|legenda|sous-titr|traduc|субтитр|перевод:|ترجمة|www|http|\.com|sync|♪", re.I)
MARKUP = re.compile(r"<[^>]*>|\{[^}]*\}")
MARKS = "".join(re.escape(chr(c)) for c in range(0x300, 0x11000) if unicodedata.category(chr(c)) in ("Mn", "Mc"))
# As in TextRules: a word, something that starts a new clause, or anything else.
TOKEN = re.compile(rf"(?:[^\W\d_]|['\u200c{MARKS}])+|([.,;:!?…\"“”«»()\[\]¿¡،؛۔؟।]+)|[^\s]", re.U)


def download(url, name, size=None):
    path = CACHE / name
    if not path.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        request = urllib.request.Request(url, headers={"Range": f"bytes=0-{size - 1}"} if size else {})
        with urllib.request.urlopen(request) as response:
            data = response.read()
        partial = path.with_suffix(".part")
        partial.write_bytes(data)
        partial.rename(path)
    return path


def subtitles(language, first=0.0, last=1.0):
    """The lines between two points of the sample."""
    inflate = zlib.decompressobj(31)
    rest = b""
    path = download(SUBTITLES.format(language), f"{language}.gz", SAMPLE)
    size = path.stat().st_size
    with open(path, "rb") as file:
        while chunk := file.read(1 << 16):
            text = inflate.decompress(chunk)
            if not first < file.tell() / size <= last:
                continue
            *lines, rest = (rest + text).split(b"\n")
            for line in lines:
                yield line.decode("utf-8", "ignore")


def sentences(language):
    """The text to learn from. The end of the subtitles is left out, for measuring."""
    yield from subtitles(language, last=TRAINING)
    code = TATOEBA_CODES.get(language)
    if code:
        with bz2.open(download(TATOEBA.format(code), f"tatoeba-{language}.bz2"), "rt", encoding="utf-8") as file:
            for line in file:
                yield line.rstrip("\n").split("\t")[-1]


def tokens(line):
    """The words of a line in lower case, "" where a clause starts and None for anything else."""
    line = MARKUP.sub("", line).strip().lstrip("-–— ").lower().replace("’", "'")
    found = [""]
    for match in TOKEN.finditer(line):
        word = match.group()
        if match.group(1):
            if found[-1] != "":
                found.append("")
        else:
            word = word.strip("'")
            found.append(word if word and (word[0].isalpha()) else None)
    return found


def rude(language):
    words = set(RUDER.get(language, "").split())
    if language in RUDE_LISTS:
        words.update(download(RUDE.format(language), f"rude-{language}.txt").read_text("utf-8").lower().split("\n"))
    return words


def followers(counts, total, blocked, keep, least):
    """The likeliest (word, cost) pairs, best first."""
    best = [(w, c) for w, c in counts if c >= least and w not in blocked]
    best.sort(key=lambda item: (-item[1], item[0]))
    return [(w, min(255, round(-16 * math.log2(c / total)))) for w, c in best[:keep]]


def build(job):
    language, limit, out = job
    words, weights = [], []
    for line in (ASSETS / "dict" / f"{language}.txt").read_text("utf-8").splitlines():
        word, weight = line.split("\t")
        words.append(word)
        weights.append(int(weight))
    n = len(words)
    start, other, base = n, n + 1, n + 2
    ids = {w: i for i, w in enumerate(words)}
    ids[""] = start

    text = array("H")
    for line in sentences(language):
        if CREDITS.search(line):
            continue
        # A clause that starts after a word has no word before its start.
        text.extend([ids.get(t, other) for t in tokens(line)])
    text.append(start)

    ones = collections.Counter(text)
    size = sum(c for w, c in ones.items() if w != start)
    large = size > 5_000_000
    least = 3 if large else 2
    # A line through the logarithms, to turn dictionary weights into probabilities.
    points = [(weights[w], math.log(c / size)) for w, c in ones.items() if w < n and c >= 5]
    mean_x = sum(x for x, _ in points) / len(points)
    mean_y = sum(y for _, y in points) / len(points)
    slope = sum((x - mean_x) * (y - mean_y) for x, y in points) / sum((x - mean_x) ** 2 for x, _ in points)

    blocked = {ids[w] for w in rude(language) if w in ids} | {start, other}
    if language in SINGLE:
        blocked |= {i for i, w in enumerate(words) if len(w) == 1 and w not in SINGLE[language]}

    pairs = collections.Counter(map(lambda a, b: a * base + b, text, itertools.islice(text, 1, None)))
    by_word = collections.defaultdict(list)
    for key, count in pairs.items():
        a, b = divmod(key, base)
        # The start of the next clause is no word, so it says nothing about one.
        if a != other and b != start:
            by_word[a].append((b, count))
    single = {}
    for a, counts in by_word.items():
        found = followers(counts, sum(c for _, c in counts), blocked | {a}, 8, least)
        if found:
            single[a] = found

    frequent = {k for k, c in pairs.items() if c >= (10 if large else 4)}
    del pairs, by_word
    triples = collections.Counter()
    second = itertools.islice(text, 1, None)
    third = itertools.islice(text, 2, None)
    triples.update(
        (a * base + b) * base + c
        for a, b, c in zip(text, second, third)
        if b < start and c != start and a != other and a * base + b in frequent
    )
    del text
    by_context = collections.defaultdict(list)
    for key, count in triples.items():
        context, c = divmod(key, base)
        by_context[context].append((c, count))
    del triples
    double = []
    for context, counts in by_context.items():
        a, b = divmod(context, base)
        total = sum(c for _, c in counts)
        found = followers(counts, total, blocked | {b}, 4, least)
        # Not worth keeping when the last word alone says the same.
        if found and [w for w, _ in found[:3]] != [w for w, _ in single.get(b, [])[:3]]:
            double.append((total, b, a, found))
    double.sort(reverse=True)
    room = limit - 16 - 8 * (n + 2) - 4 - 3 * sum(map(len, single.values()))
    kept = 0
    while kept < len(double) and room >= 6 + 3 * len(double[kept][3]):
        room -= 6 + 3 * len(double[kept][3])
        kept += 1
    double = sorted((b, a, found) for _, b, a, found in double[:kept])

    entries, single_starts = [], []
    for a in range(n + 1):
        single_starts.append(len(entries))
        entries += single.get(a, [])
    single_starts.append(len(entries))
    per_word = collections.Counter(b for b, _, _ in double)
    context_starts = [0]
    for b in range(n + 1):
        context_starts.append(context_starts[-1] + per_word[b])
    double_starts = []
    for _, _, found in double:
        double_starts.append(len(entries))
        entries += found
    double_starts.append(len(entries))

    def pack(kind, values):
        return struct.pack(f">{len(values)}{kind}", *values)

    data = (
        struct.pack(">iiff", n, len(double), slope, mean_y - slope * mean_x)
        + pack("i", single_starts)
        + pack("i", context_starts)
        + pack("i", double_starts)
        + pack("H", [a for _, a, _ in double])
        + pack("H", [w for w, _ in entries])
        + bytes(c for _, c in entries)
    )
    (out / f"{language}.bin").write_bytes(data)
    return f"{language}: {size} words read, {len(single)} words and {len(double)} contexts, {len(data)} bytes"


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--limit", type=int, default=1_600_000)
    parser.add_argument("--out", type=pathlib.Path, default=ASSETS / "next")
    parser.add_argument("languages", nargs="*")
    options = parser.parse_args()
    options.out.mkdir(parents=True, exist_ok=True)
    jobs = [(code, options.limit, options.out) for code in options.languages or make_assets.LANGUAGES]
    # Each large language takes over a gigabyte while it is counted.
    with multiprocessing.Pool(3, maxtasksperchild=1) as pool:
        for line in pool.imap_unordered(build, jobs, chunksize=1):
            print(line)
            sys.stdout.flush()
