use crate::adb::Runtime;
use crate::audio::run_player_loop;
use crossbeam_channel::{bounded, unbounded, Receiver, RecvTimeoutError, Sender, TrySendError};
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const SCRCPY_SERVER_VERSION: &str = "5.2";

pub const KEY_BACK: i32 = 4;
pub const KEY_HOME: i32 = 3;
pub const KEY_MENU: i32 = 82;
pub const KEY_RECENTS: i32 = 187;
pub const KEY_ENTER: i32 = 66;
pub const KEY_DEL: i32 = 67;
pub const KEY_FORWARD_DEL: i32 = 112;
pub const KEY_VOLUME_UP: i32 = 24;
pub const KEY_VOLUME_DOWN: i32 = 25;
pub const KEY_POWER: i32 = 26;
pub const KEY_ESCAPE: i32 = 111;
pub const KEY_TAB: i32 = 61;
pub const KEY_DPAD_UP: i32 = 19;
pub const KEY_DPAD_DOWN: i32 = 20;
pub const KEY_DPAD_LEFT: i32 = 21;
pub const KEY_DPAD_RIGHT: i32 = 22;

pub const ACTION_DOWN: u8 = 0;
pub const ACTION_UP: u8 = 1;
pub const ACTION_MOVE: u8 = 2;

#[derive(Clone, Debug)]
pub struct MirrorConfig {
    pub video: bool,
    pub audio: bool,
    pub max_size: u32,
    pub bit_rate: u32,
    pub max_fps: u32,
    pub clipboard_autosync: bool,
    pub stay_awake: bool,
    pub power_on: bool,
}

impl Default for MirrorConfig {
    fn default() -> Self {
        Self {
            video: true,
            audio: false,
            max_size: 1080,
            bit_rate: 8_000_000,
            max_fps: 60,
            clipboard_autosync: true,
            stay_awake: true,
            power_on: true,
        }
    }
}

impl MirrorConfig {
    pub fn preset(&self) -> usize {
        if self.max_size <= 720 {
            0
        } else if self.max_size <= 1080 {
            1
        } else {
            2
        }
    }
}

#[derive(Clone, Debug)]
pub enum ControlCmd {
    Touch { action: u8, x: i32, y: i32, w: u16, h: u16 },
    Scroll { x: i32, y: i32, w: u16, h: u16, vscroll: f32 },
    Key { action: u8, keycode: i32 },
    KeyCombo { keycode: i32, meta: i32 },
    Text(String),
    BackOrScreenOn { action: u8 },
    Panel(u8),
    DisplayPower(bool),
    SetClipboard { text: String, paste: bool, sequence: u64 },
    GetClipboard,
    ScanFile(String),
}

#[derive(Debug)]
pub enum MirrorEvent {
    Log(String),
    Connected { device_name: String },
    Size(u32, u32),
    Frame { rgb: Vec<u8>, width: usize, height: usize, fps: f32, decode_ms: f32 },
    DeviceClipboard(String),
    Closed(String),
}

pub fn encode_touch(action: u8, pointer_id: u64, x: i32, y: i32, w: u16, h: u16) -> Vec<u8> {
    let pressure: u16 = if action == ACTION_UP { 0 } else { 0xffff };
    let mut b = Vec::with_capacity(32);
    b.push(2);
    b.push(action);
    b.extend_from_slice(&pointer_id.to_be_bytes());
    b.extend_from_slice(&x.to_be_bytes());
    b.extend_from_slice(&y.to_be_bytes());
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&pressure.to_be_bytes());
    b.extend_from_slice(&0i32.to_be_bytes()); // actionButton (finger mode -> ignored by server)
    b.extend_from_slice(&0i32.to_be_bytes()); // buttons (finger mode -> forced to 0 by server)
    b
}

fn float_to_i16fp(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0) as i16
}

