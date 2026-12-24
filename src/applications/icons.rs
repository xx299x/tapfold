//! Decode only a small local icon from the desktop entry. No desktop session required.
use std::{
    ffi::{CString, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::Path,
};

#[link(name = "gdk_pixbuf-2.0")]
unsafe extern "C" {
    fn gdk_pixbuf_new_from_file_at_scale(
        path: *const c_char,
        width: i32,
        height: i32,
        preserve: i32,
        error: *mut *mut c_void,
    ) -> *mut c_void;
    fn gdk_pixbuf_get_width(p: *const c_void) -> i32;
    fn gdk_pixbuf_get_height(p: *const c_void) -> i32;
    fn gdk_pixbuf_get_n_channels(p: *const c_void) -> i32;
    fn gdk_pixbuf_get_rowstride(p: *const c_void) -> i32;
    fn gdk_pixbuf_get_pixels_with_length(p: *const c_void, length: *mut u32) -> *const u8;
}
#[link(name = "gobject-2.0")]
unsafe extern "C" {
    fn g_object_unref(p: *mut c_void);
}

pub(super) fn load(path: &Path) -> Option<cpui::Bitmap> {
    let metadata = path.metadata().ok()?;
    if !metadata.is_file()
        || metadata.len() > 4_000_000
        || !matches!(path.extension()?.to_str()?, "png" | "xpm" | "svg" | "ico")
    {
        return None;
    }
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: NUL-terminated file name. GdkPixbuf owns the returned buffer;
    // convert its reported byte range while we hold the only reference.
    unsafe {
        let p = gdk_pixbuf_new_from_file_at_scale(path.as_ptr(), 48, 48, 1, std::ptr::null_mut());
        if p.is_null() {
            return None;
        }
        let result = (|| {
            let w = gdk_pixbuf_get_width(p) as usize;
            let h = gdk_pixbuf_get_height(p) as usize;
            let stride = gdk_pixbuf_get_rowstride(p) as usize;
            let channels = gdk_pixbuf_get_n_channels(p) as usize;
            let mut len = 0;
            let ptr = gdk_pixbuf_get_pixels_with_length(p, &mut len);
            if ptr.is_null()
                || !(1..=48).contains(&w)
                || !(1..=48).contains(&h)
                || !(3..=4).contains(&channels)
                || stride < w * channels
                || stride > 4096
            {
                return None;
            }
            let rgb = std::slice::from_raw_parts(ptr, len as usize);
            let mut rgba = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                let row = rgb.get(y * stride..y * stride + w * channels)?;
                for pixel in row.chunks_exact(channels) {
                    rgba.extend_from_slice(&pixel[..3]);
                    rgba.push(pixel.get(3).copied().unwrap_or(255));
                }
            }
            cpui::Bitmap::from_rgba(w as u32, h as u32, rgba)
        })();
        g_object_unref(p);
        result
    }
}

#[test]
fn decodes_a_local_application_icon() {
    assert!(load(Path::new("assets/tapfold.png")).is_some());
    assert!(load(Path::new("assets/keyboard.json")).is_none());
}
