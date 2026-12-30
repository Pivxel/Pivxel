//! C ABI. Safety contract and return codes are in include/kiwiui.h.
//! No Rust layouts or allocator-owned strings cross the boundary.
use crate::{
    InputState, KiwiUI, PixelBuffer, Rect, RgbaColor, SimpleKey, SkinAtlas, ThemeKind, UiState,
};
use std::{
    ffi::{c_char, CStr},
    panic::{catch_unwind, AssertUnwindSafe},
    ptr,
};

pub(crate) struct Context {
    state: UiState,
    buf: PixelBuffer,
    input: InputState,
    skin: SkinAtlas,
    drawing: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Bounds {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

type ResultCode = Result<i32, ()>;
const MAX_TEXT: usize = 4096;
fn size_ok(w: u32, h: u32) -> bool {
    (1..=8192).contains(&w) && (1..=8192).contains(&h) && w * h <= 16_777_216
}
fn color(v: u32) -> RgbaColor {
    let [r, g, b, a] = v.to_be_bytes();
    RgbaColor::new(r, g, b, a)
}
fn point(x: i32, y: i32) -> bool {
    x.unsigned_abs() <= 1_000_000 && y.unsigned_abs() <= 1_000_000
}
impl Bounds {
    fn rect(self) -> Result<Rect, ()> {
        if !point(self.x, self.y)
            || !(1..=32768).contains(&self.w)
            || !(1..=32768).contains(&self.h)
        {
            return Err(());
        }
        Ok(Rect::new(self.x, self.y, self.w, self.h))
    }
}
// A finite set of stable widget IDs avoids leaking or retaining foreign strings.
const IDS: [&str; 128] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
    "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32",
    "33", "34", "35", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46", "47", "48",
    "49", "50", "51", "52", "53", "54", "55", "56", "57", "58", "59", "60", "61", "62", "63", "64",
    "65", "66", "67", "68", "69", "70", "71", "72", "73", "74", "75", "76", "77", "78", "79", "80",
    "81", "82", "83", "84", "85", "86", "87", "88", "89", "90", "91", "92", "93", "94", "95", "96",
    "97", "98", "99", "100", "101", "102", "103", "104", "105", "106", "107", "108", "109", "110",
    "111", "112", "113", "114", "115", "116", "117", "118", "119", "120", "121", "122", "123",
    "124", "125", "126", "127",
];
fn widget_id(id: u32) -> Result<&'static str, ()> {
    IDS.get(id as usize).copied().ok_or(())
}

impl Context {
    fn ui(&mut self) -> KiwiUI<'_> {
        self.state.frame(&mut self.buf, &self.skin, &self.input)
    }
}

// SAFETY: the caller must supply a live, exclusive handle or null. A panic
// never unwinds through C. Reject commands outside their valid frame phase.
unsafe fn call(p: *mut Context, drawing: bool, f: impl FnOnce(&mut Context) -> ResultCode) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let c = unsafe { p.as_mut() }.ok_or(())?;
        if c.drawing != drawing {
            return Err(());
        }
        f(c)
    }))
    .ok()
    .and_then(Result::ok)
    .unwrap_or(-1)
}
// SAFETY: non-null strings must be readable through the first NUL.
unsafe fn string<'a>(p: *const c_char) -> Result<&'a str, ()> {
    if p.is_null() {
        return Err(());
    }
    let s = unsafe { CStr::from_ptr(p) }.to_str().map_err(|_| ())?;
    if s.len() > MAX_TEXT {
        return Err(());
    }
    Ok(s)
}

#[no_mangle]
pub extern "C" fn kiwiui_abi_version() -> u32 {
    1
}

#[no_mangle]
pub extern "C" fn kiwiui_create(w: u32, h: u32) -> *mut Context {
    if !size_ok(w, h) {
        return ptr::null_mut();
    }
    catch_unwind(|| {
        Box::into_raw(Box::new(Context {
            state: UiState::default(),
            buf: PixelBuffer::new(w, h),
            skin: SkinAtlas::new(),
            input: InputState::default(),
            drawing: false,
        }))
    })
    .unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn kiwiui_destroy(p: *mut Context) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) })
    }
}

#[no_mangle]
pub unsafe extern "C" fn kiwiui_resize(p: *mut Context, w: u32, h: u32) -> i32 {
    unsafe {
        call(p, false, |c| {
            if !size_ok(w, h) {
                return Err(());
            }
            c.buf.resize(w, h);
            Ok(0)
        })
    }
}
#[no_mangle]
pub unsafe extern "C" fn kiwiui_set_theme(p: *mut Context, theme: u32) -> i32 {
    unsafe {
        call(p, false, |c| {
            c.skin
                .set_theme(*ThemeKind::ALL.get(theme as usize).ok_or(())?);
            Ok(0)
        })
    }
}

