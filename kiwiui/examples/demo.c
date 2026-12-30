/* Compile with the shipped header and import library. No window required. */
#include "kiwiui.h"
#include <stdio.h>
#include <string.h>

#define CHECK(expr) do { if (!(expr)) { fprintf(stderr, "Failed: %s\n", #expr); return 1; } } while (0)

int main(void) {
    const KiwiRect frame = {4, 4, 216, 120};
    const KiwiRect button = {148, 93, 62, 20};
    const KiwiRect box = {14, 94, 108, 18};
    const KiwiRect slider = {74, 65, 136, 16};
    const KiwiRect input = {14, 35, 196, 20};
    const KiwiRect accent = {14, 15, 7, 7};
    const int32_t mouse[][3] = {
        {20, 43, 1}, {20, 43, 0}, {20, 100, 1}, {20, 100, 0},
        {142, 73, 1}, {173, 73, 1}, {173, 73, 0}, {168, 103, 1},
        {168, 103, 1}, {-1, -1, 0}
    };
    char name[64] = {0};
    uint32_t checked = 0, value = 0;
    int presses = 0;
    CHECK(kiwiui_abi_version() == KIWI_ABI_VERSION);
    KiwiUI *ui = kiwiui_create(224, 128);
    CHECK(ui && kiwiui_set_theme(ui, KIWI_FOREST) == 0);

    for (int i = 0; i < 10; ++i) {
        CHECK(kiwiui_begin_frame(ui, 0x101923ff, mouse[i][0], mouse[i][1], mouse[i][2]) == 0);
        if (i == 0) CHECK(kiwiui_type_utf8(ui, "Player 01") == 0);
        if (i == 1) CHECK(kiwiui_key(ui, KIWI_ENTER) == 0);
        CHECK(kiwiui_panel(ui, frame) == 0);
        CHECK(kiwiui_fill_rect(ui, accent, 0xb8f15aff) == 0);
        CHECK(kiwiui_label(ui, 28, 15, "KIWIUI  /  PLAYER", 0xf6ffdfff) == 0);
        int events = kiwiui_text_input(ui, 0, input, name, sizeof name, "Name");
        CHECK(events >= 0);
        if (i == 1) CHECK(events & KIWI_COMMITTED);
        CHECK(kiwiui_label(ui, 14, 69, "Volume", 0xf6ffdfff) == 0);
        CHECK(kiwiui_slider_u32(ui, 1, slider, &value, 0, 100) >= 0);
        CHECK(kiwiui_checkbox(ui, box, "Sound on", &checked) >= 0);
        int clicked = kiwiui_button(ui, button, "Save", KIWI_ACTIVE);
        CHECK(clicked >= 0);
        presses += clicked;
        CHECK(kiwiui_end_frame(ui) == 0);
    }

    CHECK(presses == 1 && checked == 1 && value == 75 && !strcmp(name, "Player 01"));
    const uint8_t *pixels = kiwiui_pixels(ui);
    CHECK(pixels && pixels[0] == 0x10 && pixels[3] == 255);
    FILE *file = fopen("kiwiui.ppm", "wb");
    CHECK(file);
    fprintf(file, "P6\n224 128\n255\n");
    for (int i = 0; i < 224 * 128; ++i) CHECK(fwrite(pixels + 4*i, 1, 3, file) == 3);
    CHECK(fclose(file) == 0);
    CHECK(kiwiui_resize(ui, 320, 200) == 0);
    kiwiui_destroy(ui);
    puts("KiwiUI passed. Rendered kiwiui.ppm");
    return 0;
}
