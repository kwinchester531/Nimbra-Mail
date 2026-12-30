//! Windows end-to-end check of dragging files out of a GPUI window (test branch only).
//!
//! Opens a window with a drag source (left) and a drop target (right), then moves the real
//! mouse with SendInput:
//!   A. press on the source, leave the window, come back, release on the target: the
//!      in-app drop must fire and nothing may land in the folder;
//!   B. press on the source, leave the window, release over an Explorer window: the file
//!      must be copied into its folder, and the original must stay;
//!   C. click the target: the window must still take clicks after Windows' drag loop;
//!   D. drag out and back onto a wry web view below, as wry alone takes drops (reported);
//!   E. the same onto a web view whose drops `webview_drops` takes: the drop must arrive.
//! Exits 0 when all pass, 1 otherwise.

#[cfg(not(target_os = "windows"))]
fn main() {}

#[cfg(target_os = "windows")]
fn main() {
    win::main();
}

#[cfg(target_os = "windows")]
#[path = "../src/webview_drops.rs"]
mod webview_drops;

#[cfg(target_os = "windows")]
mod win {
    use gpui::{
        App, AppContext, Bounds, Context, Empty, ExternalDragPayload, FileDragPaths,
        InteractiveElement, IntoElement, ParentElement, Pixels, Render, StatefulInteractiveElement,
        Styled, Window, WindowBounds, WindowOptions, div, point, px, rgb, size,
    };
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

    #[derive(Clone)]
    struct Dragged;

    #[derive(Default)]
    struct Seen {
        dropped: AtomicBool,
        raw_web: AtomicBool,
        fixed_web: AtomicBool,
        clicks: AtomicUsize,
    }

    struct Pad {
        file: PathBuf,
        seen: Arc<Seen>,
    }

