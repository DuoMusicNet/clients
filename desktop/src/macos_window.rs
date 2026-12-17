//! Integración nativa de ventana para macOS (`AppKit` + `QuartzCore` + `libdispatch`).
//!
//! En `winit` sobre macOS, invocar `NSWindow::zoom:` o `toggleFullScreen:` de forma
//! síncrona desde un callback de `iced` ocurre con `event_handler.in_use() == true`,
//! por lo que `winit` descarta los `RedrawRequested` durante toda la animación de
//! maximizado y el contenido solo se adapta al terminar.
//!
//! Despachar la acción en `dispatch_get_main_queue()` (fuera del callback actual)
//! permite que `AppKit` entregue cada `frameDidChange:` y `drawRect:` en vivo a
//! `iced` mientras la ventana crece o se restaura.

#![cfg(target_os = "macos")]

use std::ffi::{c_char, c_void};
use std::mem::transmute;
use std::ptr;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {
    static kCAGravityTopLeft: *mut c_void;
}

unsafe extern "C" {
    static mut _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *mut c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

#[inline]
unsafe fn sel(name: &std::ffi::CStr) -> *mut c_void {
    unsafe { sel_registerName(name.as_ptr()) }
}

#[inline]
unsafe fn msg0_ptr(obj: *mut c_void, s: *mut c_void) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s) }
}

#[inline]
unsafe fn msg0_usize(obj: *mut c_void, s: *mut c_void) -> usize {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> usize = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s) }
}

#[inline]
unsafe fn msg1_void_ptr(obj: *mut c_void, s: *mut c_void, a1: *mut c_void) {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s, a1) }
}

#[inline]
unsafe fn msg1_void_isize(obj: *mut c_void, s: *mut c_void, a1: isize) {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, isize) = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s, a1) }
}

#[inline]
unsafe fn msg1_ptr_usize(obj: *mut c_void, s: *mut c_void, a1: usize) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void =
        unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s, a1) }
}

#[inline]
unsafe fn msg4_color(cls: *mut c_void, s: *mut c_void, r: f64, g: f64, b: f64, a: f64) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, f64, f64, f64, f64) -> *mut c_void =
        unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(cls, s, r, g, b, a) }
}

unsafe fn active_window() -> *mut c_void {
    let cls = unsafe { objc_getClass(c"NSApplication".as_ptr()) };
    if cls.is_null() {
        return ptr::null_mut();
    }
    let app = unsafe { msg0_ptr(cls, sel(c"sharedApplication")) };
    if app.is_null() {
        return ptr::null_mut();
    }
    let key = unsafe { msg0_ptr(app, sel(c"keyWindow")) };
    if !key.is_null() {
        return key;
    }
    unsafe { msg0_ptr(app, sel(c"mainWindow")) }
}

/// Maximiza/restaura (o sale de pantalla completa) fuera del callback de `winit`
/// para que el contenido se redibuje en vivo en cada fotograma de la transición.
pub fn toggle_zoom_async() {
    extern "C" fn run(_: *mut c_void) {
        unsafe {
            let win = active_window();
            if win.is_null() {
                return;
            }
            const NS_WINDOW_STYLE_MASK_FULL_SCREEN: usize = 1 << 14;
            let mask = msg0_usize(win, sel(c"styleMask"));
            if (mask & NS_WINDOW_STYLE_MASK_FULL_SCREEN) != 0 {
                msg1_void_ptr(win, sel(c"toggleFullScreen:"), ptr::null_mut());
            } else {
                msg1_void_ptr(win, sel(c"zoom:"), ptr::null_mut());
            }
        }
    }
    unsafe {
        dispatch_async_f(&raw mut _dispatch_main_q, ptr::null_mut(), run);
    }
}

/// Entra o sale de pantalla completa nativa fuera del callback de `winit`.
pub fn toggle_fullscreen_async() {
    extern "C" fn run(_: *mut c_void) {
        unsafe {
            let win = active_window();
            if !win.is_null() {
                msg1_void_ptr(win, sel(c"toggleFullScreen:"), ptr::null_mut());
            }
        }
    }
    unsafe {
        dispatch_async_f(&raw mut _dispatch_main_q, ptr::null_mut(), run);
    }
}

/// Ajusta el color de fondo de `NSWindow` y el anclaje `TopLeft` de las capas Metal
/// para eliminar el efecto de estiramiento o destellos blancos al redimensionar.
pub fn sync_appearance_async(r: f32, g: f32, b: f32) {
    let payload = Box::new((r as f64, g as f64, b as f64));
    extern "C" fn run(ctx: *mut c_void) {
        let (r, g, b) = *unsafe { Box::from_raw(ctx as *mut (f64, f64, f64)) };
        unsafe {
            let win = active_window();
            if win.is_null() {
                return;
            }
            // Color de fondo de la ventana igual al marco de DuoMusic (`app.pal.bg`).
            let color_cls = objc_getClass(c"NSColor".as_ptr());
            if !color_cls.is_null() {
                let color = msg4_color(color_cls, sel(c"colorWithSRGBRed:green:blue:alpha:"), r, g, b, 1.0);
                if !color.is_null() {
                    msg1_void_ptr(win, sel(c"setBackgroundColor:"), color);
                }
            }
            // Evita estirar el contenido antiguo durante redimensionados rápidos.
            let view = msg0_ptr(win, sel(c"contentView"));
            if !view.is_null() {
                // NSViewLayerContentsPlacementTopLeft = 5
                msg1_void_isize(view, sel(c"setLayerContentsPlacement:"), 5);
                let root_layer = msg0_ptr(view, sel(c"layer"));
                if !root_layer.is_null() {
                    let gravity = kCAGravityTopLeft;
                    msg1_void_ptr(root_layer, sel(c"setContentsGravity:"), gravity);
                    let sublayers = msg0_ptr(root_layer, sel(c"sublayers"));
                    if !sublayers.is_null() {
                        let count = msg0_usize(sublayers, sel(c"count"));
                        let obj_at = sel(c"objectAtIndex:");
                        let set_grav = sel(c"setContentsGravity:");
                        for i in 0..count {
                            let sub = msg1_ptr_usize(sublayers, obj_at, i);
                            if !sub.is_null() {
                                msg1_void_ptr(sub, set_grav, gravity);
                            }
                        }
                    }
                }
            }
        }
    }
    unsafe {
        dispatch_async_f(&raw mut _dispatch_main_q, Box::into_raw(payload) as *mut c_void, run);
    }
}