pub fn encode_scroll(x: i32, y: i32, w: u16, h: u16, vscroll: f32) -> Vec<u8> {
    let mut b = Vec::with_capacity(21);
    b.push(3);
    b.extend_from_slice(&x.to_be_bytes());
    b.extend_from_slice(&y.to_be_bytes());
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&h.to_be_bytes());
    let vs = float_to_i16fp(vscroll / 16.0);
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&vs.to_be_bytes());
    b.extend_from_slice(&0i32.to_be_bytes());
    b
}

pub fn encode_keycode(action: u8, keycode: i32, repeat: i32, meta: i32) -> Vec<u8> {
    let mut b = Vec::with_capacity(14);
    b.push(0);
    b.push(action);
    b.extend_from_slice(&keycode.to_be_bytes());
    b.extend_from_slice(&repeat.to_be_bytes());
    b.extend_from_slice(&meta.to_be_bytes());
    b
}

fn utf8_truncate(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut idx = max;
    while !s.is_char_boundary(idx) {
        idx -= 1;
    }
    &s[..idx]
}

pub fn encode_text(text: &str) -> Vec<u8> {
    let t = utf8_truncate(text, 300);
    let mut b = Vec::with_capacity(5 + t.len());
    b.push(1);
    b.extend_from_slice(&(t.len() as u32).to_be_bytes());
    b.extend_from_slice(t.as_bytes());
    b
}

pub fn encode_set_clipboard(text: &str, paste: bool, sequence: u64) -> Vec<u8> {
    let t = utf8_truncate(text, 262_000);
    let mut b = Vec::with_capacity(14 + t.len());
    b.push(9);
    b.extend_from_slice(&sequence.to_be_bytes());
    b.push(if paste { 1 } else { 0 });
    b.extend_from_slice(&(t.len() as u32).to_be_bytes());
    b.extend_from_slice(t.as_bytes());
    b
}

pub fn encode_scan_file(path: &str) -> Vec<u8> {
    let p = utf8_truncate(path, 65_000);
    let mut b = Vec::with_capacity(5 + p.len());
    b.push(22);
    b.extend_from_slice(&(p.len() as u32).to_be_bytes());
    b.extend_from_slice(p.as_bytes());
    b
}

pub fn encode_control(cmd: &ControlCmd) -> Vec<u8> {
    match cmd {
        ControlCmd::Touch { action, x, y, w, h } => encode_touch(*action, 0, *x, *y, *w, *h),
        ControlCmd::Scroll { x, y, w, h, vscroll } => encode_scroll(*x, *y, *w, *h, *vscroll),
        ControlCmd::Key { action, keycode } => encode_keycode(*action, *keycode, 0, 0),
        ControlCmd::KeyCombo { keycode, meta } => {
            let mut v = encode_keycode(ACTION_DOWN, *keycode, 0, *meta);
            v.extend_from_slice(&encode_keycode(ACTION_UP, *keycode, 0, *meta));
            v
        }
        ControlCmd::Text(t) => encode_text(t),
        ControlCmd::BackOrScreenOn { action } => vec![4, *action],
        ControlCmd::Panel(t) => vec![*t],
        ControlCmd::DisplayPower(on) => vec![10, if *on { 1 } else { 0 }],
        ControlCmd::SetClipboard { text, paste, sequence } => encode_set_clipboard(text, *paste, *sequence),
        ControlCmd::GetClipboard => vec![8, 0],
        ControlCmd::ScanFile(p) => encode_scan_file(p),
    }
}

struct Shared {
    stop: Arc<AtomicBool>,
    cleaned: AtomicBool,
    child: Arc<Mutex<Option<Child>>>,
    local_port: AtomicU32,
    video_sock: Mutex<Option<TcpStream>>,
    audio_sock: Mutex<Option<TcpStream>>,
    ctrl_sock: Mutex<Option<TcpStream>>,
}

