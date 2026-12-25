use crate::model::{join_remote, AppEntry, DeviceEntry, RemoteFile, TransferProgress};
use anyhow::{anyhow, bail, Context, Result};
use crossbeam_channel::Sender;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const ADB_EXE: &[u8] = include_bytes!("../vendor/platform-tools/adb.exe");
const ADB_API: &[u8] = include_bytes!("../vendor/platform-tools/AdbWinApi.dll");
const ADB_USB: &[u8] = include_bytes!("../vendor/platform-tools/AdbWinUsbApi.dll");
pub const SCRCPY_SERVER_BYTES: &[u8] = include_bytes!("../vendor/scrcpy-server-v5.2");
const RUNTIME_REV: &str = "v2-platform37.0.4-scrcpy5.2";

#[derive(Clone)]
pub struct Runtime {
    pub dir: PathBuf,
    pub adb: PathBuf,
    pub server_jar: PathBuf,
}

impl Runtime {
    pub fn ensure_extracted() -> Result<Self> {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("HandShakerRust");
        let dir = base.join(RUNTIME_REV);
        let pt_dir = dir.join("platform-tools");
        std::fs::create_dir_all(&pt_dir)?;
        let files = [
            (pt_dir.join("adb.exe"), ADB_EXE),
            (pt_dir.join("AdbWinApi.dll"), ADB_API),
            (pt_dir.join("AdbWinUsbApi.dll"), ADB_USB),
            (dir.join("scrcpy-server-v5.2.jar"), SCRCPY_SERVER_BYTES),
        ];
        for (p, bytes) in &files {
            let need_write = match std::fs::metadata(p) {
                Ok(m) => m.len() != bytes.len() as u64,
                Err(_) => true,
            };
            if need_write {
                let tmp = p.with_extension("tmp");
                std::fs::write(&tmp, bytes)?;
                std::fs::rename(&tmp, p).or_else(|_| {
                    std::fs::write(p, bytes)
                })?;
            }
        }
        Ok(Self {
            server_jar: dir.join("scrcpy-server-v5.2.jar"),
            adb: pt_dir.join("adb.exe"),
            dir,
        })
    }

