//! A small Win32 progress window, also displayed by Wine on macOS.

use std::sync::OnceLock;

use gdk_gpu::shader_warmup::PrepareProgress;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if message == WM_CLOSE || (message == WM_COMMAND && wp.0 & 0xffff == 2) {
        // SAFETY: this callback belongs to this window on its owning thread.
        let _ = unsafe { DestroyWindow(hwnd) };
        return LRESULT(0);
    }
    // SAFETY: forwards an unhandled message unchanged.
    unsafe { DefWindowProcW(hwnd, message, wp, lp) }
}

pub(super) struct Window {
    hwnd: HWND,
    bar: HWND,
    detail: HWND,
    fonts: Vec<HFONT>,
    last: Option<PrepareProgress>,
}

impl Window {
    pub(super) fn new(launch: bool) -> windows::core::Result<Self> {
        // SAFETY: all controls are created and later updated/destroyed on
        // this thread; strings are copied by their creation calls.
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            static REGISTERED: OnceLock<bool> = OnceLock::new();
            let registered = *REGISTERED.get_or_init(|| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    hInstance: instance,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as *mut _),
                    lpszClassName: w!("MacBoxShaderPreparation"),
                    ..Default::default()
                }) != 0
            });
            if !registered {
                return Err(windows::core::Error::from_thread());
            }
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_PROGRESS_CLASS,
            })
            .ok()?;
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                w!("MacBoxShaderPreparation"),
                w!("MacBox — Compiling shaders"),
                WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                (GetSystemMetrics(SM_CXSCREEN) - 580).max(0) / 2,
                (GetSystemMetrics(SM_CYSCREEN) - 320).max(0) / 2,
                580,
                320,
                None,
                None,
                Some(instance),
                None,
            )?;
            let mut window = Self {
                hwnd,
                bar: HWND::default(),
                detail: HWND::default(),
                fonts: Vec::new(),
                last: None,
            };
            let body = window.font(-16, 400);
            let heading = window.font(-24, 700);
            let control = |class: PCWSTR,
                           text: &str,
                           y,
                           height,
                           style,
                           id,
                           font: HFONT|
             -> windows::core::Result<HWND> {
                let child = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    class,
                    &HSTRING::from(text),
                    WS_CHILD | WS_VISIBLE | style,
                    28,
                    y,
                    508,
                    height,
                    Some(hwnd),
                    Some(HMENU(id as *mut _)),
                    Some(instance),
                    None,
                )?;
                SendMessageW(
                    child,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
                Ok(child)
            };
            control(
                w!("STATIC"),
                "Compiling shaders",
                24,
                34,
                WINDOW_STYLE(0),
                0,
                heading,
            )?;
            control(
                w!("STATIC"),
                "Preparing shaders from your previous sessions.",
                65,
                24,
                WINDOW_STYLE(0),
                0,
                body,
            )?;
            window.bar = control(
                PROGRESS_CLASSW,
                "",
                108,
                24,
                WINDOW_STYLE(PBS_SMOOTH),
                0,
                body,
            )?;
            SendMessageW(
                window.bar,
                PBM_SETRANGE32,
                Some(WPARAM(0)),
                Some(LPARAM(1000)),
            );
            window.detail = control(
                w!("STATIC"),
                "Checking shader cache…",
                145,
                44,
                WINDOW_STYLE(0),
                0,
                body,
            )?;
            let footer = if launch {
                "Your game will start when preparation finishes."
            } else {
                "This window will close when preparation finishes."
            };
            control(w!("STATIC"), footer, 202, 22, WINDOW_STYLE(0), 0, body)?;
            let button = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("BUTTON"),
                w!("Cancel"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                426,
                238,
                110,
                30,
                Some(hwnd),
                Some(HMENU(2usize as *mut _)),
                Some(instance),
                None,
            )?;
            SendMessageW(
                button,
                WM_SETFONT,
                Some(WPARAM(body.0 as usize)),
                Some(LPARAM(1)),
            );
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = UpdateWindow(hwnd);
            Ok(window)
        }
    }

    unsafe fn font(&mut self, height: i32, weight: i32) -> HFONT {
        let mut desc = LOGFONTW {
            lfHeight: height,
            lfWeight: weight,
            ..Default::default()
        };
        for (to, from) in desc.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
            *to = from;
        }
        // SAFETY: a complete font descriptor; the owned font is deleted on drop.
        let font = unsafe { CreateFontIndirectW(&desc) };
        if font.0.is_null() {
            // SAFETY: this stock font is valid for the process lifetime and
            // is not added to the fonts we delete.
            unsafe { HFONT(GetStockObject(DEFAULT_GUI_FONT).0) }
        } else {
            self.fonts.push(font);
            font
        }
    }

    pub(super) fn update(&mut self, p: PrepareProgress) -> bool {
        // SAFETY: this is the creating thread; no title message loop runs yet.
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    return false;
                }
                if !IsDialogMessageW(self.hwnd, &message).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if !IsWindow(Some(self.hwnd)).as_bool() {
                return false;
            }
            if self.last != Some(p) {
                let position = p.completed().saturating_mul(1000) / p.total.max(1);
                SendMessageW(self.bar, PBM_SETPOS, Some(WPARAM(position)), None);
                let text = format!(
                    "{} / {} shaders processed\n{} cached · {} compiled · {} unavailable",
                    p.completed(),
                    p.total,
                    p.cached,
                    p.compiled,
                    p.unavailable
                );
                let _ = SetWindowTextW(self.detail, &HSTRING::from(text));
                self.last = Some(p);
            }
            true
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the creating thread; controls are gone before their fonts.
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
            for font in &self.fonts {
                let _ = DeleteObject((*font).into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_preparation_cancels_the_launch() {
        let mut window = Window::new(true).expect("create preparation window");
        let progress = PrepareProgress {
            total: 4,
            cached: 1,
            ..Default::default()
        };
        assert!(window.update(progress));
        // Optional manual inspection; normal test runs do not wait here.
        if std::env::var_os("MACBOX_PRECOMPILE_PREVIEW").is_some() {
            eprintln!("preparation window preview ready");
            for compiled in 0..100 {
                if !window.update(PrepareProgress {
                    total: 100,
                    compiled,
                    ..Default::default()
                }) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        // SAFETY: a live window belonging to this thread.
        unsafe {
            if IsWindow(Some(window.hwnd)).as_bool() {
                PostMessageW(Some(window.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
            }
        }
        assert!(!window.update(progress));
    }
}
