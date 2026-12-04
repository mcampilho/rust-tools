//! Hosts the preview handler as Explorer does (a stream, a window, DoPreview) and saves what it draws.
//! `RVIEW_PREVIEW_PDF=<file>` previews that file; the images go to `target\screens\preview-*.png`.
//!
//! ./dev.ps1 test -p rview-preview --test host '--' --ignored

#![cfg(windows)]

use rview_preview::Handler;
use windows::core::{w, Interface};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::PropertiesSystem::IInitializeWithStream;
use windows::Win32::UI::Shell::{IPreviewHandler, SHCreateMemStream};
use windows::Win32::UI::WindowsAndMessaging::*;

/// A one-page PDF with a line of text, when no file is given.
fn tiny_pdf() -> Vec<u8> {
    let content = "BT /F1 36 Tf 72 700 Td (rview preview) Tj ET";
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

fn pump(ms: u64) {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    let mut msg = MSG::default();
    while std::time::Instant::now() < end {
        // SAFETY: this thread's own message queue.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

fn save(hwnd: HWND, name: &str) {
    // SAFETY: a copy of our own window into a bitmap of ours.
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let (w, h) = (r.right, r.bottom);
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let _ = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(3));
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        for p in px.chunks_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        let img = tiny_skia::Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(w as u32, h as u32).unwrap()).unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/screens");
        std::fs::create_dir_all(&dir).unwrap();
        img.save_png(dir.join(format!("preview-{name}.png"))).unwrap();
    }
}

#[test]
#[ignore]
fn previews_a_pdf_in_a_window() {
    let bytes = match std::env::var("RVIEW_PREVIEW_PDF") {
        Ok(p) => std::fs::read(p).unwrap(),
        Err(_) => tiny_pdf(),
    };
    // RVIEW_PREVIEW_SIZE=<width>,<height>: the size of the pane (520,700).
    let (pw, ph) = std::env::var("RVIEW_PREVIEW_SIZE")
        .ok()
        .and_then(|s| s.split_once(',').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?))))
        .unwrap_or((520, 700));
    // SAFETY: COM on this thread as the host has it; a plain top-level window to hold the preview.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let host = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            w!("preview host"),
            WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,
            40,
            40,
            pw,
            ph,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        // The handler is driven as Explorer's prevhost drives it: from a thread that has no message loop.
        let (ask, asked) = std::sync::mpsc::channel::<Option<RECT>>();
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let parent = host.0 as isize;
        let driver = std::thread::spawn(move || {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let handler: IPreviewHandler = Handler::new().into();
            let stream = SHCreateMemStream(Some(&bytes)).unwrap();
            handler.cast::<IInitializeWithStream>().unwrap().Initialize(&stream, 0).unwrap();
            let r = RECT { left: 0, top: 0, right: pw, bottom: ph };
            handler.SetWindow(HWND(parent as *mut _), &r).unwrap();
            handler.DoPreview().unwrap();
            done.send(()).unwrap();
            while let Ok(Some(r)) = asked.recv() {
                handler.SetRect(&r).unwrap();
                done.send(()).unwrap();
            }
            handler.Unload().unwrap();
            done.send(()).unwrap();
        });
        wait.recv().unwrap();
        pump(2500);
        save(host, "1");
        let pane = GetWindow(host, GW_CHILD).unwrap();
        SendMessageW(pane, WM_VSCROLL, Some(WPARAM(SB_PAGEDOWN.0 as usize)), Some(LPARAM(0)));
        pump(1500);
        save(host, "2");
        // Narrower: the pages are drawn again at the new width.
        let r = RECT { left: 0, top: 0, right: pw * 3 / 5, bottom: ph };
        ask.send(Some(r)).unwrap();
        wait.recv().unwrap();
        pump(1500);
        save(host, "3");
        ask.send(None).unwrap();
        wait.recv().unwrap();
        pump(300);
        assert!(GetWindow(host, GW_CHILD).is_err(), "the preview's window is gone after Unload");
        driver.join().unwrap();
        let _ = DestroyWindow(host);
    }
}