    fn state_dir(&self) -> PathBuf {
        self.dir.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| self.dir.clone())
    }

    pub fn known_wireless(&self) -> Vec<String> {
        let base = self.state_dir();
        let path = base.join("known_wireless.txt");
        if !path.is_file() {
            let legacy = base.join("v1-platform37-scrcpy5.2").join("known_wireless.txt");
            if let Ok(content) = std::fs::read_to_string(&legacy) {
                let _ = std::fs::write(&path, &content);
            }
        }
        std::fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub fn add_known_wireless(&self, addr: &str) {
        let mut list = self.known_wireless();
        if !list.iter().any(|a| a == addr) {
            list.push(addr.to_string());
            let _ = std::fs::write(self.state_dir().join("known_wireless.txt"), list.join("\n"));
        }
    }

    pub fn cache_dir(&self) -> PathBuf {
        let p = self.state_dir().join("cache");
        let _ = std::fs::create_dir_all(&p);
        p
    }

    pub fn base_command(&self) -> Command {
        let mut c = Command::new(&self.adb);
        c.stdin(Stdio::null());
        c.stdout(Stdio::piped());
        c.stderr(Stdio::piped());
        #[cfg(windows)]
        c.creation_flags(CREATE_NO_WINDOW);
        c
    }

    pub fn start_server(&self) {
        let _ = self.base_command().arg("start-server").output();
    }

    pub fn command_serial(&self, serial: &str) -> Command {
        let mut c = self.base_command();
        c.args(["-s", serial]);
        c
    }

    pub fn devices(&self) -> Vec<DeviceEntry> {
        self.start_server();
        let out = match self.base_command().arg("devices").arg("-l").output() {
            Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
            Err(_) => return Vec::new(),
        };
        parse_devices(&out)
    }

    pub fn connect(&self, addr: &str) -> Result<String> {
        let out = self
            .base_command()
            .args(["connect", addr.trim()])
            .output()
            .context("执行 adb connect 失败")?;
        let s = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if s.contains("cannot") || s.contains("failed") || s.contains("refused") || !out.status.success() {
            bail!("{}", s.trim());
        }
        Ok(s.trim().to_string())
    }

    pub fn disconnect(&self, addr: &str) {
        let _ = self.base_command().args(["disconnect", addr]).output();
    }

    pub fn shell_raw(&self, serial: &str, script: &str) -> Result<Vec<u8>> {
        let out = self
            .command_serial(serial)
            .arg("shell")
            .arg(script)
            .output()
            .context("adb shell 执行失败")?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).into_owned();
            if !err.trim().is_empty() {
                bail!("{}", err.trim());
            }
        }
        Ok(out.stdout)
    }

    pub fn shell_str(&self, serial: &str, script: &str) -> Result<String> {
        let raw = self.shell_raw(serial, script)?;
        Ok(String::from_utf8_lossy(&raw).replace("\r\n", "\n"))
    }

    pub fn exec_out(&self, serial: &str, args: &[&str]) -> Result<Vec<u8>> {
        let out = self
            .command_serial(serial)
            .arg("exec-out")
            .args(args)
            .output()
            .context("adb exec-out 失败")?;
        if !out.status.success() {
            bail!("adb exec-out 返回错误: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(out.stdout)
    }

    pub fn pull_bytes(&self, serial: &str, remote: &str) -> Result<Vec<u8>> {
        let script = format!("cat {}", sh_quote(remote));
        let out = self
            .command_serial(serial)
            .arg("exec-out")
            .arg(script)
            .output()?;
        if !out.status.success() || out.stdout.is_empty() {
            bail!("无法读取手机文件: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(out.stdout)
    }

    pub fn list_dir(&self, serial: &str, dir: &str) -> Result<Vec<RemoteFile>> {
        let q = sh_quote(dir);
        let script = format!(
            "cd {q} 2>/dev/null && {{ stat -L -c '%s|%Y|%f|%n' -- .* * 2>/dev/null || true; }}"
        );
        let text = self.shell_str(serial, &script)?;
        let mut files = Vec::new();
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            if let Some((rel, size, mtime, is_dir)) = parse_stat_line(line) {
                let name = rel.strip_prefix("./").unwrap_or(&rel).to_string();
                if name.is_empty() || name == "." || name == ".." {
                    continue;
                }
                files.push(RemoteFile {
                    path: join_remote(dir, &name),
                    name,
                    is_dir,
                    size,
                    mtime_secs: mtime,
                    duration_ms: None,
                });
            }
        }
        Ok(files)
    }

    pub fn media_query(&self, serial: &str, kind: MediaKind) -> Result<Vec<RemoteFile>> {
        let (path_seg, proj) = match kind {
            MediaKind::Image => ("images/media", "_data:_size:date_modified:datetaken"),
            MediaKind::Video => ("video/media", "_data:_size:date_modified:duration"),
            MediaKind::Audio => ("audio/media", "_data:_size:date_modified:duration"),
        };
        let script = format!(
            "content query --uri content://media/external/{path_seg} --projection {proj} 2>/dev/null"
        );
        let text = self.shell_str(serial, &script)?;
        let mut out = Vec::new();
        for line in text.lines() {
            if let Some(f) = parse_media_row(line.trim_end_matches('\r')) {
                out.push(f);
            }
        }
        Ok(out)
    }

    pub fn df_sdcard(&self, serial: &str) -> Result<(u64, u64, u64)> {
        let text = self.shell_str(serial, "df -k /sdcard | tail -n 1")?;
        parse_df(&text).ok_or_else(|| anyhow!("解析存储空间失败: {}", text.trim()))
    }

    pub fn battery(&self, serial: &str) -> (i32, bool) {
        if let Ok(s) = self.shell_str(serial, "dumpsys battery") {
            let mut level = -1;
            let mut charging = false;
            for line in s.lines() {
                let l = line.trim();
                if let Some(v) = l.strip_prefix("level:") {
                    level = v.trim().parse().unwrap_or(-1);
                }
                if l.starts_with("status:") && l.contains('2') {
                    charging = true;
                }
                if l.contains("powered: true") {
                    charging = true;
                }
            }
            (level, charging)
        } else {
            (-1, false)
        }
    }

    pub fn scan_media(&self, serial: &str, paths: &[String]) {
        for chunk in paths.chunks(40) {
            let mut cmd = format!("am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE");
            for p in chunk {
                let uri = format!("file://{}", p.replace(' ', "%20"));
                cmd.push_str(&format!(" -d {}", sh_quote(&uri)));
            }
            // Android's am only broadcasts to one intent per command; send individually for reliability
            let _ = cmd;
            for p in chunk {
                let uri = format!("file://{}", p.replace(' ', "%20"));
                let s = format!(
                    "am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d {} >/dev/null 2>&1",
                    sh_quote(&uri)
                );
                let _ = self.shell_raw(serial, &s);
            }
        }
    }

    pub fn list_apps(&self, serial: &str) -> Result<Vec<AppEntry>> {
        let s = self.shell_str(serial, "pm list packages -3 -f 2>/dev/null")?;
        let mut apps = Vec::new();
        for line in s.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("package:") {
                if let Some((apk, pkg)) = rest.rsplit_once('=') {
                    apps.push(AppEntry {
                        package: pkg.to_string(),
                        apk_path: apk.to_string(),
                        version: String::new(),
                    });
                } else {
                    apps.push(AppEntry {
                        package: rest.to_string(),
                        apk_path: String::new(),
                        version: String::new(),
                    });
                }
            }
        }
        // Batch query versionName using dumpsys package (chunks keep shell arg length bounded)
        for chunk in apps.chunks_mut(25) {
            let mut cmd = String::from("dumpsys package");
            for a in chunk.iter() {
                cmd.push(' ');
                cmd.push_str(&sh_quote(&a.package));
            }
            cmd.push_str(" 2>/dev/null | grep -E 'Package \\[|versionName='");
            if let Ok(out) = self.shell_str(serial, &cmd) {
                let map = parse_package_versions(&out);
                for a in chunk.iter_mut() {
                    if let Some(v) = map.get(&a.package) {
                        a.version = v.clone();
                    }
                }
            }
        }
        apps.sort_by(|a, b| a.package.to_lowercase().cmp(&b.package.to_lowercase()));
        Ok(apps)
    }

    pub fn pull_one(&self, serial: &str, remote: &str, local: &Path) -> Result<()> {
        if let Some(parent) = local.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut cmd = self.command_serial(serial);
        cmd.args(["pull", remote]).arg(local);
        run_transfer_command(cmd, &local.to_string_lossy(), None, None, &AtomicBool::new(false))
    }

    pub fn push_one(&self, serial: &str, local: &Path, remote: &str) -> Result<()> {
        let mut cmd = self.command_serial(serial);
        cmd.arg("push").arg(local).arg(remote);
        let label = local
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into());
        run_transfer_command(cmd, &label, None, None, &AtomicBool::new(false))
    }

    /// Copy (`cut = false`) or move (`cut = true`) files/folders into `target_dir` on the phone
    /// itself using `cp -r` / `mv` (no data pulled to PC), renaming duplicates automatically
    /// instead of overwriting and refusing to nest a folder into itself.
    pub fn paste_files(&self, serial: &str, sources: &[RemoteFile], target_dir: &str, cut: bool) -> Result<(usize, usize)> {
        let target_clean = target_dir.trim_end_matches('/');
        let target_clean = if target_clean.is_empty() { "/" } else { target_clean };
        let src_paths: Vec<String> = sources.iter().map(|f| f.path.clone()).collect();
        let eligible: Vec<&RemoteFile> = sources
            .iter()
            .filter(|f| {
                if !f.is_dir {
                    return true;
                }
                is_valid_paste_target(&[f.path.clone()], target_clean)
            })
            .collect();
        if eligible.is_empty() {
            bail!("不能把文件夹移动或复制到它自己或其子文件夹内");
        }

        let _ = self.shell_raw(serial, &format!("mkdir -p {}", sh_quote(target_clean)));
        let existing = self
            .list_dir(serial, target_clean)
            .map(|v| v.into_iter().map(|f| f.name).collect::<std::collections::HashSet<String>>())
            .unwrap_or_default();
        let mut used = existing;
        let mut plan: Vec<(String, String, bool)> = Vec::new();
        for f in &eligible {
            let uniq = unique_dest_name(&mut used, &f.name);
            let dst = join_remote_path(target_clean, &uniq);
            let is_same = f.path == dst || parent_path_of(&f.path) == target_clean && uniq == f.name;
            if is_same {
                continue;
            }
            plan.push((f.path.clone(), dst, f.is_dir));
        }
        if plan.is_empty() {
            bail!("源位置与目标位置相同，没有需要粘贴的文件");
        }

        let op = if cut { "mv" } else { "cp -r" };
        let mut ok_count = 0usize;
        for chunk in plan.chunks(20) {
            let mut script = String::new();
            for (idx, (src, dst, _)) in chunk.iter().enumerate() {
                let cmd = format!(
                    "({} {} {} 2>/dev/null && echo PB_OK_{} || echo PB_FAIL_{}); ",
                    op,
                    sh_quote(src),
                    sh_quote(dst),
                    idx,
                    idx
                );
                script.push_str(&cmd);
            }
            let out = self.shell_str(serial, &script)?;
            for idx in 0..chunk.len() {
                if out.lines().any(|l| l.trim() == format!("PB_OK_{}", idx)) {
                    ok_count += 1;
                }
            }
        }

        let media_paths: Vec<String> = plan.iter().flat_map(|(s, d, _)| vec![s.clone(), d.clone()]).collect();
        self.scan_media(serial, &media_paths);
        Ok((ok_count, eligible.len()))
    }
}

