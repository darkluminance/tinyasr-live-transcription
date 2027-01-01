//! Native multiline editor. Windows scales the resource's dialog units with the font.
use crate::hotwords;
use std::ptr::null;
use windows_sys::{
    Win32::{
        Foundation::HWND, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
    },
    core::w,
};

// Resource identifiers in soundline.rc.
const DIALOG: usize = 101;
const EDIT: i32 = 1001;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn error(owner: HWND, message: &str) {
    unsafe {
        MessageBoxW(
            owner,
            wide(message).as_ptr(),
            w!("Soundline - Hotwords"),
            MB_ICONWARNING,
        );
    }
}

pub fn show(owner: HWND) {
    // DialogBox owns the message loop and disables the owner until EndDialog.
    unsafe {
        let module = GetModuleHandleW(null());
        if DialogBoxParamW(module, DIALOG as *const u16, owner, Some(handle), 0) == -1 {
            error(owner, "Could not open hotword settings.");
        }
    }
}

unsafe extern "system" fn handle(hwnd: HWND, msg: u32, param: usize, _: isize) -> isize {
    // The dialog and its child controls are valid for the duration of this callback.
    unsafe {
        match msg {
            WM_INITDIALOG => match hotwords::load() {
                Ok(words) => {
                    let text = wide(&words.lines().collect::<Vec<_>>().join("\r\n"));
                    SetDlgItemTextW(hwnd, EDIT, text.as_ptr());
                }
                Err(message) => {
                    error(hwnd, &message);
                    EndDialog(hwnd, 0);
                    return 0;
                }
            },
            WM_COMMAND => match (param & 0xffff) as i32 {
                IDOK => {
                    let len = GetWindowTextLengthW(GetDlgItem(hwnd, EDIT));
                    let mut text = vec![0; len as usize + 1];
                    let n = GetDlgItemTextW(hwnd, EDIT, text.as_mut_ptr(), len + 1);
                    let words = String::from_utf16_lossy(&text[..n as usize]);
                    match hotwords::save(&words) {
                        Ok(()) => {
                            EndDialog(hwnd, 1);
                        }
                        Err(message) => error(hwnd, &message),
                    }
                }
                IDCANCEL => {
                    EndDialog(hwnd, 0);
                }
                _ => return 0,
            },
            _ => return 0,
        }
    }
    1
}
