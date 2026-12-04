# Pivxel

![Pivxel editor with a frog sprite drawn by Claude over MCP](ExampleAssets/editor.png)

**Pivxel** is an open-source pixel-art studio and game-asset creation desktop application written in Rust (`winit` + `wgpu`, with its own pixel-perfect UI), featuring a built-in **Model Context Protocol (MCP)** server compatible with **Google Antigravity** and **Claude**.

AI assistants can inspect and draw directly on a crisp, true-integer pixel canvas in real time—with **no Anthropic API key required** (requests run through your MCP client's standard connection). **Claude Free tier is supported via MCP**, and a **Pro plan is recommended for multi-pass sprite generation**.

---

## Features

- **True Integer Pixel Canvas**: Crisp nearest-neighbor rendering (`1x1` up to `512x512`), checkerboard transparency backdrop, toggleable `1x1` pixel grid overlay, cursor-centered zoom, and smooth panning.
- **Manual Drawing Tools & Shortcuts**: Pencil (`B`), Eraser (`E`), Eyedropper (`I`), Bucket Fill (`G`), undo/redo history (up to 100 steps), active color hex input, and editable swatch palette.
- **Layers & Multi-Frame Animation**: Synchronized layer stack across frames (create, select, show/hide/toggle visibility, delete) plus a multi-frame timeline with add/duplicate/delete frame, `1–24` FPS playback preview, and Porter-Duff `source-over` alpha compositing.
- **Built-in MCP Server & Live Bridge**: Exposes Streamable HTTP (`POST /mcp`), legacy HTTP+SSE (`GET /sse` + `POST /message`), stdio (`--mcp-stdio`), and a lightweight stdio-to-HTTP bridge (`--mcp-bridge`) so AI clients attach to your open Pivxel GUI window without spawning duplicate windows. Claude can control frames, FPS, undo/redo, inspection, and PNG export directly.
- **Lossless Game-Dev Export**: Export single frames or multi-frame sprite sheets (configurable column count) as lossless `.png` files with `1x`, `2x`, `4x`, or `8x` nearest-neighbor scaling.
- **AI That Can See Its Work**: The `preview` MCP tool returns an image of the canvas with a pixel grid and coordinate rulers, and `lint` flags stray pixels, doubled corners and near-duplicate colors. Shape, mirror, outline, color-ramp and text-map (`draw_map`) tools let an assistant draw whole sprites in a few calls. The frog above was drawn by Claude this way.
- **Reference Images**: Load a PNG as a locked, semi-transparent guide under the canvas; large images shrink to fit and center automatically.
- **Home Tab, Menus & Projects**: File / Edit / Sprite / Layer / Frame / View menus, a Home tab with recent files and folders, and `.pivxel` project save/open (Ctrl+N / O / S / E).
- **New Sprite Dialog & Color Modes**: Size presets, RGBA / Grayscale / Indexed color modes (grayscale converts drawn colors, indexed snaps to the palette) and transparent / white / black / custom backgrounds.
- **HSV Color Wheel**: Hue ring with a saturation/brightness square, synced with the palette, eyedropper and hex input.

---

## Installation & Building from Source

Requires the Rust toolchain (`cargo` / `rustc`).

```bash
git clone https://github.com/Pivxel/Pivxel.git
cd Pivxel

# Build release binary (target/release/pivxel or target/release/pivxel.exe)
cargo build --release

# Or run directly in development mode
cargo run
```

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

---

## Connecting AI Assistants via MCP

No Anthropic API key is needed. Start the Pivxel desktop app first (`pivxel` or `cargo run`) whenever you want live visual preview on the canvas.

### Google Antigravity (`mcp_config.json`)

You can connect Google Antigravity either directly over HTTP/SSE to the running Pivxel GUI or via `--mcp-bridge` over stdio.

#### Option A: Direct HTTP / SSE (`serverUrl`)

Add to your Antigravity `mcp_config.json` while Pivxel is running (default port `3847`):

```json
{
  "mcpServers": {
    "pivxel": {
      "serverUrl": "http://127.0.0.1:3847/mcp"
    }
  }
}
```

If your client uses legacy HTTP+SSE transport instead of Streamable HTTP, point `serverUrl` to `/sse`:

```json
{
  "mcpServers": {
    "pivxel": {
      "serverUrl": "http://127.0.0.1:3847/sse"
    }
  }
}
```

#### Option B: `--mcp-bridge` (Stdio Bridge to Open Pivxel Window)

Use `--mcp-bridge` if you prefer a stdio MCP command that attaches cleanly to your already-open Pivxel window without launching duplicate GUI instances (replace the path with your built `pivxel` / `pivxel.exe` binary):

```json
{
  "mcpServers": {
    "pivxel": {
      "command": "C:/path/to/Pivxel/target/release/pivxel.exe",
      "args": ["--mcp-bridge"]
    }
  }
}
```

*(On macOS/Linux, use `"/path/to/Pivxel/target/release/pivxel"`.)*

---

### Claude Desktop (`claude_desktop_config.json`)

#### Option A: Live GUI Preview with `--mcp-bridge` (Recommended)

Launch the Pivxel desktop window first, then configure `claude_desktop_config.json` to connect via `--mcp-bridge` so every MCP tool call updates your live canvas immediately:

```json
{
  "mcpServers": {
    "pivxel": {
      "command": "C:\\path\\to\\Pivxel\\target\\release\\pivxel.exe",
      "args": ["--mcp-bridge"]
    }
  }
}
```

If you launched Pivxel on a custom port (e.g. `pivxel --mcp-port 4000`), pass `["--mcp-bridge", "--mcp-port", "4000"]` (or `["--mcp-bridge", "--mcp-url", "http://127.0.0.1:4000/mcp"]`).

#### Option B: Standalone Headless Mode (`--mcp-stdio`)

If you want Claude Desktop to spawn an isolated headless Pivxel instance without opening a desktop window:

```json
{
  "mcpServers": {
    "pivxel": {
      "command": "C:\\path\\to\\Pivxel\\target\\release\\pivxel.exe",
      "args": ["--mcp-stdio"]
    }
  }
}
```

> **Note**: Claude Free tier is supported via MCP; a Claude Pro plan is recommended for multi-pass sprite generation and iterative canvas inspection.

---

## MCP Tool Reference

Pivxel exposes 34 MCP tools over JSON-RPC 2.0 (`tools/list` and `tools/call`). Colors accept `"transparent"` or `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` hex strings (with or without `#`).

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
| `export_png` | `path` *(string, required)*, `frame_index`, `scale` *(optional)* | Export a frame as a lossless nearest-neighbor PNG. |
| `export_sprite_sheet` | `path` *(string, required)*, `scale`, `columns` *(optional)* | Export all frames as a lossless sprite-sheet PNG. |
| `save_project` / `load_project` | `path` *(string, required)* | Save or restore an editable JSON project containing layers, frames, palette, and FPS. |
| `get_canvas_state` | `include_pixels`, `frame_index`, `include_layer_pixels` *(optional)* | Returns dimensions, frames, FPS, revision, layers, palette, and composited pixel data. A non-active frame can be inspected without changing selection; optional sparse per-layer pixels are available for debugging and iterative edits. |
| `preview` | `frames` (`active`/`all`), `frame_index`, `scale`, `grid`, `rulers`, `reference` (`auto`/`off`/`under`/`side`), `background`, `layer`, `columns` *(all optional)* | Returns a PNG **image** of the canvas scaled up with a pixel grid (bold every 8 px) and x/y coordinate rulers, so the AI can see its work. Can show all frames side by side and the reference image underneath or next to it. |
| `load_reference` / `set_reference` / `clear_reference` | `path`, `x`, `y`, `opacity` (0..1), `visible` | Locked reference PNG drawn under the canvas in the GUI and in previews; never exported or edited. Loading returns the colors it uses. |
| `import_image` | `path` *(required)*, `x`, `y`, `layer`, `fit_canvas` | Paste a PNG onto a layer to edit it (e.g. make a variant of an existing sprite). |
| `draw_map` | `rows` *(array of strings)*, `legend` *({char: hex})*, `x`, `y` | Paint a block from text, one character per pixel; `.`/space leave pixels untouched. |
| `draw_line` / `draw_rect` / `draw_ellipse` | points or box + `hex`, `filled`, `closed` | Clean 1px lines, polylines, rectangles and symmetric ellipses. |
| `mirror` / `flip_layer` / `shift_layer` | `axis`, `reverse`, `center` / `axis` / `dx`, `dy`, `wrap` | Symmetry, flips and moving layer content. |
| `outline` | `hex`, `outside`, `diagonal` | 1px outline around every shape on the active layer. |
| `replace_color` | `from`, `to`, `all_frames` | Exact color swap (recolors, palette swaps). |
| `color_ramp` | `hex`, `steps`, `hue_shift`, `contrast`, `add_to_palette` | Hue-shifted shading ramp, dark to light. |
| `lint` | `target`, `frame_index`, `check_palette`, `max_issues` | Finds stray pixels, specks, L-shaped double corners, semi-transparent pixels, near-duplicate and off-palette colors, with coordinates. |

---

## Editor Controls & Export

### Tools & Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `B` | **Pencil** tool (continuous integer Bresenham line strokes on drag) |
| `E` | **Eraser** tool (clears pixels to transparent) |
| `I` | **Eyedropper** tool (samples visible composited non-transparent color) |
| `G` | **Bucket Fill** tool (4-connected flood fill) |
| `Ctrl+Z` | **Undo** |
| `Ctrl+Y` / `Ctrl+Shift+Z` | **Redo** |
| `Space` | Toggle animation **Play / Pause** (or hold + drag to pan the canvas) |
| Middle / Right Mouse Drag | **Pan** canvas viewport |
| Mouse Wheel | **Zoom** toward cursor |

### Animation Timeline & Export

- **Timeline Panel**: Add, duplicate, select, or delete frames; toggle Play/Pause; adjust playback speed from `1` to `24` FPS.
- **Export Modal**:
  - **Single Frame PNG**: Exports the active (or selected) composited frame as a lossless PNG.
  - **Sprite Sheet PNG**: Composites all frames into a lossless PNG grid with configurable column count (defaults to a horizontal strip when unset).
  - **Nearest-Neighbor Scaling**: Choose `1x`, `2x`, `4x`, or `8x` integer scaling with zero blurring or anti-aliasing.

---

## License

Licensed under the [MIT License](LICENSE) (`Copyright (c) 2026 Pivxel Contributors`).
