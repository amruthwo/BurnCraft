# BurnCraft

<img src="packaging/icons/burncraft-128.png" alt="BurnCraft icon" width="96" align="right">

**Laser / Engraver Software for Everyone - Written in Rust.**

An open-source laser design and control app: a laser workflow with Photoshop-style image tools and Onshape-style
CAD sketching, that opens LightBurn projects. Runs on Linux, Windows, macOS and in the browser.

**🌐 Website: [getburncraft.github.io](https://getburncraft.github.io/)** · [Download](https://github.com/amruthwo/BurnCraft/releases/latest) · [Try it in your browser](https://amruthwo.github.io/BurnCraft/)

![BurnCraft's main window: the tabbed ribbon, the shapes list, a design on the laser bed, and layer settings](docs/screenshot.png)

> [!WARNING]
> **BurnCraft is rough around the edges.** It's a hobby project for tinkerers, and you should expect bugs.
> If you need stable, mature software for your laser, and can afford it, I recommend
> [LightBurn](https://lightburnsoftware.com/). It's excellent.

## About this project

I'm not a software developer. BurnCraft was built mostly by AI (Claude, through
[Craft Anything](https://github.com/storytold/craft-anything)), with me testing it and steering. It's inspired by
the ArtCraft apps (PhotoCraft, WordCraft and others).

I don't plan to spend a lot of time on this project. Bug reports are welcome, but replies and fixes may be slow or
may never come. If BurnCraft is close to what you need, fork it and make it your own. Using
[Craft Anything](https://github.com/storytold/craft-anything) to refine it for your own machine and workflow is a
good way to do that.

## Laser safety

BurnCraft controls real hardware that can start fires and cause permanent eye damage. It is provided **with no
warranty** (see [LICENSE](LICENSE)). Never leave a running laser unattended. Wear the right eye protection for your
laser's wavelength, keep a fire extinguisher nearby, and know where your emergency stop is. Check every new job
with **Preview** and **Frame** at low power before burning it for real.

## Features

* Its own project files (`.burn`: everything kept, pictures stored as real files, a preview picture), and
  LightBurn projects (opens and saves `.lbrn2`, reads older `.lbrn`).
* SVG: import or drop `.svg` files, or paste SVG from a drawing program or browser, keeping sizes, curves,
  transforms and embedded pictures, with each color on its matching layer. Copy puts the selection on the
  clipboard as SVG for other programs; Copy as Picture copies it as an image for documents and chats.
* DXF (lines, polylines with arcs, arcs, circles, ellipses, splines, nested blocks, units and colors) and
  vector PDF (paths, curves, colors and embedded pictures, from the page you choose) import, by Import, drag
  and drop, or pasting files copied in the file manager. Text is left out with a note; DWG isn't supported.
* Export the design or the selection as SVG, DXF, PDF, PNG (choose the DPI) or G-code.
* Tabbed ribbon (Home, Sketch, Modify, Arrange, Image, Laser, View) with large labeled icons, a quick-access
  bar you can drag any tool onto (12 slots + overflow), and a tool options bar.
* CAD-style navigation: scroll to zoom at the cursor, middle- or right-drag to pan, window selection
  left-to-right and crossing selection right-to-left, `S` / `Ctrl+K` command search.
* Every command has a changeable shortcut (CAD preset or LightBurn preset), conflict warnings, import/export.
* Project tabs along the bottom (Onshape-style); copy and paste between tabs; layer settings can be saved as defaults.
* Sketch: line (Shift = 15° angles), pen/curve, 3-point / center / tangent arcs, rectangle (rounded), ellipse,
  polygon (rounded), star, text with installed system fonts (bold, italic, case, spacing, weld), QR / Data Matrix /
  Code 128 / EAN-13 / UPC-A / Code 39 barcodes, trim, fillet (round or conic) and chamfer (equal, two distances,
  distance + angle), measure.
* Point editing: multi-select by click, box or lasso, scroll over a point to grow the selection, smooth/corner,
  line/curve, insert, break, delete (LightBurn keys S C L I M B D).
* Modify: weld, union, subtract, intersect (with a live preview on hover), offset (inward/outward/both,
  round/bevel/sharp, simplify, outer shapes only), grid and circular arrays, align, distribute.
* Nest: pack the selected shapes tightly onto the work area or into any closed shape (an offcut, avoiding its
  holes), with spacing, margin, allowed rotations, optional mirroring and parts in holes, copies or fill-the-sheet,
  and a time limit; previewed with the material used before you apply it.
* Images: brightness/contrast/gamma; threshold, grayscale, Floyd–Steinberg, Jarvis, Stucki, Sierra, Atkinson and
  halftone dithering, and 3D slice depth engraving, all resampled to the burn resolution and shown as they burn;
  masking a picture with a shape; tracing (precise or smooth curves via VTracer) with a live preview,
  magic wand and (magnetic) lasso selections that become outlines.
* Optional AI outlines with the tool of your choice: Claude, any OpenAI-compatible service (OpenAI, Ollama,
  LM Studio…), or any MCP server. Images are only sent to the service you pick, and only when you use the
  feature. Your API key is kept in the system's password store (Windows Credential Manager, macOS Keychain, or
  GNOME Keyring, KWallet or KeePassXC). BurnCraft is also an MCP server: `burncraft --mcp`.
* Lasers: GRBL and other G-code controllers over USB/serial: connect, jog, home, frame, start/pause/stop,
  console, estimated/elapsed/remaining time. Animated job preview with play and speed controls; G-code export.
  K40 lasers with the M2 Nano board over USB (home, frame, start, stop, `.egv` files; not yet tested on every
  board). Galvo lasers with an EZCad2 / JCZ (LMC) board over USB: fiber, UV and CO2 sources, lens correction
  files, red-pointer framing (not yet tested on a real machine). Ruida DSP controllers: save `.rd` files or send,
  frame, pause and stop jobs over the network or USB (not yet tested on a real machine). Marlin and Snapmaker 2.0 over
  USB (also not yet tested on real machines). Bambu Lab R1: experimental G-code files for Bambu Suite, using the
  profile Bambu publishes (not yet tested on a real machine). Z buttons and your own G-code macro buttons.
  Shapes outside the bed are left out.
* When something goes wrong (G-code lasers): a job stops when the laser reports an error, an alarm or a restart,
  with a plain explanation, and can be continued from where it stopped (Start from Here). BurnCraft asks before
  closing during a job and keeps the computer awake. New in 0.2.0 and not yet tested on real lasers.
* Layer modes: line, fill, fill + line, offset fill (rings that follow the shape) and image.
* **Testers wanted:** if you have a Ruida, Marlin, Snapmaker 2.0 or Bambu Lab R1 laser, please
  [tell us how it went](https://github.com/amruthwo/BurnCraft/issues/new?template=hardware_test.yml), good or bad.
  Issues and pull requests are welcome.
* Test & Calibrate: power × speed grids, cut-through ladders, line interval, focus ramp, kerf and fit, picture
  modes, color on metal (MOPA) and fine detail tests, each square with its own settings; a material library to
  save the settings that worked, apply them to layers and share them as a file.
* Text on a path or around a circle (still editable), warps (arch, arc, bulge, wave, rise, fisheye, perspective,
  mesh) with live handles, skew, rotate around a chosen point, bolden / thin, and stencil bridges.
* Generators: finger-joint boxes, living hinges, spur gears and jigsaw puzzles.
* Burn Colony tiles: collectible cards or coins with the ant mark, a serial number, the material and settings,
  and a QR code holding the settings; and the BurnAnt benchmark card.
* Job set-up: Start from (absolute, a user origin or the head's current position, with a 9-point job
  anchor), kerf offset, overscan on fills and images, and tabs on cuts (per layer, or clicked on by hand).
* Variable text from `.csv` / `.txt` rows, serial numbers and the date, moving to the next row after each job.
* Camera overlay: a USB camera (Linux, Windows and macOS; new on the last two), a network camera's snapshot address or a photo, lined up with four points.
  The network camera address you type is the only place BurnCraft fetches pictures from.
* Imports EZCad2 projects (`.ezd`): shapes, text, pictures, hatches, and pens as layers.
* Rotary attachments (roller or chuck, as the Y axis or an A axis; new, not yet tested on real rotaries).
* Update checker: Settings → About shows the version and can download the matching new release (same package
  type and processor), checked against GitHub's checksum. At start BurnCraft asks GitHub for its latest release;
  this can be switched off, and nothing about you is sent.
* Autosave: copies of unsaved projects in the app's own data folder, offered back after a crash (Recover /
  Discard). Your own files are only written when you save.
* Built-in help (translated along with the rest) and a replayable Welcome Tour.

### Languages

English, and first drafts in Dutch, French, German, Portuguese (Brazil) and Spanish (Settings → Look and feel → Language). The drafts were made with AI and nobody who speaks the language has checked them yet, so safety warnings stay in English until someone does. **[Help translate BurnCraft](lang/README.md)**: correct a text or add a language, no programming needed.

## Download

Get the latest version from [Releases](https://github.com/amruthwo/BurnCraft/releases):

| Platform | x86_64 | arm64 | riscv64 | Formats |
|---|---|---|---|---|
| Linux | ✓ | ✓ | ✓ | .deb, .rpm (x86_64, arm64), .flatpak (x86_64), portable .tar.gz (all) |
| Windows | ✓ | ✓ | | .msi (x86_64), setup .exe, portable .zip |
| FreeBSD | ✓ | ✓ | | portable .tar.gz (USB lasers not supported yet) |
| macOS | ✓ | ✓ | | universal .dmg and zipped .app |
| Web / PWA | wasm32 | | | static site (installable; GRBL lasers over Web Serial in Chrome/Edge) |

FreeBSD arm64 is built on an emulated machine, so it's added to each release a few hours after the other files.
FreeBSD riscv64 and AppImages aren't available yet.

**Try it in your browser:** <https://amruthwo.github.io/BurnCraft/>. You can open projects and pictures (or drop
them on the page), and saving or exporting downloads the file. Settings are kept in the browser. In Chrome or Edge
a GRBL laser can be connected over Web Serial (Laser panel → Choose port); it can't use USB lasers (K40, galvo), a
camera or make AI outlines, so use the desktop app for those.

> **Laser control in the browser is experimental.** It's new and little tested. Stay with the laser and keep its
> emergency stop or power switch within reach. If the tab is closed, the browser crashes or the computer sleeps
> mid-job, the laser stops getting commands and may stop with the beam on. For long jobs, use the desktop app.

The installers aren't code-signed. On **Windows**, SmartScreen may warn you: choose *More info → Run anyway*.
On **macOS**, right-click the app and choose *Open* the first time.

## Build from source

```
cargo build --release
```

Every platform is built by `.github/workflows/release.yml` when a `v*` tag is pushed. Locally:
`cargo packager --release` (installers), `cargo generate-rpm` (.rpm),
`flatpak-builder build packaging/flatpak/org.burncraft.BurnCraft.yml` (Flatpak), `trunk build --release web/index.html` (web).

## Command line

```
burncraft [project.lbrn2 | image.png]
burncraft --mcp
burncraft --vectorize picture.png picture.svg
burncraft --screenshot out.png
```

## License

BurnCraft is free software: you can redistribute it and/or modify it under the terms of the GNU General Public
License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any
later version. See [LICENSE](LICENSE).

## Credits

- K40 / M2 Nano support is ported from [K40 Whisperer](https://www.scorchworks.com/K40whisperer/k40whisperer.html)
  by Scorch (GNU GPL v2 or later; its speed-code library is MIT licensed).
- Galvo (JCZ / LMC board) support and the EZCad2 file layout follow the open-source
  [MeerK40t](https://github.com/meerk40t/meerk40t) project (MIT license).
- Their license notices are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
- Contributors: [@0xF1o](https://github.com/0xF1o) (GRBL lasers over Web Serial in the browser),
  [@gammasugarzas](https://github.com/gammasugarzas) (macro buttons) and
  [@3ddruck12](https://github.com/3ddruck12) (the machine origin setting's idea and design). Thank you!
- Reports that shaped BurnCraft: [@adman234](https://github.com/adman234) (what was wrong with Ruida network jobs),
  [@matteo-bottero](https://github.com/matteo-bottero) (Marlin's problems and how Snapmaker 2.0 works),
  [@Toomanyhurdles](https://github.com/Toomanyhurdles) (Ruida's missing Stop, and an outdated dependency) and
  [@fodiator](https://github.com/fodiator) (Z buttons). Thank you!
- SVG files are read with [usvg](https://github.com/linebender/resvg) (MIT / Apache-2.0).
- PDF files are read and written with [lopdf](https://github.com/J-F-Liu/lopdf) (MIT), `.burn` files use
  [zip](https://github.com/zip-rs/zip2) (MIT), and PNG export draws with
  [tiny-skia](https://github.com/linebender/tiny-skia) (BSD-3-Clause).

## Not affiliated

BurnCraft is an independent project. It is not affiliated with, endorsed by or sponsored by LightBurn Software,
ArtCraft, Craft Anything, or their authors. "LightBurn" is a trademark of its owner and is used here only to
describe file compatibility. Other names are used only to say what inspired BurnCraft and how it was made.
