<img src="assets/kiwiui.png" width="128" alt="KiwiUI pixel kiwi slice">

# KiwiUI

KiwiUI is the immediate-mode Rust UI toolkit behind [Pivxel](https://github.com/Pivxel/Pivxel).
Draw buttons, sliders, text inputs and bitmap labels directly into an RGBA8
pixel buffer. The default build has no dependencies and needs no window or GPU.

## Draw a button

```rust
use kiwiui::{InputState, PixelBuffer, Rect, RgbaColor, SkinAtlas, UiState};

let mut state = UiState::default();
let skin = SkinAtlas::new();
let mut buffer = PixelBuffer::new(128, 48);
let mut input = InputState::default();

// Repeat this block each frame, supplying events from your host.
input.begin_frame();
input.mouse_x = 20;
input.mouse_y = 16;
input.left_pressed = true;
buffer.clear(RgbaColor::BLACK);
let mut ui = state.frame(&mut buffer, &skin, &input);
let clicked = ui.button(Rect::new(8, 8, 80, 22), "Save", None, false, true, None);
assert!(clicked);
assert!(buffer.pixels.chunks_exact(4).any(|p| p != [0, 0, 0, 255]));
input.end_frame();
```

Keep the state, skin and buffer across frames. Supply mouse coordinates in
buffer pixels. Present the buffer with nearest-neighbor scaling for crisp edges.
Buttons report a click on the press frame.

## C, C++ and C#

Build the shared library with `cargo build --release -p kiwiui`.
The [C API guide](C-API.md) covers the [header](include/kiwiui.h),
[C example](examples/demo.c) and [C# example](examples/Demo.cs).
ABI 1 exposes CPU rendering, widget input, five themes and RGBA8 readback.
The host owns the window and event loop.

## Optional features

- **renderer** provides a wgpu 24 blitter for winit 0.30 windows and offscreen rendering.
- **clipboard** enables system copy, cut and paste in text inputs via arboard.
- **serde** adds serialization for RgbaColor and ThemeKind.

For local development, use a path dependency pointing to the kiwiui directory.
Run `cargo test -p kiwiui` from the workspace to test the core and this example.

Licensed under MIT.