pub struct MirrorSession {
    pub cmd_tx: Sender<ControlCmd>,
    pub events: Receiver<MirrorEvent>,
    shared: Arc<Shared>,
    rt: Runtime,
    serial: String,
    dev_jar: Arc<Mutex<String>>,
}

impl MirrorSession {
    pub fn is_running(&self) -> bool {
        !self.shared.stop.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        if !self.shared.stop.swap(true, Ordering::SeqCst) {
            let shared = self.shared.clone();
            let rt = self.rt.clone();
            let serial = self.serial.clone();
            let dev_jar = self.dev_jar.lock().map(|s| s.clone()).unwrap_or_default();
            std::thread::spawn(move || {
                cleanup_session(&shared, &rt, &serial, &dev_jar);
            });
        }
    }
}

impl Drop for MirrorSession {
    fn drop(&mut self) {
        self.stop();
    }
}

fn cleanup_session(shared: &Shared, rt: &Runtime, serial: &str, dev_jar: &str) {
    shared.stop.store(true, Ordering::Relaxed);
    for slot in [&shared.video_sock, &shared.audio_sock, &shared.ctrl_sock] {
        if let Ok(g) = slot.lock() {
            if let Some(s) = g.as_ref() {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
    }
    if let Ok(mut g) = shared.child.lock() {
        if let Some(mut child) = g.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    if shared.cleaned.swap(true, Ordering::SeqCst) {
        return;
    }
    let port = shared.local_port.load(Ordering::Relaxed);
    if port != 0 {
        let _ = rt
            .command_serial(serial)
            .args(["forward", "--remove", &format!("tcp:{}", port)])
            .output();
    }
    if !dev_jar.is_empty() {
        let _ = rt
            .command_serial(serial)
            .args(["shell", &format!("rm -f '{}'", dev_jar)])
            .output();
    }
}

fn read_exact_loop(stream: &mut TcpStream, mut buf: &mut [u8], stop: &AtomicBool) -> std::io::Result<bool> {
    while !buf.is_empty() {
        if stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        match stream.read(buf) {
            Ok(0) => return Ok(false),
            Ok(n) => buf = &mut buf[n..],
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

fn connect_first_socket(port: u16, stop: &AtomicBool, deadline: Instant) -> anyhow::Result<TcpStream> {
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
        match TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
            Ok(mut s) => {
                let _ = s.set_nodelay(true);
                let _ = s.set_read_timeout(Some(Duration::from_millis(600)));
                let mut one = [0u8; 1];
                if let Ok(true) = read_exact_loop(&mut s, &mut one, stop) {
                    if one[0] == 0 {
                        let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                        return Ok(s);
                    }
                }
            }
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    anyhow::bail!("连接 scrcpy 视频/控制通道超时（请确认手机已授权 USB 调试且未禁止后台运行）")
}

fn connect_next_socket(port: u16, stop: &AtomicBool) -> anyhow::Result<TcpStream> {
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
        if let Ok(s) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
            let _ = s.set_nodelay(true);
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            return Ok(s);
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    anyhow::bail!("连接 scrcpy 辅助通道失败")
}

fn spawn_server_log_readers(child: &mut Child, ev_tx: &Sender<MirrorEvent>) {
    if let Some(out) = child.stdout.take() {
        let tx = ev_tx.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let reader = std::io::BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                if !line.trim().is_empty() {
                    let _ = tx.send(MirrorEvent::Log(line));
                }
            }
        });
    }
    if let Some(err) = child.stderr.take() {
        let tx = ev_tx.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let reader = std::io::BufReader::new(err);
            for line in reader.lines().map_while(Result::ok) {
                if !line.trim().is_empty() {
                    let _ = tx.send(MirrorEvent::Log(line));
                }
            }
        });
    }
}

pub fn spawn_mirror(rt: Runtime, serial: String, cfg: MirrorConfig, ctx: eframe::egui::Context) -> MirrorSession {
    let (cmd_tx, cmd_rx) = unbounded::<ControlCmd>();
    let (ev_tx, ev_rx) = unbounded::<MirrorEvent>();

    let stop = Arc::new(AtomicBool::new(false));
    let child_arc: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
    let shared = Arc::new(Shared {
        stop: stop.clone(),
        cleaned: AtomicBool::new(false),
        child: child_arc.clone(),
        local_port: AtomicU32::new(0),
        video_sock: Mutex::new(None),
        audio_sock: Mutex::new(None),
        ctrl_sock: Mutex::new(None),
    });
    let dev_jar: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));

    let handle = MirrorSession {
        cmd_tx,
        events: ev_rx,
        shared: shared.clone(),
        rt: rt.clone(),
        serial: serial.clone(),
        dev_jar: dev_jar.clone(),
    };

    std::thread::spawn(move || {
        let result = startup_session(
            rt.clone(),
            serial.clone(),
            cfg,
            ctx.clone(),
            shared.clone(),
            ev_tx.clone(),
            cmd_rx,
            dev_jar.clone(),
        );
        let msg = match result {
            Ok(s) => s,
            Err(e) => format!("连接失败: {}", e),
        };
        let dev_jar_s = dev_jar.lock().map(|s| s.clone()).unwrap_or_default();
        cleanup_session(&shared, &rt, &serial, &dev_jar_s);
        let _ = ev_tx.send(MirrorEvent::Closed(msg));
        ctx.request_repaint();
    });

    handle
}

