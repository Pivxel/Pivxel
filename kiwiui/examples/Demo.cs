// .NET 10+ file-based C# example. Set PATH to include the DLL directory.
using System;
using System.Runtime.InteropServices;

[StructLayout(LayoutKind.Sequential)]
struct KiwiRect {
    public int X, Y, Width, Height;
    public KiwiRect(int x, int y, int w, int h) {
        X = x; Y = y; Width = w; Height = h;
    }
}

public static class Demo {
    const string Lib = "kiwiui";
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    static extern uint kiwiui_abi_version();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    static extern IntPtr kiwiui_create(uint width, uint height);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    static extern void kiwiui_destroy(IntPtr ui);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    static extern int kiwiui_begin_frame(IntPtr ui, uint rgba, int x, int y, uint flags);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    static extern int kiwiui_button(IntPtr ui, KiwiRect bounds,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string label, uint flags);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    static extern int kiwiui_end_frame(IntPtr ui);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    static extern IntPtr kiwiui_pixels(IntPtr ui);

    public static void Main() {
        if (kiwiui_abi_version() != 1) throw new Exception("Unsupported ABI");
        IntPtr ui = kiwiui_create(128, 48);
        if (ui == IntPtr.Zero) throw new Exception("Could not create UI");
        try {
            if (kiwiui_begin_frame(ui, 0x132138ff, 15, 16, 1) != 0)
                throw new Exception("Begin failed");
            int click = kiwiui_button(ui, new KiwiRect(8, 8, 80, 22), "Save", 0);
            if (click != 1 || kiwiui_end_frame(ui) != 0)
                throw new Exception("Expected one click");
            byte[] pixels = new byte[128 * 48 * 4];
            IntPtr src = kiwiui_pixels(ui);
            if (src == IntPtr.Zero) throw new Exception("No rendered image");
            Marshal.Copy(src, pixels, 0, pixels.Length);
            int changed = 0;
            for (int y = 8; y < 30; ++y)
                for (int x = 8; x < 88; ++x) {
                    int i = (y * 128 + x) * 4;
                    if (pixels[i] != 0x13 || pixels[i+1] != 0x21 || pixels[i+2] != 0x38)
                        ++changed;
                }
            if (pixels[0] != 0x13 || pixels[3] != 255 || changed == 0)
                throw new Exception("Unexpected pixels");
            Console.WriteLine("Save clicked. Copied {0} RGBA bytes.", pixels.Length);
        } finally {
            kiwiui_destroy(ui);
        }
    }
}