pub fn join_remote_path(dir: &str, name: &str) -> String {
    let d = dir.trim_end_matches('/');
    if d.is_empty() { format!("/{}", name) } else { format!("{}/{}", d, name) }
}

pub fn parent_path_of(path: &str) -> String {
    let p = path.trim_end_matches('/');
    match p.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => p[..i].to_string(),
    }
}

/// Generates a non-colliding destination basename using Windows-style `name (N).ext` numbering.
pub fn unique_dest_name(used: &mut std::collections::HashSet<String>, name: &str) -> String {
    if !used.contains(name) {
        used.insert(name.to_string());
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(idx) if idx > 0 => (&name[..idx], &name[idx + 1..]),
        _ => (name, ""),
    };
    for n in 1..10_000 {
        let candidate = if ext.is_empty() {
            format!("{} ({})", stem, n)
        } else {
            format!("{} ({}).{}", stem, n, ext)
        };
        if !used.contains(&candidate) {
            used.insert(candidate.clone());
            return candidate;
        }
    }
    format!("{}_{}", name, HandShakerTs::now_ms())
}

struct HandShakerTs;
impl HandShakerTs {
    fn now_ms() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(1)
    }
}

/// Returns false if `target_dir` is equal to or inside any directory in `sources`.
pub fn is_valid_paste_target(sources: &[String], target_dir: &str) -> bool {
    let t = target_dir.trim_end_matches('/');
    for s in sources {
        let sc = s.trim_end_matches('/');
        if sc.is_empty() || t.is_empty() {
            continue;
        }
        if t == sc || t.starts_with(&format!("{}/", sc)) {
            return false;
        }
    }
    true
}