fn spawn_decoder_thread(
    frame_rx: Receiver<(Vec<u8>, bool)>,
    ev_tx: Sender<MirrorEvent>,
    stop: Arc<AtomicBool>,
    ctx: eframe::egui::Context,
) {
    std::thread::spawn(move || {
        let mut decoder = match Decoder::new() {
            Ok(d) => d,
            Err(e) => {
                let _ = ev_tx.send(MirrorEvent::Closed(format!("OpenH264 解码器初始化失败: {}", e)));
                return;
            }
        };
        let mut frames = 0u32;
        let mut fps_window_start = Instant::now();
        let mut current_fps = 0.0f32;
        while !stop.load(Ordering::Relaxed) {
            let (bytes, _key) = match frame_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(v) => v,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let t0 = Instant::now();
            match decoder.decode(&bytes) {
                Ok(Some(yuv)) => {
                    let (w, h) = yuv.dimensions();
                    if w == 0 || h == 0 || w > 8192 || h > 8192 {
                        continue;
                    }
                    let mut rgb = vec![0u8; w * h * 3];
                    yuv.write_rgb8(&mut rgb);
                    let decode_ms = t0.elapsed().as_secs_f32() * 1000.0;
                    frames += 1;
                    let now = Instant::now();
                    let elapsed = now.duration_since(fps_window_start).as_secs_f32();
                    if elapsed >= 0.5 {
                        current_fps = frames as f32 / elapsed;
                        frames = 0;
                        fps_window_start = now;
                    }
                    if ev_tx.len() < 3 {
                        let _ = ev_tx.send(MirrorEvent::Frame {
                            rgb,
                            width: w,
                            height: h,
                            fps: current_fps,
                            decode_ms,
                        });
                        ctx.request_repaint();
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = ev_tx.send(MirrorEvent::Log(format!("解码警告: {}", e)));
                }
            }
        }
    });
}

fn run_video_reader(
    mut stream: TcpStream,
    shared: Arc<Shared>,
    ev_tx: Sender<MirrorEvent>,
    ctx: eframe::egui::Context,
) {
    let stop = shared.stop.clone();
    let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
    let mut codec = [0u8; 4];
    match read_exact_loop(&mut stream, &mut codec, &stop) {
        Ok(true) => {}
        _ => return,
    }
    if &codec == b"h264" {
        // expected codec
    } else {
        let _ = ev_tx.send(MirrorEvent::Closed(format!(
            "视频编码格式不支持（期望 h264，收到 {:02x?}）",
            codec
        )));
        return;
    }

    let (frame_tx, frame_rx) = bounded::<(Vec<u8>, bool)>(16);
    let drop_rx = frame_rx.clone();
    spawn_decoder_thread(frame_rx, ev_tx.clone(), stop.clone(), ctx.clone());

    let mut config_pkt: Vec<u8> = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        let mut hdr = [0u8; 12];
        match read_exact_loop(&mut stream, &mut hdr, &stop) {
            Ok(true) => {}
            _ => break,
        }
        if hdr[0] & 0x80 != 0 {
            let w = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
            let h = u32::from_be_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
            if w > 0 && h > 0 {
                let _ = ev_tx.send(MirrorEvent::Size(w, h));
                ctx.request_repaint();
            }
            continue;
        }
        let pts_flags = u64::from_be_bytes(hdr[..8].try_into().unwrap());
        let size = u32::from_be_bytes(hdr[8..12].try_into().unwrap()) as usize;
        if size == 0 || size > 64 * 1024 * 1024 {
            let _ = ev_tx.send(MirrorEvent::Closed(format!("视频包长度异常: {}", size)));
            break;
        }
        let is_config = (pts_flags & (1u64 << 62)) != 0;
        let is_key = (pts_flags & (1u64 << 61)) != 0;
        let mut payload = vec![0u8; size];
        match read_exact_loop(&mut stream, &mut payload, &stop) {
            Ok(true) => {}
            _ => break,
        }
        if is_config {
            config_pkt = payload;
            continue;
        }
        let data = if is_key && !config_pkt.is_empty() {
            let mut merged = Vec::with_capacity(config_pkt.len() + payload.len());
            merged.extend_from_slice(&config_pkt);
            merged.extend_from_slice(&payload);
            merged
        } else {
            payload
        };
        if let Err(TrySendError::Full(item)) = frame_tx.try_send((data, is_key)) {
            // Keep latency bounded: drop oldest queued frame and enqueue the newer one.
            let _ = drop_rx.try_recv();
            let _ = frame_tx.try_send(item);
        }
    }
    drop(frame_tx);
}

