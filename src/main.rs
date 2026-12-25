#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod app;
mod audio;
mod interaction;
mod mirror;
mod model;
mod selection;
mod thumbs;
mod timeline;
mod vidpreview;
mod views;

use eframe::egui;


fn diag_log(line: &str) {
    use std::io::Write;
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("HandShakerRust");
    let _ = std::fs::create_dir_all(&base);
    let path = base.join("selftest.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{}", line);
    }
}

macro_rules! slog {
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        println!("{}", line);
        diag_log(&line);
    }};
}

fn run_selftest(rt: &adb::Runtime, serial_arg: &str) -> i32 {
    diag_log("run_selftest entered");
    use crossbeam_channel::RecvTimeoutError;
    use mirror::ControlCmd;
    use std::time::Duration;

    slog!("[selftest] adb = {}", rt.adb.display());
    if serial_arg.contains(':') {
        match rt.connect(serial_arg) {
            Ok(m) => slog!("[selftest] connect -> {}", m),
            Err(e) => slog!("[selftest] connect warning: {}", e),
        }
    } else if serial_arg.is_empty() {
        for addr in rt.known_wireless() {
            match rt.connect(&addr) {
                Ok(m) => slog!("[selftest] auto connect {} -> {}", addr, m),
                Err(e) => slog!("[selftest] auto connect {} warning: {}", addr, e),
            }
        }
    }
    let devices = rt.devices();
    slog!("[selftest] devices: {} 台", devices.len());
    let serial = if serial_arg.is_empty() {
        devices.iter().find(|d| d.state == "device").map(|d| d.serial.clone())
    } else {
        Some(serial_arg.to_string())
    };
    let Some(serial) = serial else {
        slog!("[selftest] 没有可用设备");
        return 2;
    };
    slog!("[selftest] target serial = {}", serial);

    match rt.list_dir(&serial, "/sdcard") {
        Ok(files) => {
            slog!("[selftest] /sdcard 条目数 = {}", files.len());
            for f in files.iter().take(6) {
                slog!("  - dir={} size={} name={}", f.is_dir, f.size, f.name);
            }
        }
        Err(e) => {
            slog!("[selftest] list_dir 失败: {}", e);
            return 3;
        }
    }

    for kind in [adb::MediaKind::Image, adb::MediaKind::Video, adb::MediaKind::Audio] {
        match rt.media_query(&serial, kind) {
            Ok(list) => slog!("[selftest] media {:?} count={} 首项={}", kind, list.len(), list.first().map(|f| f.name.as_str()).unwrap_or("-")),
            Err(e) => slog!("[selftest] media query 失败: {}", e),
        }
    }

    // Roundtrip test: push Chinese-named file, list it back, pull and compare bytes, then clean up.
    let tmp_local = rt.cache_dir().join("rust_hs_自检_上传.txt");
    let payload = "Rust HandShaker ADB 中文双向传输自检通过\nline2";
    if std::fs::write(&tmp_local, payload.as_bytes()).is_ok() {
        let remote = "/sdcard/Download/rust_hs_自检_上传.txt";
        let push_res = rt.push_one(&serial, &tmp_local, remote);
        slog!("[selftest] push 中文文件: {:?}", push_res.as_ref().map(|_| "OK").map_err(|e| e.to_string()));
        let found = rt.list_dir(&serial, "/sdcard/Download").map(|v| v.iter().any(|f| f.name == "rust_hs_自检_上传.txt")).unwrap_or(false);
        slog!("[selftest] 中文文件名列表回读匹配: {}", found);
        match rt.pull_bytes(&serial, remote) {
            Ok(bytes) => slog!("[selftest] 拉取字节一致: {}", bytes == payload.as_bytes()),
            Err(e) => slog!("[selftest] 拉取失败: {}", e),
        }
        let _ = rt.shell_raw(&serial, "rm -f '/sdcard/Download/rust_hs_自检_上传.txt'");
        let _ = std::fs::remove_file(&tmp_local);
    }

    // Live scrcpy session: decode real frames, save 5th decoded frame as PNG, then stop & verify cleanup.
    let ctx = egui::Context::default();
    let cfg = mirror::MirrorConfig { max_size: 1080, bit_rate: 8_000_000, max_fps: 60, ..Default::default() };
    let session = mirror::spawn_mirror(rt.clone(), serial.clone(), cfg, ctx);
    let mut frame_count = 0usize;
    let mut last_fps = 0.0f32;
    let mut last_ms = 0.0f32;
    let mut dims = (0u32, 0u32);
    let mut sent_clip = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while std::time::Instant::now() < deadline && frame_count < 45 {
        match session.events.recv_timeout(Duration::from_millis(500)) {
            Ok(mirror::MirrorEvent::Connected { device_name }) => {
                slog!("[selftest] scrcpy Connected device_name={}", device_name);
                let _ = session.cmd_tx.send(ControlCmd::SetClipboard { text: "Rust HandShaker 自检剪贴板".into(), paste: false, sequence: 99 });
                sent_clip = true;
            }
            Ok(mirror::MirrorEvent::Size(w, h)) => {
                dims = (w, h);
                slog!("[selftest] session size = {}x{}", w, h);
            }
            Ok(mirror::MirrorEvent::Frame { rgb, width, height, fps, decode_ms }) => {
                frame_count += 1;
                last_fps = fps;
                last_ms = decode_ms;
                if frame_count == 5 {
                    let out = rt.cache_dir().join("selftest_frame.png");
                    let _ = image::save_buffer(&out, &rgb, width as u32, height as u32, image::ColorType::Rgb8);
                    slog!("[selftest] 已保存第 5 帧解码图 -> {}", out.display());
                }
            }
            Ok(mirror::MirrorEvent::Log(l)) => slog!("[selftest][srv] {}", l),
            Ok(mirror::MirrorEvent::Closed(m)) => {
                slog!("[selftest] Closed early: {}", m);
                break;
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    slog!("[selftest] 共解码 {} 帧, 最新 fps={:.1}, decode_ms={:.2}, dims={}x{}, clip_sent={}", frame_count, last_fps, last_ms, dims.0, dims.1, sent_clip);
    session.stop();
    drop(session);
    std::thread::sleep(Duration::from_secs(3));
    if let Ok(ps) = rt.shell_str(&serial, "ps -A | grep app_process || echo NONE") {
        slog!("[selftest] 残留 app_process 检查: {}", ps.trim());
    }
    if let Ok(jars) = rt.shell_str(&serial, "ls /data/local/tmp/scrcpy-server-*.jar 2>/dev/null || echo NONE") {
        slog!("[selftest] 残留临时 jar 检查: {}", jars.trim());
    }
    if frame_count >= 5 { 0 } else { 4 }
}


fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write;
        let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("HandShakerRust");
        let _ = std::fs::create_dir_all(&base);
        let path = base.join("panic.log");
        let msg = format!("{}", info);
        let bt = std::backtrace::Backtrace::force_capture();
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "=== PANIC {} thread={} ===
{}
{:?}
", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), std::thread::current().name().unwrap_or("?"), msg, bt);
        }
    }));
}

