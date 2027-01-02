# Bundled font

`JetBrainsMonoNerdFontMono-Regular.ttf`: JetBrains Mono (SIL Open Font License 1.1, https://openfontlicense.org)
with the Nerd Fonts glyph set (patcher MIT). The Mono variant keeps every icon exactly one cell wide.
Flint loads it at start, so the terminal looks the same on every Mac without installing fonts.

`JetBrainsMono-Bold.ttf`, `-Italic.ttf`, `-BoldItalic.ttf`: JetBrains Mono 2.304 as released
(https://github.com/JetBrains/JetBrainsMono/releases/tag/v2.304, same licence), without the Nerd icons: those come from the
regular file in every style, so the three add 0.8 MB and not 7. Letters are 600 units wide in all four.
