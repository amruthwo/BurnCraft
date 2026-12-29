# Help translate BurnCraft

You don't need to be a programmer. Each language is one text file in this folder, and you can fix one word or do the whole thing.

| I want to… | |
|---|---|
| report a wrong or odd translation | [Fill in the short form](https://github.com/amruthwo/BurnCraft/issues/new?template=translation.yml) |
| correct a few texts myself | [Correct a translation](#correct-a-translation) |
| check a whole language | [Check a draft](#check-a-draft) |
| add a language | [Add a language](#add-a-language) |

| Language | File | State |
|---|---|---|
| Dutch | [nl.json](nl.json) | Draft, needs checking |
| French | [fr.json](fr.json) | Draft, needs checking |
| German | [de.json](de.json) | Draft, needs checking |
| Portuguese (Brazil) | [pt.json](pt.json) | Draft, needs checking |
| Spanish | [es.json](es.json) | Draft, needs checking |

The drafts were written by an AI. They need people who speak the language, and ideally use a laser.

## Correct a translation
In your browser, with a free GitHub account:

1. Open the language's file from the table above and press the pencil (Edit this file). GitHub makes your own copy to work in.
2. Find the text with Ctrl+F. English is on the left and the translation on the right. Change only the right side:
   ```json
   "Save As": "Opslaan als",
   ```
3. Press **Commit changes…**, then **Propose changes**, then **Create pull request**.

GitHub then checks the file, and a red cross usually means one of the rules below was missed. Don't worry about breaking anything: nothing changes in BurnCraft until the request is accepted.

## The rules
- **Keep `{curly brackets}` as they are.** BurnCraft puts a number or name there. You can move them:
  `"{count} shapes outside the bed won't burn": "{count} vormen buiten het bed worden niet gebrand"`
- **Keep `\n`** (a new line) and any space at the start or end.
- **A double quote inside a text needs a backslash:** `\"`. Your language's own quotes, such as `« »` or `„ “`, don't.
- **Every line ends with a comma**, except the last one in the list.
- **Leave out `##` and what follows.** It's a note for you: `"Home##tab"` is the Home tab, while `"Home"` sends the laser to its home position.
- **Not sure? Leave it empty** (`""`) and BurnCraft shows the English. A partly translated file is welcome.

## Good wording
- Use the words laser users in your language really use, and the same word for the same thing everywhere.
- Short texts are usually buttons, so keep them short.
- Keep names as they are: GRBL, Marlin, LightBurn, G-code, Bambu Suite.
- The laser's buttons (Home, Frame, Start, Pause, Resume, Stop…) must each have a different name.

Some words with a special meaning here:

| English | Meaning |
|---|---|
| Bed | The area the laser can reach |
| Burn | Anything the laser does to the material, cutting or engraving |
| Frame | Move around the outside of the job with the laser off, to check where it will go |
| Home | Send the head to the machine's own zero corner |
| Job | Everything that is burned in one go |
| Kerf | The width of material the beam removes |
| Layer | A color with its own speed and power |
| Nest | Fit shapes closely together to save material |
| Pass | One time over the same lines |
| Scrap | Leftover material for trying things out |
| Slats | The strips the material rests on |
| Tab | A short uncut spot that holds a part in place. Also a tab of the window |
| Trace | Turn a picture into outlines |

## Try it in BurnCraft
Do this if you can: some texts only make sense, or turn out too long, on the screen. You need a BurnCraft version that has Settings → Look and feel → Language. Download the file, then start BurnCraft with it:

- **Linux:** `BURNCRAFT_LANG=/path/to/nl.json burncraft`
- **macOS**, in Terminal: type `BURNCRAFT_LANG=/path/to/nl.json `, then the path of the program inside BurnCraft.app (`Contents/MacOS/…`)
- **Windows**, in Command Prompt: `set BURNCRAFT_LANG=C:\path\to\nl.json`, then start `burncraft.exe` from the same window

To see your version of the safety warnings too, set `"reviewed": true` in your own copy.

## Check a draft
A language marked `"reviewed": false` is shown as "(draft)", and its safety warnings stay in English because a wrong one could get someone hurt. To change that, someone fluent needs to:

1. Read every text in the file, and correct what's wrong.
2. Read the safety warnings again, slowly. Search the English side for `beam`, `emergency stop`, `low power`, `scrap`, `frame first`, `not yet tested`, `experimental` and `alarm`.
3. Change the third line to `"reviewed": true`, and say in the pull request that you read all of it.

It's fine to do this in parts, or to share it with someone.

## Add a language
1. Copy [template.json](template.json), which has every English text and empty translations. Name the copy after your [language's two-letter code](https://en.wikipedia.org/wiki/List_of_ISO_639_language_codes), such as `it.json`.
2. Fill in `"language"` with the language's own name, such as `"Italiano"`. Keep `"reviewed": false` until all of it has been checked.
3. Translate as much as you like. Buttons and tabs make the biggest difference.
4. Open a pull request with the file. If you can, add a line for it to `FILES` in `src/lang.rs`; otherwise we'll do that.

**Which languages work?** Most languages written in Latin, Cyrillic or Greek letters, though Vietnamese is missing some. Chinese, Japanese, Korean, Hindi and Thai need another font first, and Arabic and Hebrew also need right-to-left text. Please [open an issue](https://github.com/amruthwo/BurnCraft/issues/new) before starting on one of those.

**The help pages** (F1) are in the same files, after the buttons and messages: each line of a page is one text. Keep `**bold**` and `` `code` `` around the same words, and use the names your translation gives the buttons.

## For programmers
- `cargo test lang` checks the files.
- After changing text in the program, `BURNCRAFT_UPDATE_LANG=1 cargo test lang` adds new texts to every file with empty translations, and drops the ones that are gone.
