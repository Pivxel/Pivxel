#ifndef KIWIUI_H
#define KIWIUI_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

/* KiwiUI ABI 1, C calling convention (cdecl). All objects are caller-owned
   except the opaque context and its borrowed pixels. Never use a destroyed
   handle, call concurrently on one context, or alias mutable arguments.
   Strings must be readable, NUL-terminated UTF-8 (up to 4096 bytes).
   Pass valid aligned writable pointers for in/out values.
   Status: 0 success, -1 bad argument or frame phase, -2 text overflow.
   Check for negative results before testing widget events. */
typedef struct KiwiUI KiwiUI;
typedef struct KiwiRect { int32_t x, y, w, h; } KiwiRect;
enum { KIWI_ABI_VERSION = 1 };
enum { KIWI_PLUM, KIWI_MIDNIGHT, KIWI_SLATE, KIWI_PARCHMENT, KIWI_FOREST };
enum { KIWI_LEFT_DOWN = 1, KIWI_CTRL = 2, KIWI_SHIFT = 4 };
enum { KIWI_ACTIVE = 1, KIWI_DISABLED = 2 };
enum { KIWI_CHANGED = 1, KIWI_COMMITTED = 2, KIWI_FOCUSED = 4 };
enum {
    KIWI_BACKSPACE = 1, KIWI_DELETE, KIWI_LEFT, KIWI_RIGHT, KIWI_HOME,
    KIWI_END, KIWI_ENTER, KIWI_TAB, KIWI_ESCAPE, KIWI_A, KIWI_C, KIWI_X, KIWI_V
};

uint32_t kiwiui_abi_version(void);
/* Dimensions 1..8192, up to 16,777,216 pixels. Invalid size returns NULL. */
KiwiUI *kiwiui_create(uint32_t width, uint32_t height);
void kiwiui_destroy(KiwiUI *ui); /* NULL is allowed. */
int32_t kiwiui_resize(KiwiUI *ui, uint32_t width, uint32_t height);
int32_t kiwiui_set_theme(KiwiUI *ui, uint32_t theme);

/* Begin clears to 0xRRGGBBAA. Supply the current held mouse state each
   frame, in buffer coordinates. Queue input before drawing. End exactly once. */
int32_t kiwiui_begin_frame(KiwiUI *ui, uint32_t rgba, int32_t mouse_x, int32_t mouse_y, uint32_t flags);
int32_t kiwiui_type_utf8(KiwiUI *ui, const char *text);
int32_t kiwiui_key(KiwiUI *ui, uint32_t key);
int32_t kiwiui_end_frame(KiwiUI *ui);
/* Between frames only. Borrowed top-down RGBA8, stride width*4, valid until
   the next mutating call. Never free it. Copy to retain across frames. */
const uint8_t *kiwiui_pixels(const KiwiUI *ui);

/* Draw between begin and end. Positive rectangle sizes up to 32768.
   Coordinates range from -1000000 through 1000000. */
int32_t kiwiui_panel(KiwiUI *ui, KiwiRect rect);
int32_t kiwiui_fill_rect(KiwiUI *ui, KiwiRect rect, uint32_t rgba);
int32_t kiwiui_label(KiwiUI *ui, int32_t x, int32_t y, const char *text, uint32_t rgba);
/* Button and checkbox return 1 on press. Slider returns 1 on change.
   Initialize checked to 0 or 1 and value within [min, max]. */
int32_t kiwiui_button(KiwiUI *ui, KiwiRect rect, const char *label, uint32_t flags);
int32_t kiwiui_checkbox(KiwiUI *ui, KiwiRect rect, const char *label, uint32_t *checked);
/* Give each slider and text input a stable, distinct ID in 0..127. */
int32_t kiwiui_slider_u32(KiwiUI *ui, uint32_t id, KiwiRect rect, uint32_t *value, uint32_t min, uint32_t max);
/* Result flags: CHANGED, COMMITTED (Enter), FOCUSED. Buffer must contain a
   UTF-8 string with NUL and have 1..4097 initialized bytes including space
   for NUL. A multibyte edit exceeding capacity returns -2 without writing. */
int32_t kiwiui_text_input(KiwiUI *ui, uint32_t id, KiwiRect rect, char *buffer, uint32_t capacity, const char *hint);
#ifdef __cplusplus
}
#endif
#endif