fn run_transfer_command(
    mut cmd: Command,
    label: &str,
    done: Option<usize>,
    total: Option<usize>,
    cancel: &AtomicBool,
) -> Result<()> {
    run_transfer_inner(cmd, label, done, total, cancel)
}

fn run_transfer_inner(
    mut cmd: Command,
    label: &str,
    done: Option<usize>,
    total: Option<usize>,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut child = cmd.spawn().context("无法启动 adb 传输进程")?;
    let mut stderr = child.stderr.take().context("无法读取 adb stderr")?;
    let label_owned = label.to_string();
    let reader_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });
    let mut stdout = child.stdout.take();
    if let Some(ref mut so) = stdout {
        let _ = std::io::copy(so, &mut std::io::sink());
    }
    let mut pct = 0f32;
    let mut tick = 0u32;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            bail!("传输已取消");
        }
        match child.try_wait()? {
            Some(status) => {
                let err_text = reader_handle.join().unwrap_or_default();
                if status.success() {
                    return Ok(());
                }
                bail!(
                    "adb 传输失败 ({}): {}",
                    status,
                    err_text.lines().last().unwrap_or("").trim()
                );
            }
            None => {
                std::thread::sleep(Duration::from_millis(200));
                tick += 1;
                pct = ((tick % 10) as f32) * 10.0;
                let _ = (&label_owned, pct, done, total);
            }
        }
    }
}

