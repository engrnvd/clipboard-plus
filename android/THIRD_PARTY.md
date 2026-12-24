# Third-party data and libraries

- **Word lists** (`app/src/main/assets/dict/`): derived from
  [FrequencyWords](https://github.com/hermitdave/FrequencyWords) by Hermit Dave,
  2018 lists, licensed [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
  They are filtered, trimmed and re-weighted by `tools/make_assets.py`, and are
  shared under the same licence.
- **Emoji list** (`app/src/main/assets/emoji.txt`): derived from
  [Unicode emoji data](https://unicode.org/Public/emoji/), with search words from
  [CLDR annotations](https://github.com/unicode-org/cldr), both under the [Unicode License](https://www.unicode.org/license.txt).
- **QR code reading**: [ZXing](https://github.com/zxing/zxing), Apache License 2.0.
- **Toolbar icons** (`app/src/main/res/drawable/ic_*.xml`):
  [Material Design Icons](https://pictogrammers.com/library/mdi/) by Pictogrammers,
  Apache License 2.0. The typing and keyboard icons are the app's own.
