//! Dragging a file out of Cropmark into Explorer, chat apps or browsers: an OLE drag of the
//! file as a shell item (`CF_HDROP`), with the shell's own drag image (Mac `DragSourceView`).

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{IBindCtx, IDataObject};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, IDropSource};
use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, PostMessageW, WM_LBUTTONUP};
use windows::core::PCWSTR;

/// Drags the file at `path` from `hwnd`, offering a copy. Returns once it's dropped or
/// cancelled. It runs a modal loop on this thread (which winit has set up for OLE), so call
/// it while the mouse button is held; messages for the window wait until it returns.
pub fn drag_file_out(hwnd: HWND, path: &Path) -> Result<(), String> {
    let data = data_object(path).map_err(|e| format!("couldn't offer {}: {e}", path.display()))?;
    // With no drop source of our own, the shell supplies one, and the drag image.
    unsafe { SHDoDragDrop(Some(hwnd), &data, None::<&IDropSource>, DROPEFFECT_COPY) }
        .map(|_| ())
        .map_err(|e| format!("the drag failed: {e}"))
}

/// The shell's data object for a file: what Explorer itself puts on a drag.
fn data_object(path: &Path) -> windows::core::Result<IDataObject> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None::<&IBindCtx>)?;
        item.BindToHandler(None::<&IBindCtx>, &BHID_DataObject)
    }
}

/// Tells `hwnd` the left button went up, where the pointer is now. The drag's modal loop
/// swallows the real button-up, so without this the window would think the button is still
/// held after a drag.
pub fn post_button_up(hwnd: HWND) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        let _ = ScreenToClient(hwnd, &mut p);
        let lparam = LPARAM(((p.y as u16 as isize) << 16) | p.x as u16 as isize);
        let _ = PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), lparam);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::CF_HDROP;

    #[test]
    fn a_file_becomes_a_data_object_offering_a_file_drop() {
        let path = crate::settings::tests::tempdir().join("drag me.png");
        std::fs::write(&path, b"not really a png").unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let data = data_object(&path).expect("a data object");
        let format = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        assert!(unsafe { data.QueryGetData(&format) }.is_ok());
        assert!(data_object(&path.with_file_name("missing.png")).is_err());
    }
}