pub fn spawn_pull_batch(
    rt: &Runtime,
    serial: &str,
    files: Vec<(String, String, bool)>,
    dest_dir: PathBuf,
    cancel: Arc<AtomicBool>,
    tx: Sender<TransferProgress>,
) {
    let rt = rt.clone();
    let serial = serial.to_string();
    std::thread::spawn(move || {
        let total = files.len();
        for (i, (remote, name, is_dir)) in files.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let local = dest_dir.join(sanitize_filename(name));
            let mut cmd = rt.command_serial(&serial);
            cmd.args(["pull", remote]).arg(&local);
            let label = format!("导出 {} ({}/{})", name, i + 1, total);
            let res = run_transfer_command(cmd, &label, Some(i), Some(total), &cancel);
            let _ = is_dir;
            let _ = tx.send(TransferProgress {
                label: if res.is_ok() { label } else { format!("导出失败: {}", name) },
                done: i + 1,
                total,
                current_pct: if res.is_ok() { 100.0 } else { 0.0 },
            });
        }
    });
}

pub fn spawn_push_batch(
    rt: &Runtime,
    serial: &str,
    local_files: Vec<PathBuf>,
    remote_dir: &str,
    cancel: Arc<AtomicBool>,
    tx: Sender<TransferProgress>,
    on_done_paths: Sender<Vec<String>>,
) {
    let rt = rt.clone();
    let serial = serial.to_string();
    let remote_dir = remote_dir.to_string();
    std::thread::spawn(move || {
        let total = local_files.len();
        let mut pushed = Vec::new();
        for (i, local) in local_files.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let name = local
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let remote = join_remote(&remote_dir, &name);
            let mut cmd = rt.command_serial(&serial);
            cmd.arg("push").arg(local).arg(&remote);
            let label = format!("导入 {} ({}/{})", name, i + 1, total);
            let res = run_transfer_command(cmd, &label, Some(i), Some(total), &cancel);
            if res.is_ok() {
                pushed.push(remote);
            }
            let _ = tx.send(TransferProgress {
                label: if res.is_ok() { label } else { format!("导入失败: {}", name) },
                done: i + 1,
                total,
                current_pct: if res.is_ok() { 100.0 } else { 0.0 },
            });
        }
        if !pushed.is_empty() {
            rt.scan_media(&serial, &pushed);
        }
        let _ = on_done_paths.send(pushed);
    });
}

pub fn sanitize_filename(name: &str) -> String {
    name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
}

pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub fn parse_devices(out: &str) -> Vec<DeviceEntry> {
    let mut v = Vec::new();
    for line in out.lines() {
        let l = line.trim_end_matches('\r');
        if l.is_empty() || l.starts_with("List of devices") || l.starts_with('*') {
            continue;
        }
        let mut parts = l.split_whitespace();
        let serial = match parts.next() {
            Some(s) => s.to_string(),
            None => continue,
        };
        let state = parts.next().unwrap_or("unknown").to_string();
        let mut model = String::new();
        let mut product = String::new();
        for tok in parts {
            if let Some(m) = tok.strip_prefix("model:") {
                model = m.replace('_', " ");
            } else if let Some(p) = tok.strip_prefix("product:") {
                product = p.to_string();
            }
        }
        let is_wireless = serial.contains(':');
        v.push(DeviceEntry {
            serial,
            state,
            model,
            product,
            is_wireless,
        });
    }
    v
}

pub fn parse_stat_line(line: &str) -> Option<(String, u64, i64, bool)> {
    let mut parts = line.splitn(4, '|');
    let size: u64 = parts.next()?.trim().parse().ok()?;
    let mtime: i64 = parts.next()?.trim().parse().ok()?;
    let kind = parts.next()?.trim();
    let name = parts.next()?.to_string();
    let is_dir = match kind {
        "d" => true,
        "f" => false,
        hex => u32::from_str_radix(hex, 16).map(|m| (m & 0o170000) == 0o040000).unwrap_or(false),
    };
    Some((name, size, mtime, is_dir))
}

