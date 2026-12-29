# Translating BurnCraft

Each language is one file here, such as `nl.json` for Dutch. The English text is on the left, the translation on the right:

```json
"Save As": "Opslaan als",
"{count} shapes outside the bed won't burn": "{count} vormen buiten het bed worden niet gebrand",
```

- Leave a translation empty (`""`) to show the English for now. A partly translated file is welcome.
- Keep everything in `{curly brackets}` exactly as it is: BurnCraft puts a number or a name there. You can move it to where your language needs it.
- Keep spaces at the start or end, and `\n` (a new line).
- Short texts are usually buttons, so keep them short.
- `##` and what follows is a note for you, never shown: `"Home##tab"` is the Home tab, `"Home"` sends the laser to its home position. Leave the note out of your translation.
- Names such as GRBL, Marlin, LightBurn and G-code stay as they are.

## Try your translation
No building needed: start BurnCraft with your file (Linux and macOS):

```
BURNCRAFT_LANG=/path/to/nl.json burncraft
```

## Add a new language
1. Copy `nl.json` to a file named after your language's code (`it.json`, `pl.json`…), set `"language"` to its own name (`"Italiano"`), `"reviewed"` to `false`, and replace the translations.
2. Add a line for it to `FILES` in `src/lang.rs`.
3. Run `cargo test lang`, or open a pull request and GitHub runs it for you.

Most European languages work with BurnCraft's font. Chinese, Japanese and Korean need another font first, and right-to-left languages need more work: please open an issue before starting on one.

## Safety warnings
`"reviewed": false` means no speaker has checked the file yet. Until then BurnCraft keeps warnings about the laser in English, because a wrong one could get someone hurt, and calls the language a draft. Once a fluent speaker has read all of it, the warnings above all, set it to `true`.

## When the program's text changes
`BURNCRAFT_UPDATE_LANG=1 cargo test lang` adds new texts to every file, with empty translations, and drops the ones that are gone.