#[no_mangle]
pub unsafe extern "C" fn kiwiui_begin_frame(
    p: *mut Context,
    rgba: u32,
    x: i32,
    y: i32,
    flags: u32,
) -> i32 {
    unsafe {
        call(p, false, |c| {
            if !point(x, y) || flags & !7 != 0 {
                return Err(());
            }
            let input = &mut c.input;
            input.begin_frame();
            input.mouse_x = x;
            input.mouse_y = y;
            let down = flags & 1 != 0;
            input.left_pressed = down && !input.left_down;
            input.left_released = !down && input.left_down;
            input.left_down = down;
            input.ctrl = flags & 2 != 0;
            input.shift = flags & 4 != 0;
            if !down {
                c.state.active_slider = None;
            }
            c.state.text.order.clear();
            c.buf.clear(color(rgba));
            c.drawing = true;
            Ok(0)
        })
    }
}

#[no_mangle]
pub unsafe extern "C" fn kiwiui_end_frame(p: *mut Context) -> i32 {
    unsafe {
        call(p, true, |c| {
            c.state.text.resolve_tab(&mut c.state.focused_input);
            c.input.end_frame();
            c.drawing = false;
            Ok(0)
        })
    }
}

#[no_mangle]
pub unsafe extern "C" fn kiwiui_pixels(p: *const Context) -> *const u8 {
    match unsafe { p.as_ref() } {
        Some(c) if !c.drawing => c.buf.pixels.as_ptr(),
        _ => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn kiwiui_type_utf8(p: *mut Context, s: *const c_char) -> i32 {
    unsafe {
        call(p, true, |c| {
            let s = string(s)?;
            if c.input.typed_chars.len() + s.chars().count() > MAX_TEXT {
                return Err(());
            }
            c.input.typed_chars.extend(s.chars());
            Ok(0)
        })
    }
}

#[no_mangle]
pub unsafe extern "C" fn kiwiui_key(p: *mut Context, key: u32) -> i32 {
    use SimpleKey::*;
    unsafe {
        call(p, true, |c| {
            if c.input.keys_pressed.len() >= 256 {
                return Err(());
            }
            c.input.keys_pressed.push(match key {
                1 => Backspace,
                2 => Delete,
                3 => Left,
                4 => Right,
                5 => Home,
                6 => End,
                7 => Enter,
                8 => Tab,
                9 => Escape,
                10 => Char('a'),
                11 => Char('c'),
                12 => Char('x'),
                13 => Char('v'),
                _ => return Err(()),
            });
            Ok(0)
        })
    }
}
#[no_mangle]
pub unsafe extern "C" fn kiwiui_panel(p: *mut Context, r: Bounds) -> i32 {
    unsafe {
        call(p, true, |c| {
            c.ui().panel(r.rect()?);
            Ok(0)
        })
    }
}
#[no_mangle]
pub unsafe extern "C" fn kiwiui_fill_rect(p: *mut Context, r: Bounds, rgba: u32) -> i32 {
    unsafe {
        call(p, true, |c| {
            c.buf.fill_rect(r.rect()?, color(rgba));
            Ok(0)
        })
    }
}
#[no_mangle]
pub unsafe extern "C" fn kiwiui_label(
    p: *mut Context,
    x: i32,
    y: i32,
    s: *const c_char,
    rgba: u32,
) -> i32 {
    unsafe {
        call(p, true, |c| {
            if !point(x, y) {
                return Err(());
            }
            c.buf.draw_text(x, y, string(s)?, color(rgba));
            Ok(0)
        })
    }
}
#[no_mangle]
pub unsafe extern "C" fn kiwiui_button(
    p: *mut Context,
    r: Bounds,
    s: *const c_char,
    flags: u32,
) -> i32 {
    unsafe {
        call(p, true, |c| {
            if flags & !3 != 0 {
                return Err(());
            }
            Ok(c.ui().button(
                r.rect()?,
                string(s)?,
                None,
                flags & 1 != 0,
                flags & 2 == 0,
                None,
            ) as i32)
        })
    }
}
#[no_mangle]
pub unsafe extern "C" fn kiwiui_checkbox(
    p: *mut Context,
    r: Bounds,
    s: *const c_char,
    value: *mut u32,
) -> i32 {
    unsafe {
        call(p, true, |c| {
            let out = value.as_mut().ok_or(())?;
            let mut checked = *out != 0;
            let clicked = c.ui().checkbox(r.rect()?, &mut checked, string(s)?);
            *out = checked as u32;
            Ok(clicked as i32)
        })
    }
}
#[no_mangle]
pub unsafe extern "C" fn kiwiui_slider_u32(
    p: *mut Context,
    id: u32,
    r: Bounds,
    value: *mut u32,
    min: u32,
    max: u32,
) -> i32 {
    unsafe {
        call(p, true, |c| {
            let v = value.as_mut().ok_or(())?;
            if !(min..=max).contains(v) {
                return Err(());
            }
            Ok(c.ui().slider_u32(widget_id(id)?, r.rect()?, v, min, max) as i32)
        })
    }
}
#[no_mangle]
pub unsafe extern "C" fn kiwiui_text_input(
    p: *mut Context,
    id: u32,
    r: Bounds,
    buf: *mut c_char,
    capacity: u32,
    hint: *const c_char,
) -> i32 {
    unsafe {
        call(p, true, |c| {
            if buf.is_null() || !(1..=4097).contains(&capacity) {
                return Err(());
            }
            let cap = capacity as usize;
            let mut text = CStr::from_bytes_until_nul(std::slice::from_raw_parts(buf.cast(), cap))
                .map_err(|_| ())?
                .to_str()
                .map_err(|_| ())?
                .to_owned();
            let resp =
                c.ui()
                    .text_input(widget_id(id)?, r.rect()?, &mut text, string(hint)?, cap - 1);
            if text.len() >= cap {
                return Ok(-2);
            }
            if resp.changed {
                ptr::copy_nonoverlapping(text.as_ptr(), buf.cast(), text.len());
                *buf.add(text.len()) = 0;
            }
            Ok(resp.changed as i32 | ((resp.committed as i32) << 1) | ((resp.focused as i32) << 2))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: Bounds = Bounds {
        x: 1,
        y: 1,
        w: 48,
        h: 20,
    };

    #[test]
    fn invalid_inputs_and_frame_order() {
        unsafe {
            assert_eq!(kiwiui_abi_version(), 1);
            assert!(kiwiui_create(0, 32).is_null());
            assert!(kiwiui_create(u32::MAX, 1).is_null());
            kiwiui_destroy(ptr::null_mut());
            assert!(kiwiui_pixels(ptr::null()).is_null());
            let c = kiwiui_create(64, 32);
            assert!(!c.is_null());
            assert_eq!(kiwiui_end_frame(c), -1);
            assert_eq!(kiwiui_set_theme(c, 5), -1);
            assert_eq!(kiwiui_begin_frame(c, 0x12345678, 3, 4, 0), 0);
            assert!(kiwiui_pixels(c).is_null());
            assert_eq!(kiwiui_begin_frame(c, 0, 0, 0, 0), -1);
            assert_eq!(kiwiui_resize(c, 1, 1), -1);
            assert_eq!(kiwiui_panel(c, Bounds { x: i32::MAX, ..R }), -1);
            assert_eq!(kiwiui_button(c, R, ptr::null(), 0), -1);
            assert_eq!(kiwiui_label(c, 1, 1, [255u8, 0].as_ptr().cast(), 0), -1);
            let mut v = 12;
            assert_eq!(kiwiui_slider_u32(c, 0, R, &mut v, 20, 10), -1);
            assert_eq!(kiwiui_slider_u32(c, 128, R, &mut v, 0, 20), -1);
            assert_eq!(v, 12);
            assert_eq!(kiwiui_end_frame(c), 0);
            assert_eq!(
                std::slice::from_raw_parts(kiwiui_pixels(c), 4),
                [0x12, 0x34, 0x56, 0x78]
            );
            kiwiui_destroy(c);
        }
    }

    #[test]
    fn text_input_respects_utf8_and_capacity() {
        unsafe {
            let c = kiwiui_create(64, 32);
            assert_eq!(kiwiui_begin_frame(c, 0, 3, 4, 1), 0);
            let mut buf = [0u8, 0, 42];
            let hint = b"\0".as_ptr().cast();
            assert_eq!(kiwiui_type_utf8(c, "é\0".as_ptr().cast()), 0);
            assert_eq!(
                kiwiui_text_input(c, 1, R, buf.as_mut_ptr().cast(), 2, hint),
                -2
            );
            assert_eq!(buf, [0, 0, 42]);
            assert_eq!(kiwiui_end_frame(c), 0);
            assert_eq!(kiwiui_begin_frame(c, 0, 3, 4, 0), 0);
            assert_eq!(kiwiui_type_utf8(c, "é\0".as_ptr().cast()), 0);
            assert_eq!(
                kiwiui_text_input(c, 1, R, buf.as_mut_ptr().cast(), 3, hint),
                5
            );
            assert_eq!(&buf, "é\0".as_bytes());
            assert_eq!(kiwiui_end_frame(c), 0);
            kiwiui_destroy(c);
        }
    }
}