fn parse_key_values(body: &str) -> HashMap<&'static str, String> {
    const KEYS: [&str; 5] = ["_data", "_size", "date_modified", "duration", "datetaken"];
    let mut markers: Vec<(usize, usize, &'static str)> = Vec::new();
    for k in KEYS {
        let needle = format!(", {}=", k);
        let mut start = 0;
        while let Some(idx) = body[start..].find(&needle) {
            let pos = start + idx + 2;
            markers.push((pos, k.len() + 1, k));
            start = pos + k.len() + 1;
        }
        let start_needle = format!("{}=", k);
        if body.starts_with(&start_needle) {
            markers.push((0, k.len() + 1, k));
        }
    }
    markers.sort_by_key(|m| m.0);
    let mut map = HashMap::new();
    for (i, (pos, skip, key)) in markers.iter().enumerate() {
        let val_start = pos + skip;
        let val_end = markers
            .get(i + 1)
            .map(|m| {
                if m.0 == 0 {
                    0
                } else {
                    // strip preceding ", "
                    m.0.saturating_sub(2)
                }
            })
            .unwrap_or(body.len());
        if val_end >= val_start {
            map.insert(*key, body[val_start..val_end].to_string());
        }
    }
    map
}

pub fn parse_media_row(line: &str) -> Option<RemoteFile> {
    let s = line.strip_prefix("Row: ")?;
    let sp = s.find(' ')?;
    let body = s[sp + 1..].trim_start();
    let kv = parse_key_values(body);
    let path = kv.get("_data")?.clone();
    if path.is_empty() {
        return None;
    }
    let size = kv.get("_size").and_then(|v| v.parse().ok()).unwrap_or(0);
    let date_modified = kv.get("date_modified").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let taken_ms = kv.get("datetaken").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let mtime = if (946_684_800_000..4_102_444_800_000).contains(&taken_ms) {
        taken_ms / 1000
    } else {
        date_modified
    };
    let duration_ms = kv.get("duration").and_then(|v| v.parse().ok());
    let name = path.rsplit('/').next().unwrap_or(&path).to_string();
    Some(RemoteFile {
        path,
        name,
        is_dir: false,
        size,
        mtime_secs: mtime,
        duration_ms,
    })
}

pub fn parse_df(line: &str) -> Option<(u64, u64, u64)> {
    let t: Vec<&str> = line.split_whitespace().collect();
    if t.len() < 4 {
        return None;
    }
    let total: u64 = t[1].parse().ok()?;
    let used: u64 = t[2].parse().ok()?;
    let avail: u64 = t[3].parse().ok()?;
    Some((total * 1024, used * 1024, avail * 1024))
}

fn parse_package_versions(out: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut cur: Option<String> = None;
    for line in out.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Package [") {
            if let Some(end) = rest.find(']') {
                cur = Some(rest[..end].to_string());
            }
        } else if let Some(v) = l.strip_prefix("versionName=") {
            if let Some(pkg) = &cur {
                map.entry(pkg.clone()).or_insert_with(|| v.trim().to_string());
            }
        }
    }
    map
}

