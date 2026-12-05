# Coolicons artwork

The PNGs in this directory use [Coolicons Line / Regular by Kryston Schwarze](https://github.com/krystonschwarze/coolicons/tree/f60bc6d693fb50092ee6970d9089f6961047bbec/icons/svg/line/regular) at revision `f60bc6d693fb50092ee6970d9089f6961047bbec`. The [MIT license](LICENSE.txt) applies. The application tints the white glyphs at runtime.

The upstream SVG filename matches the PNG filename apart from its extension, with two local compositions.

- `main-tool.svg` keeps the four corner subpaths of `scan-search.svg` and replaces the magnifier with the scaled `hand.svg` path.
- `save-plus.svg` opens the lower-right outlines of `save.svg` to make room for the plus from `folder-plus-corner.svg`.

The Quit application button uses the upstream [power.svg](https://github.com/krystonschwarze/coolicons/blob/f60bc6d693fb50092ee6970d9089f6961047bbec/icons/svg/line/regular/power.svg) unchanged apart from rasterization and tint.

Linked output sizes use the ordinary diagonal [link.svg](https://github.com/krystonschwarze/coolicons/blob/f60bc6d693fb50092ee6970d9089f6961047bbec/icons/svg/line/regular/link.svg). The aspect-ratio lock keeps its separate horizontal chain.
