# Pivxel

**Aseprite for Claude.** Pivxel is a pixel-art studio where Claude draws *real*, grid-exact pixel art over MCP, live in a desktop editor you can also draw in yourself.

![Pivxel editor with a frog sprite drawn by Claude over MCP](ExampleAssets/editor.png)

<p align="center">
  <img src="ExampleAssets/animation.gif" alt="Animated frog jumping, drawn and animated by Claude in Pivxel" width="192">
</p>

<sub>The frog was drawn and animated by Claude through Pivxel's MCP tools: 32×40, 12 colors, six frames of squash-and-stretch, exported straight from Pivxel as a GIF.</sub>

<p align="center">
  <img src="ExampleAssets/pix_dance.gif" alt="Pix, a yellow block character with red sneakers, doing a step-and-slide dance loop" width="256">
</p>

<sub>Pix, made with the 0.3.0 tools: 32×24, two layers (character and background), eight frames in four tags (`step_right`, `slide_left`, `step_left`, `slide_right`), with the step poses held longer than the FPS. Claude checked every frame with onion-skin previews before exporting. The project is [`ExampleAssets/pix_dance.pivxel`](ExampleAssets/pix_dance.pivxel).</sub>

<p align="center">
  <img src="ExampleAssets/koala.png" alt="Koala holding a eucalyptus leaf, drawn by Claude in Pivxel" width="128">
  <img src="ExampleAssets/Sloth.png" alt="Sloth hanging from a branch, drawn by Claude in Pivxel" width="128">
  <img src="ExampleAssets/sprite.png" alt="Frog with a lily-pad hat, drawn by Claude in Pivxel" width="128">
</p>

<sub>More sprites Claude drew in Pivxel. The editable `.pivxel` projects are in [`ExampleAssets`](ExampleAssets): open them with File → Open.</sub>

## Real pixel art, not "pixel-art style"

AI image generators paint pictures that only *look* like pixel art. Up close the "pixels" are different sizes, edges are blurred, there are hundreds of near-identical colors, and nothing lines up with a grid, so you can't drop it into a game.

Pivxel gives Claude an actual pixel canvas instead:

- **Exact pixels:** every pixel is placed on an integer grid (1×1 up to 512×512), with no anti-aliasing or smearing.
- **Limited palettes:** sprites use a small, deliberate set of colors, like hand-made game art.
- **Claude can see its work:** `preview` returns the canvas scaled up with a grid and coordinate rulers, so Claude draws, looks, fixes and looks again.
- **Cleanup like an artist:** `lint` finds stray pixels, doubled corners in outlines and near-duplicate colors.
- **Game-ready output:** export lossless PNGs, sprite sheets, animated GIFs or Windows `.cur` cursors at 1×, 2×, 4× or 8×, ready for any engine, a devlog or further editing in other pixel tools.

Pivxel is written in Rust (`winit` + `wgpu`, with [KiwiUI](kiwiui/), the standalone pixel UI crate in this workspace). It uses your existing Claude app over MCP, so no API key is needed.

---

## Motion in Pivxel 1.3

![A small spaceship following a loop made with motion keys](ExampleAssets/motion.gif)

Open [the editable example](ExampleAssets/motion.pvx) and press **Space**, or start with a single sprite on an unlocked, unlinked pixel layer.

1. Open **Frame > Motion**. Choose **From** and **To** using the timeline's frame numbers, or Shift-click a range before opening the dialog.
2. Try **Bounce** with To set to 12 and Y set to -4. Click **Bake motion** and press **Space**. Undo reverses the entire bake.
3. For a custom path, choose **Tween**. Set To to an intermediate frame, enter offsets and click **Set key**. Repeat for each target. Reopen Motion and choose the full range, enter the final pose, then bake. Diamonds mark saved keys on the active layer. **Clear key** removes the marker and leaves pixels intact.

The first frame is the original pose. X and Y are pixel offsets, positive right and down. Rotation is clockwise around the artwork center. Scale and alpha are percentages. Each target's easing uses elapsed time, including frame holds. Choose linear, ease in, ease out, ease in/out, bounce or elastic. A range can extend the timeline by up to 240 frames per edit, subject to a 16 megapixel allocation limit.

**Baking replaces pixels.** Tween, Spin, Float, Bounce and Shake use the first frame's artwork for the active layer. Camera transforms each frame's existing artwork across all layers, including hidden layers, around the canvas center. It supports pan, zoom, rotation, opacity and shake. Pixels outside the canvas are clipped. Camera edits are baked, so undo before adjusting the same move. These operations require unlocked, unlinked pixel layers. Export normally to GIF, PNG sheets or MP4.

**Frame > Load Audio** adds estimated attack markers to the waveform. These follow changes in loudness and can miss soft beats or mark offbeat sounds.

### Smart Recolor

Open **Sprite > Smart Recolor** and click a midtone in the original preview. Pick **Ice**, **Poison**, **Shadow**, **Gold** or type a target hex color. Adjust the hue range in degrees to include nearby colors. The strips illustrate the shade mapping. Use the arrows to inspect another frame without changing the active frame.

**Apply** changes the active layer across every frame in one undo step. Toggle **All layers** to include other pixel layers, including hidden ones. Locked, tilemap and editable text layers are skipped. Alpha, pure black and pure white are preserved. Near-neutral colors form a separate family. Indexed projects gain the new swatches, and grayscale projects need conversion to RGBA first.

