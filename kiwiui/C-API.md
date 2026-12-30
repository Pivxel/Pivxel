# KiwiUI C API (ABI 1)

Use **include/kiwiui.h** for C or C++. Other languages can bind the same
17 functions with their standard C interop tools. Check that
`kiwiui_abi_version()` returns 1 before using the interface.

## Build or use the Windows bundle

The Windows x64 bundle includes the DLL, MSVC import library, header, examples
and license. From the KiwiUI source directory, build your own native library
with `cargo build --release -p kiwiui`. From the Pivxel workspace root the
outputs are under `target/release`. On Windows, copy `kiwiui.dll` and
`kiwiui.dll.lib` into the KiwiUI directory to use the commands below.

Run these from the bundle root in an x64 Visual Studio Developer Command Prompt.

```bat
cl /nologo /std:c11 /D_CRT_SECURE_NO_WARNINGS /I include examples\demo.c kiwiui.dll.lib
demo.exe
```

The example simulates mouse input, edits a field, drags a slider, checks
the results and writes a PPM image. Place the DLL beside the executable
when deploying. C++ callers can include the same header.

For C# with .NET 10 or newer, use PowerShell in the bundle directory.

```powershell
$env:PATH = "$PWD;$env:PATH"
dotnet run --file examples/Demo.cs
```

The C# example checks the ABI version, clicks a button and copies the RGBA
buffer into a managed byte array. Only the DLL is needed at runtime.

## Frame loop

1. Create a context with `kiwiui_create(width, height)`. Keep it across frames.
   Set a theme or resize between frames. Keep one context per UI.
2. Call `kiwiui_begin_frame` with the clear color as 0xRRGGBBAA, pointer
   coordinates in framebuffer pixels, and the current mouse and modifier
   flags. Clicks trigger on the transition to pressed. Send release frames too.
3. Call `kiwiui_key` for editing keys, then `kiwiui_type_utf8` for typed
   characters. Use single-line text. The bitmap font has limited glyph coverage.
   Ctrl+C, Ctrl+V and Ctrl+X require a build with `--features clipboard`.
4. Draw panels, labels and controls every frame. Preserve checkbox values,
   slider values and editable text in host memory. Keep IDs stable for sliders
   and text fields. Initialize text buffers to zero before use.
5. Call `kiwiui_end_frame`, then read `kiwiui_pixels`. Upload or copy the
   top-down RGBA8 bytes before the next mutation. Use nearest-neighbor
   scaling when presenting. The host supplies its own event loop and window.
6. Release the context exactly once with `kiwiui_destroy`. Never free a
   borrowed pixel pointer or use a context after destroying it.

The header specifies argument limits, flag values and return codes. Test
for negative errors before checking event flags. Do not pass invalid pointers
or access a context concurrently. A text edit that exceeds the byte capacity
with a multibyte character returns -2 and leaves the caller's buffer intact.
