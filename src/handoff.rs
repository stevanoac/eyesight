//! Keeps Eyesight to one window: a second start gives its file to the first one and quits.
//!
//! The first one has an invisible window to receive files with. Its name is the settings folder, so
//! copies with settings of their own, such as tests, leave each other alone.

use std::{
    ffi::OsString,
    fs::{self, File},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicIsize, Ordering},
        mpsc,
    },
    thread,
};

use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::DataExchange::COPYDATASTRUCT,
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW,
            FindWindowExW, GWLP_WNDPROC, GetMessageW, GetWindowThreadProcessId, HWND_MESSAGE,
            IsIconic, MSG, SMTO_ABORTIFHUNG, SW_RESTORE, SendMessageTimeoutW, SetForegroundWindow,
            SetWindowLongPtrW, ShowWindow, WM_COPYDATA,
        },
    },
    w,
};

use crate::{Mail, Post, settings};

/// Marks our messages, because any program can send this kind.
const OURS: usize = 0x4579_6573;

static POST: OnceLock<Post> = OnceLock::new();
static CLOSING: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// The window to bring forward when a file arrives.
pub fn set_window(window: isize) {
    WINDOW.store(window, Ordering::Relaxed);
}

/// From now on a new start gets a window of its own.
pub fn close() {
    CLOSING.store(true, Ordering::Relaxed);
}

/// Returns true if an open window took the file. Otherwise this program is the one that receives.
pub fn hand_over(file: Option<&Path>, post: &Post) -> bool {
    let Some(folder) = settings::folder() else {
        return false;
    };
    // Explorer starts several at once when several files are opened. They take turns here.
    let _turn = fs::create_dir_all(&folder)
        .and_then(|()| File::create(folder.join("lock")))
        .and_then(|lock| lock.lock().map(|()| lock));

    let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let other =
        unsafe { FindWindowExW(HWND_MESSAGE, ptr::null_mut(), w!("STATIC"), name.as_ptr()) };
    if !other.is_null() && send(other, file) {
        return true;
    }

    let _ = POST.set(post.clone());
    let (ready, started) = mpsc::channel();
    thread::spawn(move || unsafe {
        let window = CreateWindowExW(
            0,
            w!("STATIC"),
            name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        );
        SetWindowLongPtrW(window, GWLP_WNDPROC, receive as *const () as isize);
        let _ = ready.send(());
        let mut message = MSG::default();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    });
    let _ = started.recv();
    false
}

fn send(other: HWND, file: Option<&Path>) -> bool {
    let mut path: Vec<u16> = file
        .map(|file| file.as_os_str().encode_wide().collect())
        .unwrap_or_default();
    let data = COPYDATASTRUCT {
        dwData: OURS,
        cbData: (path.len() * 2) as u32,
        lpData: path.as_mut_ptr().cast(),
    };
    let mut taken = 0;
    unsafe {
        // Windows only lets the program that was just started pass on the right to come forward.
        let mut process = 0;
        GetWindowThreadProcessId(other, &mut process);
        AllowSetForegroundWindow(process);
        SendMessageTimeoutW(
            other,
            WM_COPYDATA,
            0,
            ptr::from_ref(&data) as LPARAM,
            SMTO_ABORTIFHUNG,
            2000,
            &mut taken,
        ) != 0
            && taken == 1
    }
}

unsafe extern "system" fn receive(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message != WM_COPYDATA {
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    let data = unsafe { &*(lparam as *const COPYDATASTRUCT) };
    let (Some(post), false) = (POST.get(), CLOSING.load(Ordering::Relaxed)) else {
        return 0;
    };
    if data.dwData != OURS {
        return 0;
    }
    if data.cbData > 0 && !data.lpData.is_null() {
        let bytes =
            unsafe { std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize) };
        let path: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_ne_bytes([pair[0], pair[1]]))
            .collect();
        post.send(Mail::Open(PathBuf::from(OsString::from_wide(&path))));
    }
    let main = WINDOW.load(Ordering::Relaxed) as HWND;
    if !main.is_null() {
        unsafe {
            if IsIconic(main) != 0 {
                ShowWindow(main, SW_RESTORE);
            }
            SetForegroundWindow(main);
        }
    }
    1
}