    impl Render for Pad {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let file = self.file.clone();
            let (dropped, clicked) = (self.seen.clone(), self.seen.clone());
            div()
                .size_full()
                .flex()
                .items_start()
                .child(
                    div()
                        .id("source")
                        .w(px(300.))
                        .h(px(300.))
                        .bg(rgb(0xcc4444))
                        .on_drag(Dragged, |_, _, _, cx| cx.new(|_| Empty))
                        .external_drag_payload(move |_: &Dragged, _, _| {
                            Some(ExternalDragPayload::Files(FileDragPaths::new([(
                                file.clone(),
                                false,
                            )])))
                        }),
                )
                .child(
                    div()
                        .id("target")
                        .w(px(300.))
                        .h(px(300.))
                        .bg(rgb(0x4444cc))
                        .on_drop(move |_: &Dragged, _, _| {
                            dropped.dropped.store(true, Ordering::SeqCst)
                        })
                        .on_click(move |_, _, _| {
                            clicked.clicks.fetch_add(1, Ordering::SeqCst);
                        }),
                )
        }
    }

    fn send(flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS, x: i32, y: i32) {
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: x * 65535 / (w - 1),
                    dy: y * 65535 / (h - 1),
                    mouseData: 0,
                    dwFlags: flags | MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let sent = unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
        assert_eq!(sent, 1, "SendInput");
        std::thread::sleep(Duration::from_millis(15));
    }

    fn class_at((x, y): (i32, i32)) -> String {
        use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::*};
        unsafe {
            let hwnd = WindowFromPoint(POINT { x, y });
            let mut name = [0u16; 128];
            let n = GetClassNameW(hwnd, &mut name);
            let root = GetAncestor(hwnd, GA_ROOT);
            let mut root_name = [0u16; 128];
            let m = GetClassNameW(root, &mut root_name);
            format!(
                "{} (top window {})",
                String::from_utf16_lossy(&name[..n as usize]),
                String::from_utf16_lossy(&root_name[..m as usize])
            )
        }
    }

    fn open_explorer(folder: &std::path::Path) -> isize {
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::core::w;
        std::process::Command::new("explorer.exe")
            .arg(folder)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            // The only folder window on a CI machine (Windows 11 titles it "… - File Explorer").
            if let Ok(hwnd) = unsafe { FindWindowW(w!("CabinetWClass"), None) } {
                std::thread::sleep(Duration::from_millis(1500));
                let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
                unsafe {
                    SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        screen_w - 360,
                        40,
                        360,
                        560,
                        SWP_SHOWWINDOW,
                    )
                    .unwrap()
                };
                return hwnd.0 as isize;
            }
            assert!(Instant::now() < deadline, "no Explorer window");
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Two web views under the pads, as the composer's: one taking drops through wry alone,
    /// one through `webview_drops` too, once its page has loaded.
    fn web_views(window: &mut Window, cx: &mut App, seen: Arc<Seen>) {
        use std::any::Any;
        use wry::WebViewExtWindows as _;
        use wry::dpi::{LogicalPosition, LogicalSize};
        use wry::{DragDropEvent, Rect, WebViewBuilder};
        thread_local! {
            static KEPT: std::cell::RefCell<Vec<Box<dyn Any>>> = Default::default();
        }
        let make = |x: f64, seen: Arc<Seen>, raw: bool| {
            let builder = WebViewBuilder::new()
                .with_html("<body style='background:#cfc'>drop here</body>")
                .with_visible(false)
                .with_bounds(Rect {
                    position: LogicalPosition::new(x, 320.).into(),
                    size: LogicalSize::new(290., 180.).into(),
                })
                .with_drag_drop_handler(move |event| match event {
                    DragDropEvent::Drop { paths, .. } if !paths.is_empty() => {
                        if raw {
                            seen.raw_web.store(true, Ordering::SeqCst);
                        }
                        true
                    }
                    DragDropEvent::Enter { paths, .. } => !paths.is_empty(),
                    _ => false,
                });
            gpui_platform_windows::hold_main_thread_tasks(|| builder.build_as_child(&*window))
                .unwrap()
        };
        let raw = make(0., seen.clone(), true);
        let fixed = make(310., seen.clone(), false);
        let _ = raw.set_visible(true);
        let _ = fixed.set_visible(true);
        let hwnd = windows::Win32::Foundation::HWND(fixed.hwnd().0);
        let drops = Rc::new(crate::webview_drops::Drops::new(
            hwnd,
            Rc::new(move |paths: Vec<PathBuf>, at: (f32, f32)| {
                println!("fixed view got {paths:?} at {at:?}");
                seen.fixed_web.store(true, Ordering::SeqCst);
            }),
        ));
        println!(
            "wry view windows at start: {}",
            children(raw.hwnd().0 as isize)
        );
        let raw_hwnd = raw.hwnd().0 as isize;
        let later = drops.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            println!("wry view windows once loaded: {}", children(raw_hwnd));
            later.take();
        })
        .detach();
        KEPT.with(|kept| {
            let mut kept = kept.borrow_mut();
            kept.push(Box::new(raw));
            kept.push(Box::new(fixed));
            kept.push(Box::new(drops));
        });
    }

    /// A view's windows: class, and whether a drop target is on it.
    fn children(view: isize) -> String {
        use windows::Win32::Foundation::{HWND, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW, GetPropW};
        use windows::core::{BOOL, w};
        let mut found: Vec<HWND> = Vec::new();
        unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
            unsafe { (*(found.0 as *mut Vec<HWND>)).push(hwnd) };
            true.into()
        }
        unsafe {
            let _ = EnumChildWindows(
                Some(HWND(view as _)),
                Some(each),
                LPARAM(&raw mut found as isize),
            );
        }
        found
            .iter()
            .map(|hwnd| unsafe {
                let mut name = [0u16; 128];
                let n = GetClassNameW(*hwnd, &mut name);
                let target = !GetPropW(*hwnd, w!("OleDropTargetInterface")).is_invalid();
                format!(
                    "{}{}",
                    String::from_utf16_lossy(&name[..n as usize]),
                    if target { " [drop target]" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn glide(from: (i32, i32), to: (i32, i32)) {
        for step in 1..=30 {
            let x = from.0 + (to.0 - from.0) * step / 30;
            let y = from.1 + (to.1 - from.1) * step / 30;
            send(Default::default(), x, y);
        }
    }

    fn wait_for(what: &str, mut done: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            if Instant::now() > deadline {
                println!("FAIL: {what}");
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        println!("ok: {what}");
        true
    }

    pub fn main() {
        let name = format!("gpui-drag-out-{}.txt", std::process::id());
        let file = std::env::temp_dir().join(&name);
        std::fs::write(&file, b"dragged out").unwrap();
        // The drop target: an Explorer window on a folder of its own, at the right of the
        // screen (a CI desktop is covered by its terminal).
        let folder = std::env::temp_dir().join(format!("gpui-drop-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let explorer = open_explorer(&folder);
        println!("explorer window {explorer:?} on {}", folder.display());
        let landed = folder.join(&name);
        let seen = Arc::new(Seen::default());

        let (s, f) = (seen.clone(), file.clone());
        gpui_platform::application().run(move |cx: &mut App| {
            let bounds = Bounds::new(point(px(40.), px(40.)), size(px(600.), px(520.)));
            let window = cx
                .open_window_sync(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        focus: true,
                        ..Default::default()
                    },
                    move |_, cx| cx.new(|_| Pad { file: f, seen: s }),
                )
                .unwrap();
            let (origin, scale) = window
                .update(cx, |_, window, _| {
                    (window.bounds().origin, window.scale_factor())
                })
                .unwrap();
            let at = move |x: f32, y: f32| {
                let p: Pixels = origin.x + px(x);
                let q: Pixels = origin.y + px(y);
                ((f32::from(p) * scale) as i32, (f32::from(q) * scale) as i32)
            };
            let (source, target) = (at(150., 150.), at(450., 150.));
            let (raw_web, fixed_web) = (at(145., 410.), at(455., 410.));
            window
                .update(cx, |_, window, cx| web_views(window, cx, seen.clone()))
                .unwrap();
            let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
            let outside = (screen_w - 180, 300);
            println!("source {source:?} target {target:?} outside {outside:?} scale {scale}");
            println!("under the drop point: {}", class_at(outside));

            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(2));
                let mut ok = true;

                // A: out and back in, dropped inside the window.
                send(Default::default(), source.0, source.1);
                send(MOUSEEVENTF_LEFTDOWN, source.0, source.1);
                glide(source, outside);
                std::thread::sleep(Duration::from_millis(500));
                glide(outside, target);
                std::thread::sleep(Duration::from_millis(300));
                send(MOUSEEVENTF_LEFTUP, target.0, target.1);
                ok &= wait_for("A: drag back into the window drops in the app", || {
                    seen.dropped.load(Ordering::SeqCst)
                });
                std::thread::sleep(Duration::from_millis(500));
                if landed.exists() {
                    println!("FAIL: A: a file landed in the Explorer folder");
                    ok = false;
                }

                // B: out to the Explorer window.
                std::thread::sleep(Duration::from_millis(500));
                send(Default::default(), source.0, source.1);
                send(MOUSEEVENTF_LEFTDOWN, source.0, source.1);
                glide(source, outside);
                std::thread::sleep(Duration::from_millis(500));
                send(MOUSEEVENTF_LEFTUP, outside.0, outside.1);
                ok &= wait_for("B: file copied into the Explorer folder", || {
                    std::fs::read(&landed).ok().as_deref() == Some(b"dragged out".as_slice())
                });
                if !landed.exists() {
                    let names: Vec<_> = std::fs::read_dir(&folder)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|entry| entry.file_name())
                        .collect();
                    println!("folder has {names:?}");
                }
                if !file.exists() {
                    println!("FAIL: B: the original file was moved, not copied");
                    ok = false;
                }

                // D: onto the web view wry alone takes drops for.
                std::thread::sleep(Duration::from_millis(500));
                send(Default::default(), source.0, source.1);
                send(MOUSEEVENTF_LEFTDOWN, source.0, source.1);
                glide(source, outside);
                std::thread::sleep(Duration::from_millis(300));
                glide(outside, raw_web);
                std::thread::sleep(Duration::from_millis(300));
                println!("under wry's view: {}", class_at(raw_web));
                send(MOUSEEVENTF_LEFTUP, raw_web.0, raw_web.1);
                let _ = wait_for(
                    "D (report only): wry alone takes a drop on its view",
                    || seen.raw_web.load(Ordering::SeqCst),
                );

                // E: onto the web view `webview_drops` takes drops for.
                std::thread::sleep(Duration::from_millis(500));
                send(Default::default(), source.0, source.1);
                send(MOUSEEVENTF_LEFTDOWN, source.0, source.1);
                glide(source, outside);
                std::thread::sleep(Duration::from_millis(300));
                glide(outside, fixed_web);
                std::thread::sleep(Duration::from_millis(300));
                println!("under the fixed view: {}", class_at(fixed_web));
                send(MOUSEEVENTF_LEFTUP, fixed_web.0, fixed_web.1);
                ok &= wait_for("E: a file dropped on the web view reaches the app", || {
                    seen.fixed_web.load(Ordering::SeqCst)
                });

                // C: the window still takes clicks.
                std::thread::sleep(Duration::from_millis(500));
                let before = seen.clicks.load(Ordering::SeqCst);
                send(Default::default(), target.0, target.1);
                send(MOUSEEVENTF_LEFTDOWN, target.0, target.1);
                send(MOUSEEVENTF_LEFTUP, target.0, target.1);
                ok &= wait_for("C: a click after the drags reaches the window", || {
                    seen.clicks.load(Ordering::SeqCst) > before
                });

                std::fs::remove_file(&landed).ok();
                std::fs::remove_file(&file).ok();
                println!("{}", if ok { "ALL PASSED" } else { "FAILED" });
                std::process::exit(if ok { 0 } else { 1 });
            });
        });
    }
}