fn main() -> eframe::Result<()> {
    install_panic_hook();
    let args: Vec<String> = std::env::args().collect();
    let selftest_mode = args.iter().any(|a| a == "--selftest");
    if selftest_mode { let _ = std::fs::remove_file(std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("HandShakerRust").join("selftest.log")); diag_log(&format!("selftest start args={:?}", args)); }
    let rt = match adb::Runtime::ensure_extracted() {
        Ok(rt) => { diag_log(&format!("ensure_extracted OK adb={}", rt.adb.display())); rt },
        Err(e) => {
            diag_log(&format!("ensure_extracted ERR: {}", e));
            if args.iter().any(|a| a == "--selftest") { std::process::exit(10); }
            rfd::MessageDialog::new()
                .set_title("HandShaker Rust 启动失败")
                .set_description(format!("运行时组件初始化失败: {}", e))
                .set_level(rfd::MessageLevel::Error)
                .show();
            return Ok(());
        }
    };

    if args.iter().any(|a| a == "--selftest") {
        let serial = args.iter().position(|a| a == "--selftest").and_then(|i| args.get(i + 1)).map(|s| s.as_str()).unwrap_or("");
        std::process::exit(run_selftest(&rt, serial));
    }

    let icon_bytes = include_bytes!("../assets/icons/logo.png");
    let icon = image::load_from_memory(icon_bytes).ok().map(|img| {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        egui::IconData {
            rgba: rgba.into_raw(),
            width: w,
            height: h,
        }
    });

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("HandShaker File Manager - Rust")
        .with_inner_size([1240.0, 820.0])
        .with_min_inner_size([980.0, 660.0])
        .with_resizable(true)
        .with_decorations(false)
        .with_app_id("HandShakerRust");
    if let Some(ic) = icon {
        viewport = viewport.with_icon(std::sync::Arc::new(ic));
    }

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "HandShaker File Manager - Rust",
        options,
        Box::new(move |cc| {
            app::HandShakerApp::new(cc, rt.clone())
                .map(|mut a| {
                    if args.iter().any(|x| x == "--autostart-mirror") {
                        a.auto_mirror_requested = true;
                    }
                    Box::new(a) as Box<dyn eframe::App>
                })
                .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { Box::new(std::io::Error::other(e.to_string())) })
        }),
    )
}
