# Third-party data and libraries

- **Word lists** (`app/src/main/assets/dict/`): derived from
  [FrequencyWords](https://github.com/hermitdave/FrequencyWords) by Hermit Dave,
  2018 lists, licensed [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
  They are filtered, trimmed and re-weighted by `tools/make_assets.py`, and are
  shared under the same licence.
- **Next words** (`app/src/main/assets/next/`): counted by `tools/make_next.py` from
  [OpenSubtitles 2018](https://opus.nlpl.eu/OpenSubtitles-v2018.php) in OPUS
  (P. Lison and J. Tiedemann, 2016), subtitles from [OpenSubtitles.org](https://www.opensubtitles.org/).
  Urdu, Hindi and Bengali add sentences from [Tatoeba](https://tatoeba.org),
  [CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/). Words to leave out come from
  [LDNOOBW](https://github.com/LDNOOBW/List-of-Dirty-Naughty-Obscene-and-Otherwise-Bad-Words), CC BY 4.0.
- **Emoji list** (`app/src/main/assets/emoji.txt`): derived from
  [Unicode emoji data](https://unicode.org/Public/emoji/), with search words from
  [CLDR annotations](https://github.com/unicode-org/cldr), both under the [Unicode License](https://www.unicode.org/license.txt).
- **QR code reading**: [ZXing](https://github.com/zxing/zxing), Apache License 2.0.
- **Toolbar icons** (`app/src/main/res/drawable/ic_*.xml`):
  [Material Design Icons](https://pictogrammers.com/library/mdi/) by Pictogrammers,
  Apache License 2.0. The typing and keyboard icons are the app's own.