**Export 4 variants** writes one PNG sprite sheet and JSON metadata file per preset into a new numbered subfolder. Each uses the original artwork and current source, range and layer choice. Export leaves the project untouched.

### KiwiUI controls

- Press **Ctrl+K** to search enabled built-in commands. Use the arrows and Enter, or click a result. Press **Ctrl+1** through **Ctrl+9** inside search to bind the highlighted command. Repeat to clear it. Outside search the shortcut runs that command.
- Drag the Palette or Layers heading to the opposite column to swap sides.
- **Help > Import Theme** loads a JSON file such as [the Kiwi theme](examples/kiwi-theme.json). Supported hex color overrides are `accent`, `text`, `text_dim`, `selection`, `workspace_bg`, `status_ok`, `status_warn` and `status_err`. **Help > Reset Theme Overrides** restores the base colors.

## Features

- **True Integer Pixel Canvas**: Crisp nearest-neighbor rendering (`1x1` up to `512x512`), checkerboard transparency backdrop, toggleable `1x1` pixel grid overlay, cursor-centered zoom, and smooth panning.
- **Manual Drawing Tools & Shortcuts**: Pencil (`B`), Eraser (`E`), Eyedropper (`I`, or hold `Alt`), Bucket Fill (`G`), Line (`L`), Rectangle (`U`) and Ellipse (`O`) with live preview (`Shift` snaps to 45° / squares / circles, `Ctrl` fills), undo/redo history (up to 100 steps), active color hex input, and editable swatch palette.
- **Live Bitmap Text**: Use the Text tool (`T`) to type directly onto the canvas in a crisp 5×7 pixel font. The primary swatch sets its color; click existing text to edit, drag it to move, choose a compact 3×5 font, and set scale from `0.1×` to `8.0×`. Very small scales lose glyph detail because their strokes are below one canvas pixel. Text stays editable in saved projects, and can be created or edited through the `set_text` MCP tool.
- **Selection & Move**: Marquee select (`M`), Move (`V`) with drag or arrow-key nudges (`Shift` = 8 px), cut / copy / paste / delete (`Ctrl+X / C / V`, `Del`), select all / deselect (`Ctrl+A / D`, `Esc`). Drawing tools stay inside the selection.
- **Layers & Multi-Frame Animation**: Synchronized layer stack across frames (create, select, show/hide/toggle visibility, delete) plus a multi-frame timeline with add/duplicate/delete frame, `1–24` FPS playback preview, and Porter-Duff `source-over` alpha compositing.
- **Animation Tags & Frame Timing**: Name frame ranges (`idle`, `walk`) as tags with forward, reverse or ping-pong playback. Shift+click frames in the timeline and press **Tag**, or click a tag bar to rename or delete it. Frames can hold longer than the FPS, and GIFs and sprite sheets can be exported per tag.
- **Aseprite Import**: Open `.aseprite` / `.ase` files directly (File > Open, `load_project`, or `pivxel-cli`). Layers, frames, frame durations, tags and the palette come across. Layer blend modes come across too (Hue, Saturation, Color, Luminosity and Divide become Normal). Group nesting and tilemap layers are reported as not imported.
- **Piskel Import**: Open `.piskel` files (format 2, what current Piskel saves) directly (File > Open, drag and drop, `load_project`, or `pivxel-cli`). Size, pixels, layers (order, name and opacity), frames and frame rate come across. Reported as changed or not imported: hidden frames (imported as visible, and listed by number), a frame rate that isn't a whole number from 1 to 24 (rounded and limited), repeated, empty, over-long or control-character layer names (cleaned and made unique) and the description. The project name is dropped without a note. Limits: sprites up to 512x512, files up to 32 MB, 1000 layers and 512 MB of pixels across all frames and layers (a frame of one layer counts as at least 1 KB). Older formats are refused: open them in Piskel and save them again. Pivxel never writes `.piskel` files.
- **Onion Skinning, Layer Opacity & Locks**: See the previous (red) and next (blue) frames while animating, set per-layer opacity, and lock layers so stray strokes can't touch them.
- **Built-in MCP Server & Live Bridge**: Exposes Streamable HTTP (`POST /mcp`), legacy HTTP+SSE (`GET /sse` + `POST /message`), stdio (`--mcp-stdio`), and a lightweight stdio-to-HTTP bridge (`--mcp-bridge`) so AI clients attach to your open Pivxel GUI window without spawning duplicate windows. Claude can control frames, FPS, undo/redo, inspection, and PNG export directly.
- **Animated GIF Export**: Looping GIFs of every frame with exact colors (no dithering or smearing for sprites up to 255 colors), transparency, and timing taken from the animation FPS.
- **MP4 Export with Music**: Export the animation as a crisp 60 fps H.264 video with the timeline's audio, at sprite size or as a 1080x1920 Short, 1920x1080 or square video. Loop it 1x-8x or until the song ends, and pick the color behind transparent pixels. Needs [ffmpeg](https://ffmpeg.org) installed (`winget install ffmpeg`, `brew install ffmpeg` or your Linux package manager). Also `pivxel-cli export --mp4` and the `export_video` MCP tool.
- **Cursor Export**: Turn any frame into a real Windows `.cur` mouse cursor with full alpha and a hotspot you choose. Pivxel's own tool cursors were drawn in Pivxel by Claude (`assets/cursors/cursors.pivxel`).
- **Lossless Game-Dev Export**: Export single frames or multi-frame sprite sheets (configurable column count) as lossless `.png` files with `1x`, `2x`, `4x`, or `8x` nearest-neighbor scaling.
- **AI That Can See Its Work**: The `preview` MCP tool returns an image of the canvas with a pixel grid and coordinate rulers, and `lint` flags stray pixels, doubled corners and near-duplicate colors. Shape, mirror, outline, color-ramp and text-map (`draw_map`) tools let an assistant draw whole sprites in a few calls. The frog above was drawn by Claude this way.
- **Reference Images**: Load a PNG as a locked, semi-transparent guide under the canvas; large images shrink to fit and center automatically.
- **Home Tab, Menus & Projects**: File / Edit / Sprite / Layer / Frame / View menus, a Home tab with recent files and folders, and `.pvx` project save/open (Ctrl+N / O / S / E).
- **New Sprite Dialog & Color Modes**: Size presets, RGBA / Grayscale / Indexed color modes (grayscale converts drawn colors, indexed snaps to the palette) and transparent / white / black / custom backgrounds.
- **Turbo 2 Sprite Generation**: File > Generate Sprite with Turbo 2… downloads the 16×16 PivAi model from its GitHub release on first use, then opens generated sprites as editable Pivxel canvases. Generation requires an NVIDIA GPU with CUDA; it never falls back to CPU. On Linux, Pivxel can also download the CUDA 12 and cuDNN 9 runtime files from PyPI after you approve a 1.7 GB download. Set `PIVXEL_TURBO2_MODEL` to use another folder containing `pivai.onnx` and `words.json`. Model and training-data credits are in [`model/turbo2/CREDITS.md`](model/turbo2/CREDITS.md).
- **HSV Color Wheel**: Hue ring with a saturation/brightness square, synced with the palette, eyedropper and hex input.
- **Shading**: A Shade brush (`D`) that steps pixels darker or lighter along the palette, and a `shade` MCP tool that lights whole sprites from a direction with hue-shifted shadows.
- **Preferences** (`Ctrl+,`): UI scale 1x-4x, grid strength, checkerboard colors, colorblind-friendly onion-skin colors, default new-sprite size and FPS, MCP server on/off and port, a one-click Claude Code setup command, and autosave.
- **Tilemaps**: Tilemap layers that share one tileset (Layer > New Tilemap Layer, or Convert to Tilemap to cut an image into deduplicated tiles). Paint tiles with Pencil, Eraser, Line, Rect and Bucket, edit a tile and every copy updates, flip and rotate tiles (`X` / `Y` / `R`), animate tiles, and auto-tile with 16-tile terrains that pick edges and corners for you. Exports a tileset PNG plus a Tiled `.tmj` map for Godot, Unity and MonoGame.
- **Symmetry Drawing**: Turn on `MX` (`H`) and/or `MY` (`J`) in the toolbar and Pencil, Eraser, Shade, Line, Rectangle and Ellipse strokes are mirrored across the canvas center, with a dashed guide showing the axes. It is off on tilemap layers.
- **Rotate & Scale Selections**: The Transform menu rotates 90° / 180°, flips, doubles or halves the selection (or the whole layer when nothing is selected), and Rotate / Scale… takes any angle or exact size. Free rotation is RotSprite-style (Scale2x, nearest-neighbor rotate, shrink), so edges stay crisp and no new colors appear.
- **Palette Import & Export**: Load and save palettes as GIMP / Aseprite `.gpl`, JASC `.pal` or plain `.hex` (what Lospec downloads) from the palette panel or the Sprite menu.
- **Merge, Flatten, Crop & Reverse**: Layer > Merge Down and Flatten keep the look of the layers (opacity baked in, hidden layers left out). Sprite > Crop to Selection and Autocrop trim every frame and layer and keep the reference image, tilemaps and tags in place. Frame > Reverse Frames flips the Shift+clicked range (or every frame), with tags and frame timings following their frames.
- **Replace Color**: Sprite > Replace Color… swaps one color for another (starting from the primary and secondary colors) with a tolerance, on the active layer or all layers, in the active frame or all frames, as one undo step.
- **Magic Wand, Lasso & Shaped Selections**: Selections can be any shape. Ellipse Select (`Shift+M`) selects the ellipse inside a dragged box, Magic Wand (`W`) picks connected pixels of one color, or every pixel of that color; Lasso (`Q`) selects inside a freehand loop. `Shift` adds and `Ctrl` subtracts with any selection tool. Move, cut / copy, delete, the Transform menu and drawing tools all follow the shape, and the `select` MCP tool does the same for Claude.
- **Sprite Sheet Import**: File > Import Sprite Sheet… cuts a PNG into frames by cell size or columns × rows, with offset and padding, a live frame count, and an option to skip empty cells. If an Aseprite or TexturePacker JSON (array or hash, like Pivxel's own sheet export) sits next to the PNG, its frame rects, durations and tags are used instead. Also `pivxel-cli import` and the `import_sprite_sheet` MCP tool.
- **Pixel Art Snapper**: File > Pixel Art Snapper… converts a PNG that only looks like pixel art into a new crisp sprite by area-downsampling it to an exact target grid, extracting a compact palette, and nearest-color remapping the result. Choose the target size and 2–64 color palette limit.
- **Gradient Tool** (`Shift+G`): Drag a line to fill the selection, or the same-color area under the start point when nothing is selected, from the primary to the secondary color. **Dither** (default) mixes only the two colors in an ordered 4×4 Bayer pattern, **Steps** bands through the palette colors between them (or a few blended bands if they aren't both in the palette), **Smooth** blends RGBA. Linear or radial, live preview, `Shift` snaps to 45°, respects layer locks and alpha lock, one undo step. Symmetry doesn't apply to gradients.
- **Layer Blend Modes**: Normal, Multiply, Screen, Overlay, Darken, Lighten, Color Dodge, Color Burn, Hard Light, Soft Light, Difference, Exclusion, Addition and Subtract (W3C formulas). Click the mode button next to the layer opacity slider to cycle (right-click goes back). Used on the canvas, in previews and in every export, and saved in projects.
- **Tiled Mode**: View > Tiled Mode shows the canvas repeated 3x3 (Both), 3x1 (X only) or 1x3 (Y only) to check that textures tile seamlessly. Pencil, Eraser, Shade, Bucket and Eyedropper work on any copy and wrap around the edges. Copies are dimmed (View > Dim Tiled Copies to turn off).
- **2.5D Sprite Stacking**: Treat visible layers as horizontal Z-slices (`View > 2.5D Stack Preview`) with a live rotatable turntable, auto-spin, Z-step thickness, depth shading and RotSprite mode. Export 8–32 angle turntable sprite sheets or spinning GIFs from `File > Export > Stack`, `pivxel-cli export --stack-sheet / --stack-gif`, or the `export_stack` MCP tool, and let Claude inspect 2.5D turnarounds with `preview` (`stack_angle` / `stack_angles`).
- **Wallpaper Presets**: The New Sprite dialog has 1080p, 1200p, 1440p and 4K presets that pick a canvas size and export scale to fill the screen exactly, with every pixel sharp.
- **`.pvx` Projects**: Projects are saved as compact zlib-compressed `.pvx` files. Older `.pivxel` JSON projects still open from `File > Open`, `pivxel-cli` and MCP `load_project`, but are no longer saved or updated; saving one writes a `.pvx`.
- **Timeline Audio Track**: Load `.wav`, `.mp3`, `.ogg`, or `.flac` audio (`Frame > Load Audio...`) with a live pixel waveform drawn across your frames, synced `Space` playback, mute toggle, and `Frame > Fit Frames to Audio`.
- **Live Mini-Preview**: Toggle `View > Mini Preview` for an actual-size `1x–4x` preview window with independent animation playback while painting zoomed in.
- **GUI Outline, Auto-Shade & Remap to Palette**: One-click `Sprite > Outline...`, `Sprite > Auto-Shade...` (3×3 light compass), and `Sprite > Remap to Palette...` (with optional 4×4 Bayer dithering), plus the `remap_palette` MCP tool.
- **Spray Tool** (`Shift+B`): Hold to scatter random dots of the primary color, with an adjustable radius and Light / Medium / Heavy density. It follows the selection, symmetry and alpha lock, and each drag is one undo step.
- **Undo History**: View > Undo History lists your past edits by name. Click any of them to jump back or forward to it.
- **Custom Tool Hotkeys**: Reassign any tool hotkey (`Edit > Tool Hotkeys...`) to any key or `Shift+key`, saved in your preferences.
- **Lua Mods**: Add your own commands to the Mods menu with small Luau scripts that use the same tools as Claude. Each command is one undo step, and mods run sandboxed. See [Making Mods](#making-mods).

---

## Installation & Building from Source

Requires the Rust toolchain (`cargo` / `rustc`). Turbo 2 generation requires an NVIDIA GPU with CUDA; there is no CPU inference path.

```bash
git clone https://github.com/Pivxel/Pivxel.git
cd Pivxel

# On Linux with NVIDIA CUDA, prepare ONNX Runtime's library folders, build, and launch
./gpu.sh

# Build without launching
./gpu.sh --build-only

# Build and launch a debug binary
./gpu.sh --debug
```

`gpu.sh` works around an `ort-sys` 2.0.0-rc.10 directory-layout bug and sets the CUDA provider library path. Turbo 2 will return an error if CUDA cannot initialize.

### Linux: add Pivxel to your app menu

```bash
cargo build --release --workspace
./packaging/linux/install.sh
```

This installs for your user only, without `sudo`, and opens `.pvx` projects with Pivxel when you double-click them. Run `./packaging/linux/install.sh --uninstall` to remove it.

---

## CLI Reference

| Command / Flag | Description |
|---|---|
| `pivxel` | Launches the desktop GUI and starts the built-in MCP HTTP/SSE server on `127.0.0.1:3847`. |
| `--mcp-port <PORT>` | Sets the port for the HTTP/SSE MCP server (GUI mode) or the bridge target port (default: `3847`). |
| `--mcp-stdio` | Runs Pivxel as a headless stdio MCP server (no GUI window). |
| `--mcp-bridge` | Runs a headless stdio-to-HTTP MCP bridge that forwards JSON-RPC calls to an already-running Pivxel GUI window without spawning a duplicate window. |
| `--mcp-url <URL>` | Overrides the full target URL used by `--mcp-bridge` (e.g., `http://127.0.0.1:3847/mcp`). |
| `--no-mcp-http` | Disables the local HTTP/SSE MCP server when launching the GUI. |

When running in GUI mode, Pivxel also exposes `GET /health` on `http://127.0.0.1:<port>/health` returning `{"status":"ok","app":"pivxel","port":<port>}`.

### pivxel-cli

`pivxel-cli` is a separate, window-free exe for build scripts and terminals (`cargo build --release -p pivxel-cli`). Run it with no arguments for the banner and help.

```sh
pivxel-cli new frog.pvx --size 32x32 --frames 6
pivxel-cli info frog.pvx
pivxel-cli run frog.pvx set_tag '{"name":"walk","from":2,"to":5,"direction":"ping_pong"}'
pivxel-cli run frog.pvx measure '{"x":4,"y":18,"w":10,"h":12,"limits":{"width_max":[5,8]}}'
pivxel-cli export frog.pvx --tag walk --sheet out/frog_walk.png --json --gif out/frog_walk.gif --scale 2
pivxel-cli preview frog.pvx --tag walk --onion prev -o check.png
pivxel-cli tools
pivxel-cli import hero_sheet.png hero.pvx --cell 16x16 --padding 1
```

`run` calls any MCP tool by name on the file and saves it if the tool changed it (`--out` to save elsewhere, `--image-out` to keep an image the tool returns).

---

## Connecting Claude

Start the Pivxel window first (`pivxel` or `cargo run`), then connect Claude to it. Every tool call shows up live on your canvas.

### Claude Code

```bash
claude mcp add --scope user pivxel -- C:/path/to/Pivxel/target/release/pivxel.exe --mcp-bridge
```

Restart Claude Code after adding it, and make sure the Pivxel window is open before Claude Code starts.

### Claude Desktop (`claude_desktop_config.json`)

```json
{
  "mcpServers": {
    "pivxel": {
      "command": "C:\path\to\Pivxel\target\release\pivxel.exe",
      "args": ["--mcp-bridge"]
    }
  }
}
```

*(On macOS/Linux, use `/path/to/Pivxel/target/release/pivxel`.)*

If you launched Pivxel on a custom port (e.g. `pivxel --mcp-port 4000`), pass `["--mcp-bridge", "--mcp-port", "4000"]` (or `["--mcp-bridge", "--mcp-url", "http://127.0.0.1:4000/mcp"]`).

To run Pivxel headless with no window (Claude still draws and previews, you just don't watch live), use `"args": ["--mcp-stdio"]` instead.

### Other MCP clients

MCP is an open standard, so other MCP-compatible apps can connect too, either with the same `--mcp-bridge` command or directly over HTTP while Pivxel is running:

```json
{
  "mcpServers": {
    "pivxel": { "serverUrl": "http://127.0.0.1:3847/mcp" }
  }
}
```

Use `/sse` instead of `/mcp` for clients that only support the older HTTP+SSE transport. Pivxel is built and tested with Claude in mind, and `preview` only helps models that can look at images.

---

## MCP Tool Reference

Pivxel exposes 87 MCP tools over JSON-RPC 2.0 (`tools/list` and `tools/call`). Colors accept `"transparent"` or `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` hex strings (with or without `#`).

| Tool | Parameters | Description |
|---|---|---|
| `create_canvas` | `width` *(integer, `1..=512`, required)*, `height` *(integer, `1..=512`, required)*, `bg_color` *(string, optional, default `"transparent"`)*, `preserve_existing` *(boolean, optional, default `false`)* | Initializes a new integer pixel canvas or resizes the existing canvas (`preserve_existing: true`) while preserving overlapping top-left pixels across all frames and layers. |
| `set_pixels` | `pixels` *(array of `{ x: integer, y: integer, hex: string }`, required)* | Validates all hex colors upfront and draws crisp pixels on the active frame's active layer in a single undoable step. Out-of-bounds coordinates are clipped and reported. |
| `fill_rect` | `x` *(integer, required)*, `y` *(integer, required)*, `w` *(integer `>= 0`, required)*, `h` *(integer `>= 0`, required)*, `hex` *(string, required)* | Fills the clamped integer rectangle `[x, x + w) x [y, y + h)` on the active layer with `hex`. |
| `flood_fill` | `x` *(integer, required)*, `y` *(integer, required)*, `hex` *(string, required)* | Performs a 4-connected iterative flood fill starting at `(x, y)` on the active layer. Returns an error if `(x, y)` is out of bounds. |
| `set_palette` | `colors` *(non-empty array of hex color strings, required)* | Replaces the document color palette with the given cohesive set of colors. |
| `manage_layer` | `action` *(string, required)*, `name` *(string, required)* | Manages layers consistently across all frames. Supported `action` values: `create` / `add`, `select` / `switch` / `activate`, `toggle_visibility` / `toggle`, `show`, `hide`, `delete` / `remove`. |
| `add_frame` / `duplicate_frame` / `delete_frame` | none | Add, duplicate, or delete animation frames. |
| `select_frame` | `index` *(integer, required)* | Select a zero-based animation frame. |
| `set_fps` | `fps` *(integer, 1..24, required)* | Set animation playback speed. |
| `undo` / `redo` | none | Navigate the document edit history. |
| `list_history` / `jump_history` | `step` *(jump_history, required)* | List the undo steps with a label each, or jump straight to one (`0` = before the oldest step kept). |
| `export_png` | `path` *(string, required)*, `frame_index`, `scale` *(optional)* | Export a frame as a lossless nearest-neighbor PNG. |
| `export_sprite_sheet` | `path` *(string, required)*, `scale`, `columns`, `tag`, `json` *(optional)* | Export all frames, or one tag's, as a lossless sprite-sheet PNG. `json: true` also writes `<name>.json` (frame rects, durations, tags) in Aseprite's array format, which most engine importers read. |
| `save_project` / `load_project` | `path` *(string, required)* | Save (`.pvx`) or restore (`.pvx`, or legacy `.pivxel`) an editable project containing layers, frames, palette, and FPS. |
| `get_canvas_state` | `include_pixels`, `frame_index`, `include_layer_pixels` *(optional)* | Returns dimensions, frames, FPS, revision, layers (including opacity and blend mode), palette, and composited pixel data. A non-active frame can be inspected without changing selection; optional sparse per-layer pixels are available for debugging and iterative edits. |
| `preview` | `frames` (`active`/`all`), `frame_index`, `scale`, `grid`, `rulers`, `reference` (`auto`/`off`/`under`/`side`), `background`, `layer`, `columns`, `tag`, `onion` (`off`/`prev`/`next`/`both`), `tiled` (`off`/`both`/`x`/`y`) *(all optional)* | Returns a PNG **image** of the canvas scaled up with a pixel grid (bold every 8 px) and x/y coordinate rulers, so the AI can see its work. Can show all frames (or one tag's) side by side, ghost the previous frame (red) and next frame (blue) under each one to check motion, and show the reference image underneath or next to it. |
| `load_reference` / `set_reference` / `clear_reference` | `path`, `x`, `y`, `opacity` (0..1), `visible` | Locked reference PNG drawn under the canvas in the GUI and in previews; never exported or edited. Loading returns the colors it uses. |
| `import_image` | `path` *(required)*, `x`, `y`, `layer`, `fit_canvas` | Paste a PNG onto a layer to edit it (e.g. make a variant of an existing sprite). |
| `draw_map` | `rows` *(array of strings)*, `legend` *({char: hex})*, `x`, `y` | Paint a block from text, one character per pixel; `.`/space leave pixels untouched. |
| `set_text` | `text`, `layer`, `x`, `y`, `color`, `font` (`standard`/`compact`), `scale` *(0.1..8.0)* | Create or update editable bitmap text on the active frame. A missing named layer is created; otherwise omitted style and position fields keep their current values. |
| `draw_line` / `draw_rect` / `draw_ellipse` | points or box + `hex`, `filled`, `closed` | Clean 1px lines, polylines, rectangles and symmetric ellipses. |
| `spray` | `points` *([[x, y], ...], required)*, `hex` *(required)*, `radius` *(1..64, default 4)*, `density` *(1..3, default 2)*, `seed` | Scatter random dots around a point or along a path. The same seed gives the same pattern. |
| `mirror` / `flip_layer` / `shift_layer` | `axis`, `reverse`, `center` / `axis` / `dx`, `dy`, `wrap` | Symmetry, flips and moving layer content. |
| `outline` | `hex`, `outside`, `diagonal` | 1px outline around every shape on the active layer. |
| `smart_recolor` | `from`, `to`, optional `hue_range` (0–180 degrees, default 30), `all_layers` | Recolor the source shade family across all frames. |
| `replace_color` | `from`, `to`, `all_frames`, `all_layers`, `tolerance` *(0..255)* | Color swap (recolors, palette swaps), exact or within a tolerance. |
| `color_ramp` | `hex`, `steps`, `hue_shift`, `contrast`, `add_to_palette` | Hue-shifted shading ramp, dark to light. |
| `shade` | `light` (`top-left`, `top`, ... `bottom-right`), `width` (1..8), `highlight`, `only`, `skip`, `add_to_palette` | Shades flat color areas from a light direction: a hue-shifted darker band on the far side and an optional highlight on the lit edge. Reuses close palette colors; skips very dark outline colors. One undo step. |
| `export_gif` | `path` *(required)*, `scale` *(1..8)*, `tag` | Looping animated GIF of all frames or one tag (in its direction) with exact colors (up to 255) and 1-bit transparency; each frame keeps its own duration, else 1/FPS. |
| `export_video` | `path` *(required)*, `shape` (`sprite`/`vertical`/`wide`/`square`), `scale` *(1..64)*, `tag`, `audio`, `loops`, `until_song_ends`, `background` | H.264 MP4 of all frames or one tag, with optional music. Needs ffmpeg. |
| `set_tag` / `delete_tag` | `name`, `from`, `to`, `direction` (`forward`/`reverse`/`ping_pong`) | Name a frame range as one animation (`idle` = 0–3, `walk` = 4–9). Tags grow and move as frames are added or deleted, and are listed in `get_canvas_state`. |
| `set_keyframe` | `frame_index`, `x`, `y`, `angle`, `scale`, `opacity`, `easing`, `clear` | Store or clear an active-layer target. MCP frame numbers start at zero. |
| `tween_frames` | `from`, `to`, optional target fields | Bake through saved keys. Easing values are linear, ease_in, ease_out, ease_in_out, bounce and elastic. |
| `set_camera` | `from`, `to`, optional target fields and `shake` | Transform all pixel layers in place. |
| `apply_animation` | `from`, `to`, `preset` | Bake float, bounce, spin or shake. Optional y, easing or shake controls depend on preset. |
| `detect_beats` | `path` | Return estimated audio attacks in seconds. |
| `set_frame_duration` | `duration_ms` *(required, 0 = use FPS)*, `frame_index` or `tag` | Hold a frame longer or shorter than the FPS (an anticipation pose, a hit flash). Used by playback, GIFs and sprite-sheet JSON. |
| `export_cur` | `path` *(required)*, `hotspot_x`, `hotspot_y`, `scale` *(1..8, default 2)*, `frame_index` | Windows `.cur` cursor (32-bit with alpha) from one frame; the hotspot is the pixel that clicks, and the scaled size must fit 256×256. |
| `lint` | `target`, `frame_index`, `check_palette`, `max_issues` | Finds stray pixels, specks, L-shaped double corners, semi-transparent pixels, near-duplicate and off-palette colors, with coordinates. |
| `measure` | `x`, `y`, `w`, `h`, `colors`, `layer`, `frame_index`, `angle`, `origin`, `from`, `to`, `slice`, `runs_at`, `run_colors`, `line_colors`, `reference`, `limits` *(all optional)* | Read-only. Length, widths and tilt of one piece of a drawing (an arm, a hand), the runs across it at `runs_at` (fingers), and how much it looks like a `reference` piece, also mirrored or from another file, up to 256 px a side: `contour` (0 to 100), inner `lines` (-100 to 100) and `shift` (how far, in px, the piece sits from the reference at the best fit, [across, along] its own axes). `from`, `to` and `runs_at` need `angle`; `origin` goes with both pieces or neither. `pixels` and `bounds` are of the whole piece, without `from` and `to`. `tilt` is null when the stretch is too short, and misleading when `angle` is more than about 45 degrees off. With `limits` it answers `ok` and lists the `problems`. Results don't change when a piece moves on the canvas. |
| `transform` | `op` *(rotate_cw, rotate_ccw, rotate_180, flip_x, flip_y, rotate, scale)*, `angle`, `width`, `height`, `x`, `y`, `w`, `h` | Rotate, flip or scale the selection (or the whole active layer) as one undo step. `rotate` takes any angle with RotSprite-style crisp edges; `scale` is nearest-neighbor to an exact size. x, y, w, h select the region first. |
| `load_palette` | `path` *(required)* | Replace the palette from a `.gpl`, JASC `.pal` or `.hex` file. |
| `save_palette` | `path` *(required)*, `format` *(gpl, pal, hex; default from extension)* | Write the palette to a file. |
| `merge_down` / `flatten` | `layer` *(merge_down, optional)* | Merge the active layer into the one below, or all visible layers into one, in every frame. Opacity is baked in and hidden layers add nothing. Tilemap layers can't be merged down; flatten turns them into pixels. |
| `crop` / `autocrop` | `x`, `y`, `w`, `h` *(crop, optional: default is the selection)* | Crop every frame and layer to a rectangle, or trim the transparent border shared by all frames and layers. The reference image moves along; with tilemap layers the crop starts on the tile grid. |
| `reverse_frames` | `from`, `to` or `tag` *(optional: default all frames)* | Reverse a run of frames. Durations stay with their frames; tags inside the range are mirrored. |
| `select` | `mode` *(rect, ellipse, magic_wand, by_color, polygon, all, none)*, `op` *(replace, add, subtract)*, `x`, `y`, `w`, `h`, `contiguous`, `color`, `points` | Set the selection: a rectangle, an ellipse, a magic-wand pick (connected or all pixels of a color), a color, or a polygon (`points` as `[[x, y], ...]`; pixels whose centers are inside). Returns bounds and pixel count. |
| `import_sprite_sheet` | `path` *(required)*, `frame_width`, `frame_height` or `columns`, `rows`, `offset_x`, `offset_y`, `padding_x`, `padding_y`, `json` *(auto, none or a path)*, `skip_empty` *(default true)* | Replace the sprite with frames cut from a sheet PNG, as one undo step. Uses the frame rects, durations and tags of an Aseprite / TexturePacker JSON beside the PNG when there is one. |
| `gradient_fill` | `x0`, `y0`, `x1`, `y1` *(required)*, `colors` *([from, to])*, `mode` *(dither, palette_steps, smooth)*, `shape` *(linear, radial)*, `x`, `y`, `w`, `h`, `region` *(contiguous, layer)*, `alpha_lock` | Gradient over a rect, the whole layer, or the same-color area under `(x0, y0)`. `dither` (default) adds no new colors. One undo step. |
| `set_layer_blend` | `mode` *(required: normal, multiply, screen, overlay, darken, lighten, color_dodge, color_burn, hard_light, soft_light, difference, exclusion, addition, subtract)*, `name` *(default: active layer)* | Set a layer's blend mode on all frames (one undo step). `get_canvas_state` lists each layer's `blend_mode`. |
| `set_layer_opacity` | `opacity` *(required, 0..1)*, `name` *(default: active layer)* | Set a layer's opacity across every frame in one undo step. `get_canvas_state` reports opacity as a normalized value. |
| `set_tiled_mode` | `mode` *(required: off, both, x, y)*, `dim_copies` | Turn the editor's tiled view on or off. To check seams yourself, call `preview` with `tiled` (`both`/`x`/`y`), which repeats each frame 3x3, 3x1 or 1x3. |

---

## Editor Controls & Export

### Tools & Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `B` | **Pencil** tool (continuous integer Bresenham line strokes on drag) |
| `E` | **Eraser** tool (clears pixels to transparent) |
| `I` | **Eyedropper** tool (samples visible composited non-transparent color) |
| `G` | **Bucket Fill** tool (4-connected flood fill) |
| `D` | **Shade** brush (steps each pixel one shade darker along the palette, `Shift` lightens) |
| `T` | **Text** tool: click the canvas and type; click existing text to edit, drag to move, `Enter` adds a line, `Esc` finishes editing |
| `X` / `Y` / `R` | On a tilemap layer: flip the brush tile horizontally / vertically, rotate it 90° |
| `Shift+G` | **Gradient** tool (drag from start to end; Dither / Steps / Smooth, linear or radial in the toolbar) |
| `Ctrl+,` | **Preferences** |
| `Ctrl+Z` | **Undo** |
| `Ctrl+Y` / `Ctrl+Shift+Z` | **Redo** |
| `Space` | Toggle animation **Play / Pause** (or hold + drag to pan the canvas) |
| Middle / Right Mouse Drag | **Pan** canvas viewport |
| Mouse Wheel | **Zoom** toward cursor |
| `W` | **Magic Wand**: select the clicked color (connected pixels; toggle **All** in the toolbar to select every pixel of that color) |
| `Shift+M` | **Ellipse Select**: drag a box to select the ellipse inside it (press `Shift` while dragging for a circle) |
| `Shift+B` | **Spray**: hold to scatter dots; `[` / `]` change the radius |
| `Q` | **Lasso**: drag a freehand loop to select the pixels inside it |
| `Shift` / `Ctrl` + select | With Select, Ellipse Select, Magic Wand or Lasso: add to / subtract from the current selection |

### Animation Timeline & Export

- **Timeline Panel**: Add, duplicate, select, or delete frames; toggle Play/Pause; adjust playback speed from `1` to `24` FPS.
- **Export Modal**:
  - **Single Frame PNG**: Exports the active (or selected) composited frame as a lossless PNG.
  - **Sprite Sheet PNG**: Composites all frames into a lossless PNG grid with configurable column count (defaults to a horizontal strip when unset).
  - **Nearest-Neighbor Scaling**: Choose `1x`, `2x`, `4x`, or `8x` integer scaling with zero blurring or anti-aliasing.

---

## Making Mods

Mods add commands to Pivxel's **Mods** menu with a small [Luau](https://luau.org) script (Luau is the Lua dialect Roblox uses). A mod can do anything Claude can do in Pivxel, because scripts call the same tools listed in the [MCP Tool Reference](#mcp-tool-reference).

### Installing a mod

1. **Mods > Open Mods Folder** (on Windows this is `%APPDATA%\Pivxel\mods`).
2. Put the mod's folder in there, e.g. `mods\outline-every-frame\`.
3. **Mods > Reload Mods**. Its commands appear in the Mods menu, grouped under the mod's name.

Each command is **one undo step**: `Ctrl+Z` undoes everything it did. If a command fails partway, its changes are rolled back and the error shows in the status bar.

Try the examples in [`examples/mods`](examples/mods): *Outline Every Frame*, *Face the Other Way* and *Palette Tools*.

### Writing a mod

A mod is a folder with two files:

```
my-mod/
  mod.json   (optional: name, author, version, description)
  main.lua   (the script)
```

```json
{ "name": "Outline Every Frame", "author": "you", "version": "1.0.0", "description": "Outlines all frames." }
```

`main.lua` runs once when mods load. It registers commands; the function you pass runs each time someone clicks the command:

```lua
pivxel.add_menu_command("Outline every frame", function()
  local state = pivxel.run_tool("get_canvas_state", { include_pixels = false })
  for frame = 0, state.frame_count - 1 do       -- frames are numbered from 0
    pivxel.run_tool("select_frame", { index = frame })
    pivxel.run_tool("outline", { hex = "#2B2D42" })
  end
  pivxel.show_status("Outlined " .. state.frame_count .. " frames")
end, { shortcut = "Ctrl+Shift+L", tooltip = "Outline the active layer in every frame" })
```

### The API

| Function | What it does |
|---|---|
| `pivxel.add_menu_command(label, fn, options?)` | Adds a command to the Mods menu. Only works while `main.lua` loads. `options` can hold `shortcut` (e.g. `"Ctrl+Shift+L"` or `"Alt+7"`) and `tooltip`. |
| `pivxel.run_tool(name, args?)` | Runs one of Pivxel's [MCP tools](#mcp-tool-reference) with a table of arguments and returns its reply: a table when the tool replies with JSON (like `get_canvas_state`), otherwise text. A tool error stops the command with that message. |
| `pivxel.show_status(text)` | Shows a message in the status bar when the command finishes. `print(...)` does the same. |

**Shortcuts** must use `Ctrl` or `Alt` (so mods can't take over single-key tool shortcuts like `B` or `W`). Pivxel's own `Ctrl` shortcuts (`N O S E Z Y A C D X V 0`) are never given to mods, and the first mod to ask for a shortcut gets it; either way the command still works from the menu, and the status bar says why it has no shortcut.

### What mods can't do

Mods run in a sandbox, so a mod you download can't harm your computer:

- No file, program or network access (`io`, `os.execute`, `require` and friends are gone). Mods change the open sprite only through `run_tool`, and the user can undo it.
- Globals and the `pivxel` table are read-only.
- A command that runs longer than 10 seconds (2 seconds while loading) is stopped, and each mod is limited to 64 MB of memory.

Share your mods in the [Mods discussions](https://github.com/Pivxel/Pivxel/discussions).

---

## License

Licensed under the [MIT License](LICENSE) (`Copyright (c) 2026 Pivxel Contributors`).