#[cfg(windows)]
pub fn open_local_file(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_devices() {
        let s = "List of devices attached\n192.168.123.102:5555   device product:flashlmdd model:LM_V500 device:flashlmdd transport_id:1\n\nemulator-5554 unauthorized usb:1\n";
        let v = parse_devices(s);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].model, "LM V500");
        assert!(v[0].is_wireless);
        assert_eq!(v[1].state, "unauthorized");
    }

    #[test]
    fn test_parse_stat_hex_mode_and_pipe_name() {
        let (n1, s1, _, d1) = parse_stat_line("4096|1733580965|41f8|Alarms").unwrap();
        assert_eq!(n1, "Alarms");
        assert_eq!(s1, 4096);
        assert!(d1);
        let (n2, _, _, d2) = parse_stat_line("2048|1740000000|81a4|a|b 文件.txt").unwrap();
        assert_eq!(n2, "a|b 文件.txt");
        assert!(!d2);
        let (_, _, _, dl) = parse_stat_line("0|1740000000|a1ff|link").unwrap();
        assert!(!dl);
    }

    #[test]
    fn test_parse_stat() {
        let (name, size, mtime, is_dir) = parse_stat_line("12288|1740000000|d|./2000-2009华语100").unwrap();
        assert_eq!(name, "./2000-2009华语100");
        assert_eq!(size, 12288);
        assert!(is_dir);
        assert!(mtime > 0);
    }

    #[test]
    fn test_parse_media_row() {
        let s = "Row: 12 _data=/storage/emulated/0/Pictures/WeiXin/a.jpg, _size=412026, date_modified=1791462666";
        let f = parse_media_row(s).unwrap();
        assert_eq!(f.name, "a.jpg");
        assert_eq!(f.size, 412026);
        assert_eq!(f.mtime_secs, 1791462666);
    }

    #[test]
    fn test_parse_media_row_with_duration() {
        let s = "Row: 0 _data=/storage/emulated/0/Music/歌, 曲.flac, _size=47755426, date_modified=1733580963, duration=245123";
        let f = parse_media_row(s).unwrap();
        assert_eq!(f.name, "歌, 曲.flac");
        assert_eq!(f.duration_ms, Some(245123));
    }

    #[test]
    fn test_parse_media_row_prefers_datetaken() {
        let s = "Row: 3 _data=/sdcard/DCIM/a.jpg, _size=1024, date_modified=1791462666, datetaken=1748000000123";
        let f = parse_media_row(s).unwrap();
        assert_eq!(f.mtime_secs, 1748000000);
        let s2 = "Row: 4 _data=/sdcard/DCIM/b.jpg, datetaken=1748000000123, date_modified=1791462666, _size=1024";
        let f2 = parse_media_row(s2).unwrap();
        assert_eq!(f2.mtime_secs, 1748000000);
        assert_eq!(f2.size, 1024);
    }

    #[test]
    fn test_parse_media_row_datetaken_fallback() {
        let null_row = "Row: 5 _data=/sdcard/Pictures/c.jpg, _size=99, date_modified=1791462666, datetaken=NULL";
        assert_eq!(parse_media_row(null_row).unwrap().mtime_secs, 1791462666);
        let zero_row = "Row: 6 _data=/sdcard/Pictures/d.jpg, _size=99, date_modified=1791462666, datetaken=0";
        assert_eq!(parse_media_row(zero_row).unwrap().mtime_secs, 1791462666);
    }

    #[test]
    fn test_unique_dest_name_and_paste_target() {
        let mut used: std::collections::HashSet<String> = ["笔记.txt".into(), "笔记 (1).txt".into(), ".gitignore".into(), "pic (1).png".into()].into_iter().collect();
        assert_eq!(unique_dest_name(&mut used, "新建.txt"), "新建.txt");
        assert_eq!(unique_dest_name(&mut used, "笔记.txt"), "笔记 (2).txt");
        assert_eq!(unique_dest_name(&mut used, ".gitignore"), ".gitignore (1)");
        assert_eq!(unique_dest_name(&mut used, "pic.png"), "pic.png");
        assert_eq!(unique_dest_name(&mut used, "pic.png"), "pic (2).png");

        assert!(is_valid_paste_target(&["/sdcard/DCIM".into()], "/sdcard/Pictures"));
        assert!(is_valid_paste_target(&["/sdcard/A".into()], "/sdcard/AB"));
        assert!(!is_valid_paste_target(&["/sdcard/A".into()], "/sdcard/A"));
        assert!(!is_valid_paste_target(&["/sdcard/A".into()], "/sdcard/A/sub"));
        assert!(!is_valid_paste_target(&["/sdcard/A/".into()], "/sdcard/A/sub/deep/"));
    }

    #[test]
    fn test_df() {
        assert_eq!(parse_df("/dev/fuse 103015120 68684392 34183272 67% /storage/emulated"), Some((103015120 * 1024, 68684392 * 1024, 34183272 * 1024)));
    }
}