fn run_audio_reader(mut stream: TcpStream, shared: Arc<Shared>, ev_tx: Sender<MirrorEvent>) {
    let stop = shared.stop.clone();
    let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
    let mut codec = [0u8; 4];
    if !matches!(read_exact_loop(&mut stream, &mut codec, &stop), Ok(true)) {
        return;
    }
    if u32::from_be_bytes(codec) != 0x0072_6177 {
        let _ = ev_tx.send(MirrorEvent::Log("音频流不是 raw PCM，已忽略音频".into()));
    }
    let (pcm_tx, pcm_rx) = unbounded::<Vec<u8>>();
    let audio_stop = stop.clone();
    std::thread::spawn(move || run_player_loop(pcm_rx, audio_stop));
    while !stop.load(Ordering::Relaxed) {
        let mut hdr = [0u8; 12];
        match read_exact_loop(&mut stream, &mut hdr, &stop) {
            Ok(true) => {}
            _ => break,
        }
        if hdr[0] & 0x80 != 0 {
            continue;
        }
        let size = u32::from_be_bytes(hdr[8..12].try_into().unwrap()) as usize;
        if size == 0 || size > 4 * 1024 * 1024 {
            break;
        }
        let mut buf = vec![0u8; size];
        match read_exact_loop(&mut stream, &mut buf, &stop) {
            Ok(true) => {
                let _ = pcm_tx.send(buf);
            }
            _ => break,
        }
    }
}

fn run_control_writer(mut stream: TcpStream, cmd_rx: Receiver<ControlCmd>, stop: Arc<AtomicBool>, ev_tx: Sender<MirrorEvent>) {
    while !stop.load(Ordering::Relaxed) {
        match cmd_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(cmd) => {
                let bytes = encode_control(&cmd);
                if stream.write_all(&bytes).is_err() {
                    if !stop.load(Ordering::Relaxed) {
                        let _ = ev_tx.send(MirrorEvent::Log("控制通道写入失败".into()));
                    }
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn run_control_reader(mut stream: TcpStream, stop: Arc<AtomicBool>, ev_tx: Sender<MirrorEvent>, ctx: eframe::egui::Context) {
    while !stop.load(Ordering::Relaxed) {
        let mut t = [0u8; 1];
        match read_exact_loop(&mut stream, &mut t, &stop) {
            Ok(true) => {}
            _ => break,
        }
        match t[0] {
            0 => {
                let mut lenb = [0u8; 4];
                if !matches!(read_exact_loop(&mut stream, &mut lenb, &stop), Ok(true)) {
                    break;
                }
                let len = u32::from_be_bytes(lenb) as usize;
                if len > 262_144 {
                    break;
                }
                let mut buf = vec![0u8; len];
                if !matches!(read_exact_loop(&mut stream, &mut buf, &stop), Ok(true)) {
                    break;
                }
                let text = String::from_utf8_lossy(&buf).into_owned();
                let _ = ev_tx.send(MirrorEvent::DeviceClipboard(text));
                ctx.request_repaint();
            }
            1 => {
                let mut seq = [0u8; 8];
                if !matches!(read_exact_loop(&mut stream, &mut seq, &stop), Ok(true)) {
                    break;
                }
            }
            2 => {
                let mut h = [0u8; 4];
                if !matches!(read_exact_loop(&mut stream, &mut h, &stop), Ok(true)) {
                    break;
                }
                let n = u16::from_be_bytes([h[2], h[3]]) as usize;
                let mut b = vec![0u8; n];
                if !matches!(read_exact_loop(&mut stream, &mut b, &stop), Ok(true)) {
                    break;
                }
            }
            _ => {
                let _ = ev_tx.send(MirrorEvent::Log(format!("收到未知控制回报类型 {}", t[0])));
                break;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn startup_session(
    rt: Runtime,
    serial: String,
    cfg: MirrorConfig,
    ctx: eframe::egui::Context,
    shared: Arc<Shared>,
    ev_tx: Sender<MirrorEvent>,
    cmd_rx: Receiver<ControlCmd>,
    dev_jar_slot: Arc<Mutex<String>>,
) -> anyhow::Result<String> {
    let _ = ev_tx.send(MirrorEvent::Log("正在推送 scrcpy-server 到手机临时目录（退出自动删除，不安装应用）...".into()));
    ctx.request_repaint();

    let scid: u32 = {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64 ^ d.as_secs())
            .unwrap_or(1);
        ((n as u32) ^ (std::process::id().wrapping_mul(2654435761))) & 0x7fff_ffff
    };
    let sock_name = format!("scrcpy_{scid:08x}");
    let dev_jar = format!("/data/local/tmp/scrcpy-server-{scid:08x}.jar");
    if let Ok(mut s) = dev_jar_slot.lock() {
        *s = dev_jar.clone();
    }

    rt.push_one(&serial, &rt.server_jar, &dev_jar)?;

    let mut port = 0u16;
    for _ in 0..6 {
        let probe = std::net::TcpListener::bind("127.0.0.1:0")?;
        let p = probe.local_addr()?.port();
        drop(probe);
        let out = rt
            .command_serial(&serial)
            .args(["forward", &format!("tcp:{}", p), &format!("localabstract:{}", sock_name)])
            .output()?;
        if out.status.success() {
            port = p;
            break;
        }
    }
    if port == 0 {
        anyhow::bail!("adb forward 建立端口转发失败");
    }
    shared.local_port.store(port as u32, Ordering::Relaxed);

    let video_s = if cfg.video { "true" } else { "false" };
    let audio_s = if cfg.audio { "true" } else { "false" };
    let stay_s = if cfg.stay_awake { "true" } else { "false" };
    let power_s = if cfg.power_on { "true" } else { "false" };
    let clip_s = if cfg.clipboard_autosync { "true" } else { "false" };

    let mut cmd = rt.command_serial(&serial);
    cmd.arg("shell")
        .arg(format!("CLASSPATH={}", dev_jar))
        .arg("app_process")
        .arg("/")
        .arg("com.genymobile.scrcpy.Server")
        .arg(SCRCPY_SERVER_VERSION)
        .arg(format!("scid={scid:08x}"))
        .arg("log_level=info")
        .arg(format!("video={video_s}"))
        .arg(format!("audio={audio_s}"))
        .arg("audio_codec=raw")
        .arg("video_codec=h264")
        .arg(format!("max_size={}", cfg.max_size))
        .arg(format!("video_bit_rate={}", cfg.bit_rate))
        .arg(format!("max_fps={}", cfg.max_fps))
        .arg("tunnel_forward=true")
        .arg("control=true")
        .arg("cleanup=true")
        .arg(format!("stay_awake={stay_s}"))
        .arg(format!("power_on={power_s}"))
        .arg(format!("clipboard_autosync={clip_s}"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn()?;
    spawn_server_log_readers(&mut child, &ev_tx);
    {
        let mut g = shared.child.lock().unwrap_or_else(|e| e.into_inner());
        if shared.stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            anyhow::bail!("用户取消了连接");
        }
        *g = Some(child);
    }

    // Socket order required by DesktopConnection: video -> audio -> control.
    // The dummy byte and 64-byte device name are written on the first enabled socket.
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut video_opt: Option<TcpStream> = None;
    let mut audio_opt: Option<TcpStream> = None;
    let mut ctrl_opt: Option<TcpStream> = None;

    let first: TcpStream = if cfg.video {
        video_opt = Some(connect_first_socket(port, &shared.stop, deadline)?);
        video_opt.take().unwrap()
    } else if cfg.audio {
        audio_opt = Some(connect_first_socket(port, &shared.stop, deadline)?);
        audio_opt.take().unwrap()
    } else {
        ctrl_opt = Some(connect_first_socket(port, &shared.stop, deadline)?);
        ctrl_opt.take().unwrap()
    };

    if cfg.audio && audio_opt.is_none() {
        audio_opt = Some(connect_next_socket(port, &shared.stop)?);
    }
    if ctrl_opt.is_none() {
        ctrl_opt = Some(connect_next_socket(port, &shared.stop)?);
    }

    // Read the 64-byte device name from the first socket (`first`).
    let mut first = first;
    let mut name_buf = [0u8; 64];
    if !read_exact_loop(&mut first, &mut name_buf, &shared.stop)? {
        anyhow::bail!("读取 scrcpy 设备名称失败（通道被关闭）");
    }
    let nul = name_buf.iter().position(|&b| b == 0).unwrap_or(64);
    let device_name = String::from_utf8_lossy(&name_buf[..nul]).into_owned();

    // Put `first` back into its rightful slot.
    if cfg.video {
        video_opt = Some(first);
    } else if cfg.audio {
        audio_opt = Some(first);
    } else {
        ctrl_opt = Some(first);
    }

    if shared.stop.load(Ordering::Relaxed) {
        return Ok("已停止".into());
    }

    if let Some(vs) = &video_opt {
        if let Ok(c) = vs.try_clone() {
            *shared.video_sock.lock().unwrap() = Some(c);
        }
    }
    if let Some(as_) = &audio_opt {
        if let Ok(c) = as_.try_clone() {
            *shared.audio_sock.lock().unwrap() = Some(c);
        }
    }
    let ctrl_stream = ctrl_opt.take().ok_or_else(|| anyhow::anyhow!("缺少控制通道"))?;
    if let Ok(c) = ctrl_stream.try_clone() {
        *shared.ctrl_sock.lock().unwrap() = Some(c);
    }

    let _ = ev_tx.send(MirrorEvent::Connected { device_name: device_name.clone() });
    let _ = ev_tx.send(MirrorEvent::Log(format!("scrcpy 已连接设备: {}", device_name)));
    ctx.request_repaint();

    if let Some(vs) = video_opt.take() {
        let sh = shared.clone();
        let tx = ev_tx.clone();
        let cx = ctx.clone();
        std::thread::spawn(move || run_video_reader(vs, sh, tx, cx));
    }
    if let Some(as_) = audio_opt.take() {
        let sh = shared.clone();
        let tx = ev_tx.clone();
        std::thread::spawn(move || run_audio_reader(as_, sh, tx));
    }

    let ctrl_write = ctrl_stream.try_clone()?;
    let stop_w = shared.stop.clone();
    let tx_w = ev_tx.clone();
    std::thread::spawn(move || run_control_writer(ctrl_write, cmd_rx, stop_w, tx_w));

    let stop_r = shared.stop.clone();
    let tx_r = ev_tx.clone();
    let cx_r = ctx.clone();
    std::thread::spawn(move || run_control_reader(ctrl_stream, stop_r, tx_r, cx_r));

    while !shared.stop.load(Ordering::Relaxed) {
        let exited = {
            let mut g = shared.child.lock().unwrap_or_else(|e| e.into_inner());
            match g.as_mut() {
                Some(c) => matches!(c.try_wait(), Ok(Some(_))),
                None => false,
            }
        };
        if exited {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    if shared.stop.load(Ordering::Relaxed) {
        Ok("已停止".into())
    } else {
        Ok("scrcpy-server 已结束运行".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_touch_bytes_layout() {
        // ControlMessageReader: type(1) action(1) pointerId(8) x(4) y(4) sw(2) sh(2) pressure(2) actionButton(4) buttons(4) = 32
        let b = encode_touch(ACTION_DOWN, 0, 120, 640, 498, 1080);
        assert_eq!(b.len(), 32);
        assert_eq!(b[0], 2);
        assert_eq!(b[1], 0);
        assert_eq!(&b[10..14], &120i32.to_be_bytes());
        assert_eq!(&b[14..18], &640i32.to_be_bytes());
        assert_eq!(&b[18..20], &498u16.to_be_bytes());
        assert_eq!(&b[20..22], &1080u16.to_be_bytes());
        assert_eq!(&b[22..24], &[0xff, 0xff]);
        let up = encode_touch(ACTION_UP, 0, 120, 640, 498, 1080);
        assert_eq!(&up[22..24], &[0x00, 0x00]);
    }

    #[test]
    fn test_key_and_scroll_lengths() {
        assert_eq!(encode_keycode(ACTION_DOWN, KEY_HOME, 0, 0).len(), 14);
        let s = encode_scroll(10, 20, 1080, 2400, 1.0);
        assert_eq!(s.len(), 21);
        assert_eq!(s[0], 3);
        // hscroll/16=0 -> 0; vscroll/16=1/16 -> ~0.0625 fixed point
        assert_eq!(&s[13..15], &[0, 0]);
        assert_eq!(i16::from_be_bytes([s[15], s[16]]), (0.0625 * 32767.0) as i16);
    }

    #[test]
    fn test_clipboard_and_text_limits() {
        let s = "中文abc".repeat(200);
        let b = encode_text(&s);
        let len = u32::from_be_bytes([b[1], b[2], b[3], b[4]]) as usize;
        assert!(len <= 300);
        assert_eq!(b.len(), 5 + len);
        let cb = encode_set_clipboard("hi", false, 7);
        assert_eq!(cb[0], 9);
        assert_eq!(cb[9], 0);
        assert_eq!(cb.len(), 14 + 2);
    }
}
