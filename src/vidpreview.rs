use crate::adb::Runtime;
use crate::model::RemoteFile;
use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const MAX_AUTO_PULL_BYTES: u64 = 96 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mp4VideoInfo {
    pub codec_tag: String,
    pub codec_label: String,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
}

pub fn video_thumb_key(serial: &str, file: &RemoteFile) -> String {
    format!("{}|{}|{}|{}", serial, file.path, file.size, file.mtime_secs)
}

pub fn fnv_hash_str(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn read_be_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_be_u64(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 8).map(|s| u64::from_be_bytes(s.try_into().unwrap()))
}

fn boxes(data: &[u8], start: usize, end: usize) -> Vec<([u8; 4], usize, usize)> {
    let mut out = Vec::new();
    let mut i = start;
    while i + 8 <= end.min(data.len()) {
        let Some(mut sz) = read_be_u32(data, i).map(|v| v as usize) else { break };
        let typ: [u8; 4] = [data[i + 4], data[i + 5], data[i + 6], data[i + 7]];
        let mut hdr = 8usize;
        if sz == 1 {
            let Some(big) = read_be_u64(data, i + 8) else { break };
            if big > end as u64 { break; }
            sz = big as usize;
            hdr = 16;
        } else if sz == 0 {
            sz = end.min(data.len()) - i;
        }
        if sz < hdr || i.saturating_add(sz) > end.min(data.len()) {
            break;
        }
        out.push((typ, i + hdr, i + sz));
        i += sz;
    }
    out
}

fn find_box(data: &[u8], s: usize, e: usize, want: &[u8; 4]) -> Option<(usize, usize)> {
    boxes(data, s, e).into_iter().find(|(t, _, _)| t == want).map(|(_, a, b)| (a, b))
}

struct VideoTrackTables {
    codec_tag: String,
    width: u32,
    height: u32,
    duration_ms: u64,
    stbl_s: usize,
    stbl_e: usize,
}

fn find_video_trak(data: &[u8]) -> Option<VideoTrackTables> {
    let (ms, me) = find_box(data, 0, data.len(), b"moov")?;
    for (t, ts, te) in boxes(data, ms, me) {
        if &t != b"trak" {
            continue;
        }
        let Some((md_s, md_e)) = find_box(data, ts, te, b"mdia") else { continue };
        let Some((h_s, h_e)) = find_box(data, md_s, md_e, b"hdlr") else { continue };
        if h_e < h_s + 12 || &data[h_s + 8..h_s + 12] != b"vide" {
            continue;
        }
        let Some((tk_s, tk_e)) = find_box(data, ts, te, b"tkhd") else { continue };
        let width = read_be_u32(data, tk_e.saturating_sub(8)).unwrap_or(0) >> 16;
        let height = read_be_u32(data, tk_e.saturating_sub(4)).unwrap_or(0) >> 16;
        let mut duration_ms = 0u64;
        if let Some((mh_s, mh_e)) = find_box(data, md_s, md_e, b"mdhd") {
            if mh_e > mh_s + 32 && data[mh_s] == 1 {
                let rate = read_be_u32(data, mh_s + 20).unwrap_or(1).max(1) as u64;
                let dur = read_be_u64(data, mh_s + 24).unwrap_or(0);
                duration_ms = dur.saturating_mul(1000) / rate;
            } else if mh_e > mh_s + 20 {
                let rate = read_be_u32(data, mh_s + 12).unwrap_or(1).max(1) as u64;
                let dur = read_be_u32(data, mh_s + 16).unwrap_or(0) as u64;
                duration_ms = dur.saturating_mul(1000) / rate;
            }
        }
        let (mn_s, mn_e) = find_box(data, md_s, md_e, b"minf")?;
        let (st_s, st_e) = find_box(data, mn_s, mn_e, b"stbl")?;
        let (ss_s, ss_e) = find_box(data, st_s, st_e, b"stsd")?;
        let first_entry = boxes(data, ss_s + 8, ss_e).into_iter().next();
        let codec_tag = match first_entry {
            Some((tag, _, _)) => String::from_utf8_lossy(&tag).into_owned(),
            None => "video".into(),
        };
        return Some(VideoTrackTables {
            codec_tag,
            width,
            height,
            duration_ms,
            stbl_s: st_s,
            stbl_e: st_e,
        });
    }
    None
}

fn codec_label_for(tag: &str) -> String {
    match tag {
        "avc1" | "avc3" => "H.264".into(),
        "hvc1" | "hev1" => "HEVC (H.265)".into(),
        "av01" => "AV1".into(),
        "mp4v" => "MPEG-4".into(),
        other => format!("编码 {}", other),
    }
}

pub fn parse_mp4_video_info(data: &[u8]) -> Option<Mp4VideoInfo> {
    let vt = find_video_trak(data)?;
    Some(Mp4VideoInfo {
        codec_label: codec_label_for(&vt.codec_tag),
        codec_tag: vt.codec_tag,
        width: vt.width,
        height: vt.height,
        duration_ms: vt.duration_ms,
    })
}

/// Extracts the first sync sample of an MP4 `avc1`/`avc3` video track and converts it to
/// Annex-B byte stream with SPS/PPS prepended, ready for `openh264`.
pub fn extract_first_h264_annexb(data: &[u8]) -> Option<Vec<u8>> {
    let vt = find_video_trak(data)?;
    if vt.codec_tag != "avc1" && vt.codec_tag != "avc3" {
        return None;
    }
    let (ss_s, ss_e) = find_box(data, vt.stbl_s, vt.stbl_e, b"stsd")?;
    let mut avc_cfg: Option<(usize, Vec<Vec<u8>>, Vec<Vec<u8>>)> = None;
    for (tag, es, ee) in boxes(data, ss_s + 8, ss_e) {
        if tag != *b"avc1" && tag != *b"avc3" {
            continue;
        }
        let Some((ac_s, ac_e)) = find_box(data, es + 78, ee, b"avcC") else { continue };
        if ac_e < ac_s + 7 {
            continue;
        }
        let body = &data[ac_s..ac_e];
        let nal_len = ((body[4] & 0x03) as usize) + 1;
        let num_sps = (body[5] & 0x1f) as usize;
        let mut pos = 6usize;
        let mut sps = Vec::new();
        for _ in 0..num_sps {
            if pos + 2 > body.len() { return None; }
            let l = u16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
            pos += 2;
            let end = pos.checked_add(l)?;
            if end > body.len() { return None; }
            sps.push(body[pos..end].to_vec());
            pos = end;
        }
        if pos >= body.len() { continue; }
        let num_pps = body[pos] as usize;
        pos += 1;
        let mut pps = Vec::new();
        for _ in 0..num_pps {
            if pos + 2 > body.len() { return None; }
            let l = u16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
            pos += 2;
            let end = pos.checked_add(l)?;
            if end > body.len() { return None; }
            pps.push(body[pos..end].to_vec());
            pos = end;
        }
        avc_cfg = Some((nal_len, sps, pps));
        break;
    }
    let (nal_len, sps, pps) = avc_cfg?;

    let first_sync: u32 = match find_box(data, vt.stbl_s, vt.stbl_e, b"stss") {
        Some((s, e)) if e >= s + 12 => {
            let cnt = read_be_u32(data, s + 4).unwrap_or(0);
            if cnt > 0 {
                read_be_u32(data, s + 8).unwrap_or(1)
            } else {
                1
            }
        }
        _ => 1,
    };
    if first_sync == 0 { return None; }
    let target = (first_sync - 1) as usize;

    let (sz_s, sz_e) = find_box(data, vt.stbl_s, vt.stbl_e, b"stsz")?;
    let fixed_size = read_be_u32(data, sz_s + 4).unwrap_or(0) as usize;
    let sample_count = read_be_u32(data, sz_s + 8).unwrap_or(0) as usize;
    if target >= sample_count { return None; }
    let mut sizes = Vec::with_capacity(sample_count.min(1_000_000));
    if fixed_size != 0 {
        sizes.resize(sample_count, fixed_size);
    } else {
        for i in 0..sample_count {
            sizes.push(read_be_u32(data, sz_s + 12 + 4 * i)? as usize);
        }
    }

    let (stc_s, stc_e) = find_box(data, vt.stbl_s, vt.stbl_e, b"stco")
        .or_else(|| find_box(data, vt.stbl_s, vt.stbl_e, b"co64"))?;
    let is_64 = data.get(stc_s.wrapping_sub(4)..stc_s) == Some(&b"co64"[..]);
    let n_chunks = read_be_u32(data, stc_s + 4).unwrap_or(0) as usize;
    let mut chunk_offsets = Vec::with_capacity(n_chunks);
    for i in 0..n_chunks {
        if is_64 {
            chunk_offsets.push(read_be_u64(data, stc_s + 8 + 8 * i)? as usize);
        } else {
            chunk_offsets.push(read_be_u32(data, stc_s + 8 + 4 * i)? as usize);
        }
    }

    let (sc_s, sc_e) = find_box(data, vt.stbl_s, vt.stbl_e, b"stsc")?;
    let n_sc = read_be_u32(data, sc_s + 4).unwrap_or(0) as usize;
    let mut stsc_rows = Vec::with_capacity(n_sc);
    for i in 0..n_sc {
        let o = sc_s + 8 + 12 * i;
        stsc_rows.push((
            read_be_u32(data, o)? as usize,
            read_be_u32(data, o + 4)? as usize,
        ));
    }
    if stsc_rows.is_empty() { return None; }

    let mut cum_samples = 0usize;
    for (ci, &coff) in chunk_offsets.iter().enumerate() {
        let chunk_no = ci + 1;
        let mut ent = stsc_rows[0];
        for &row in &stsc_rows {
            if row.0 <= chunk_no { ent = row; } else { break; }
        }
        let spc = ent.1;
        if spc == 0 { continue; }
        if cum_samples <= target && target < cum_samples + spc {
            let idx_in_chunk = target - cum_samples;
            let mut off = coff;
            for k in 0..idx_in_chunk {
                off += sizes[cum_samples + k];
            }
            let sample_end = off.checked_add(sizes[target])?;
            let sample = data.get(off..sample_end)?;
            let mut out = Vec::with_capacity(sample.len() + sps.iter().map(|s| s.len() + 4).sum::<usize>() + pps.iter().map(|p| p.len() + 4).sum::<usize>() + 64);
            for s in &sps {
                out.extend_from_slice(&[0, 0, 0, 1]);
                out.extend_from_slice(s);
            }
            for p in &pps {
                out.extend_from_slice(&[0, 0, 0, 1]);
                out.extend_from_slice(p);
            }
            let mut p = 0usize;
            while p + nal_len <= sample.len() {
                let n = match nal_len {
                    1 => sample[p] as usize,
                    2 => u16::from_be_bytes([sample[p], sample[p + 1]]) as usize,
                    _ => read_be_u32(sample, p)? as usize,
                };
                p += nal_len;
                if n == 0 { continue; }
                let nend = p.checked_add(n)?;
                if nend > sample.len() { return None; }
                out.extend_from_slice(&[0, 0, 0, 1]);
                out.extend_from_slice(&sample[p..nend]);
                p = nend;
            }
            return if out.len() > 8 { Some(out) } else { None };
        }
        cum_samples += spc;
    }
    None
}

pub fn decode_annex_b_rgb(annex_b: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut dec = Decoder::new().ok()?;
    if let Ok(Some(yuv)) = dec.decode(annex_b) {
        let (w, h) = yuv.dimensions();
        if w > 0 && h > 0 {
            let mut rgb = vec![0u8; w * h * 3];
            yuv.write_rgb8(&mut rgb);
            return Some((w as u32, h as u32, rgb));
        }
    }
    // Fallback: SPS/PPS were prepended separately; try re-decoding once on a fresh instance.
    let mut dec2 = Decoder::new().ok()?;
    let yuv = dec2.decode(annex_b).ok().flatten()?;
    let (w, h) = yuv.dimensions();
    if w == 0 || h == 0 { return None; }
    let mut rgb = vec![0u8; w * h * 3];
    yuv.write_rgb8(&mut rgb);
    Some((w as u32, h as u32, rgb))
}

struct Job {
    key: String,
    serial: String,
    path: String,
    ext: String,
    size: u64,
}

pub struct VideoThumbManager {
    cache: HashMap<String, TextureHandle>,
    pub infos: HashMap<String, Mp4VideoInfo>,
    in_flight: Arc<Mutex<HashSet<String>>>,
    failed: Arc<Mutex<HashSet<String>>>,
    job_tx: Sender<Job>,
    res_rx: Receiver<(String, Option<Mp4VideoInfo>, Option<(u32, u32, Vec<u8>)>)>,
    cache_dir: PathBuf,
    local_dir: PathBuf,
}

impl VideoThumbManager {
    pub fn new(ctx: &egui::Context, rt: &Runtime) -> Self {
        let (job_tx, job_rx) = unbounded::<Job>();
        let (res_tx, res_rx) = unbounded::<(String, Option<Mp4VideoInfo>, Option<(u32, u32, Vec<u8>)>)>();
        let in_flight: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
        let failed: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
        let cache_dir = rt.cache_dir().join("video_thumbs_v1");
        let local_dir = rt.cache_dir().join("video_local_cache");
        let _ = std::fs::create_dir_all(&cache_dir);
        let _ = std::fs::create_dir_all(&local_dir);

        for _ in 0..2 {
            let rx = job_rx.clone();
            let tx = res_tx.clone();
            let inflight = in_flight.clone();
            let failed = failed.clone();
            let png_dir = cache_dir.clone();
            let local_dir_c = local_dir.clone();
            let cx = ctx.clone();
            let rt_c = rt.clone();
            std::thread::spawn(move || {
                while let Ok(job) = rx.recv() {
                    let png_file = png_dir.join(format!("{:016x}.png", fnv_hash_str(&job.key)));
                    let ext_clean = if job.ext.is_empty() { "mp4".into() } else { job.ext.clone() };
                    let local_file = local_dir_c.join(format!("{:016x}.{}", fnv_hash_str(&job.key), ext_clean));

                    let mut info: Option<Mp4VideoInfo> = None;
                    let mut rgb_opt: Option<(u32, u32, Vec<u8>)> = None;

                    if local_file.exists() {
                        if let Ok(bytes) = std::fs::read(&local_file) {
                            info = parse_mp4_video_info(&bytes);
                        }
                    }

                    if let Ok(png_bytes) = std::fs::read(&png_file) {
                        if let Ok(img) = image::load_from_memory(&png_bytes) {
                            let rgba = img.to_rgba8();
                            let (w, h) = rgba.dimensions();
                            rgb_opt = Some((w, h, rgba.into_raw()));
                        }
                    } else if job.size <= MAX_AUTO_PULL_BYTES {
                        if local_file.exists() || rt_c.pull_one(&job.serial, &job.path, &local_file).is_ok() {
                            if let Ok(bytes) = std::fs::read(&local_file) {
                                if info.is_none() {
                                    info = parse_mp4_video_info(&bytes);
                                }
                                if let Some(annex) = extract_first_h264_annexb(&bytes) {
                                    if let Some((w, h, rgb)) = decode_annex_b_rgb(&annex) {
                                        if let Some(dimg) = image::RgbImage::from_raw(w, h, rgb) {
                                            let thumb = image::DynamicImage::ImageRgb8(dimg).thumbnail(720, 720);
                                            if let Ok(mut f) = std::fs::File::create(&png_file) {
                                                let _ = thumb.write_to(&mut std::io::BufWriter::new(&mut f), image::ImageFormat::Png);
                                            }
                                            let rgba = thumb.to_rgba8();
                                            let (rw, rh) = rgba.dimensions();
                                            rgb_opt = Some((rw, rh, rgba.into_raw()));
                                        }
                                    }
                                }
                            }
                        }
                    }

                    let final_rgb = rgb_opt;

                    if final_rgb.is_none() && info.is_none() {
                        failed.lock().unwrap_or_else(|e| e.into_inner()).insert(job.key.clone());
                    }
                    inflight.lock().unwrap_or_else(|e| e.into_inner()).remove(&job.key);
                    if tx.send((job.key.clone(), info, final_rgb)).is_err() {
                        break;
                    }
                    cx.request_repaint();
                }
            });
        }

        Self {
            cache: HashMap::new(),
            infos: HashMap::new(),
            in_flight,
            failed,
            job_tx,
            res_rx,
            cache_dir,
            local_dir,
        }
    }

    pub fn drain(&mut self, ctx: &egui::Context) {
        for _ in 0..16 {
            match self.res_rx.try_recv() {
                Ok((key, info, rgb_opt)) => {
                    if let Some(info) = info {
                        self.infos.insert(key.clone(), info);
                    }
                    if let Some((w, h, rgba)) = rgb_opt {
                        if w > 0 && h > 0 && rgba.len() == (w as usize) * (h as usize) * 4 {
                            let ci = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                            let tex = ctx.load_texture(format!("vthumb_{}", key), ci, TextureOptions::LINEAR);
                            self.cache.insert(key, tex);
                        }
                    }
                }
                Err(_) => break,
            }
        }
    }

    pub fn info(&self, serial: &str, file: &RemoteFile) -> Option<Mp4VideoInfo> {
        self.infos.get(&video_thumb_key(serial, file)).cloned()
    }

    pub fn is_loading(&self, serial: &str, file: &RemoteFile) -> bool {
        self.in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&video_thumb_key(serial, file))
    }

    pub fn local_cached_path(&self, rt: &Runtime, serial: &str, file: &RemoteFile) -> PathBuf {
        let key = video_thumb_key(serial, file);
        let ext = if file.extension().is_empty() { "mp4".to_string() } else { file.extension() };
        let _ = &self.local_dir;
        rt.cache_dir().join("video_local_cache").join(format!("{:016x}.{}", fnv_hash_str(&key), ext))
    }

    pub fn get(&mut self, ctx: &egui::Context, rt: &Runtime, serial: &str, file: &RemoteFile) -> Option<TextureHandle> {
        let key = video_thumb_key(serial, file);
        if let Some(t) = self.cache.get(&key) {
            return Some(t.clone());
        }
        let mut inflight = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        let failed = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        if !inflight.contains(&key) && !failed.contains(&key) {
            inflight.insert(key.clone());
            let _ = self.job_tx.send(Job {
                key: key.clone(),
                serial: serial.to_string(),
                path: file.path.clone(),
                ext: file.extension(),
                size: file.size,
            });
        }
        let _ = ctx;
        let _ = rt;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
        v.extend_from_slice(tag);
        v.extend_from_slice(body);
        v
    }

    fn build_synthetic_mp4(codec: &[u8; 4]) -> (Vec<u8>, usize) {
        // ftyp (20 bytes total)
        let ftyp = bx(b"ftyp", b"isom0000isom");
        // stsd with one VisualSampleEntry (78 bytes after header) + avcC/hvcC box
        let mut vse_body = vec![0u8; 78];
        vse_body[24..26].copy_from_slice(&320u16.to_be_bytes()); // sample entry width fields
        let mut avcc_body = vec![1u8, 100, 0, 40, 0xFF, 0xE1];
        let sps = [0x67u8, 0x64, 0x00, 0x28];
        avcc_body.extend_from_slice(&(sps.len() as u16).to_be_bytes());
        avcc_body.extend_from_slice(&sps);
        let pps = [0x68u8, 0xEE];
        avcc_body.push(1);
        avcc_body.extend_from_slice(&(pps.len() as u16).to_be_bytes());
        avcc_body.extend_from_slice(&pps);
        let mut vse_full = vse_body.clone();
        if codec == b"avc1" {
            vse_full.extend_from_slice(&bx(b"avcC", &avcc_body));
        }
        let stsd = {
            let mut b = vec![0u8; 8];
            b.extend_from_slice(&bx(codec, &vse_full));
            bx(b"stsd", &b)
        };
        // tkhd version 0: 88-byte body with width/height as 16.16 fixed at last 8 bytes
        let mut tkhd_body = vec![0u8; 88];
        tkhd_body[80..84].copy_from_slice(&(1280u32 << 16).to_be_bytes());
        tkhd_body[84..88].copy_from_slice(&(720u32 << 16).to_be_bytes());
        let tkhd = bx(b"tkhd", &tkhd_body);
        // mdhd version 0: timescale 1000 duration 5000
        let mut mdhd_body = vec![0u8; 24];
        mdhd_body[12..16].copy_from_slice(&1000u32.to_be_bytes());
        mdhd_body[16..20].copy_from_slice(&5000u32.to_be_bytes());
        let mdhd = bx(b"mdhd", &mdhd_body);
        let mut hdlr_body = vec![0u8; 16];
        hdlr_body[8..12].copy_from_slice(b"vide");
        let hdlr = bx(b"hdlr", &hdlr_body);

        // First sync sample: two length-prefixed NALs: len 3 (0x65 0xAA 0xBB) then len 2 (0x41 0xCC) => 5 + 4 = 9? use 10 bytes: len 4 + len 2 -> 4+2+2=8? Let's build 10 bytes:
        // NAL1: len=3 [0x65, 0x11, 0x22] (5 bytes) + NAL2: len=3 [0x65, 0x33, 0x44] (5 bytes) = 10 bytes
        let sample_bytes = [0, 0, 0, 3, 0x65, 0x11, 0x22, 0, 0, 0, 3, 0x65, 0x33, 0x44]; // 12 bytes
        let s0_len = sample_bytes.len() as u32; // 12
        let s1_len: u32 = 8;
        let s2_len: u32 = 8;
        let mdat_payload_len = (s0_len + s1_len + s2_len) as usize;

        let mut stsz_body = vec![0u8; 8]; // version/flags (4) + sample_size=0 (4)
        stsz_body.extend_from_slice(&3u32.to_be_bytes()); // sample_count = 3
        stsz_body.extend_from_slice(&s0_len.to_be_bytes());
        stsz_body.extend_from_slice(&s1_len.to_be_bytes());
        stsz_body.extend_from_slice(&s2_len.to_be_bytes());
        let stsz = bx(b"stsz", &stsz_body);

        let mut stss_body = vec![0u8; 8];
        stss_body[4..8].copy_from_slice(&1u32.to_be_bytes());
        stss_body.extend_from_slice(&1u32.to_be_bytes()); // sync sample 1 (1-based)
        let stss = bx(b"stss", &stss_body);

        // stsc: 1 entry: first_chunk 1, samples_per_chunk 2, desc 1
        let mut stsc_body = vec![0u8; 4];
        stsc_body.extend_from_slice(&1u32.to_be_bytes()); // entry_count 1 (total 8 before row)
        stsc_body.extend_from_slice(&1u32.to_be_bytes());
        stsc_body.extend_from_slice(&2u32.to_be_bytes());
        stsc_body.extend_from_slice(&1u32.to_be_bytes());
        let stsc = bx(b"stsc", &stsc_body);

        // Build once with placeholder stco to measure sizes
        let make_moov = |chunk_off: u32| -> Vec<u8> {
            let mut stco_b = vec![0u8; 4];
            stco_b.extend_from_slice(&1u32.to_be_bytes());
            stco_b.extend_from_slice(&chunk_off.to_be_bytes());
            let stco = bx(b"stco", &stco_b);
            let stbl = bx(b"stbl", &[stsd.clone(), stts_dummy(), stss.clone(), stsc.clone(), stsz.clone(), stco].concat());
            let minf = bx(b"minf", &stbl);
            let mdia = bx(b"mdia", &[mdhd.clone(), hdlr.clone(), minf].concat());
            bx(b"moov", &bx(b"trak", &[tkhd.clone(), mdia].concat()))
        };
        let moov0 = make_moov(0);
        let mdat_hdr = 8usize;
        let mdat_body_off = ftyp.len() + moov0.len() + mdat_hdr;
        let moov = make_moov(mdat_body_off as u32);
        assert_eq!(moov.len(), moov0.len());
        let mut mdat_b = vec![0u8; mdat_payload_len];
        mdat_b[..sample_bytes.len()].copy_from_slice(&sample_bytes);
        let mdat = bx(b"mdat", &mdat_b);
        let mut file = ftyp;
        file.extend_from_slice(&moov);
        file.extend_from_slice(&mdat);
        (file, mdat_body_off)
    }

    fn stts_dummy() -> Vec<u8> {
        bx(b"stts", &vec![0u8; 8])
    }

    #[test]
    fn parses_h264_metadata_and_extracts_sync_sample_annex_b() {
        let (data, mdat_off) = build_synthetic_mp4(b"avc1");
        let info = parse_mp4_video_info(&data).unwrap();
        assert_eq!(info.codec_label, "H.264");
        assert_eq!((info.width, info.height), (1280, 720));
        assert_eq!(info.duration_ms, 5000);
        let annex = extract_first_h264_annexb(&data).expect("extract avc1 keyframe");
        // Expected: 00000001 sps(4) + 00000001 pps(2) + 00000001 NAL1(3) + 00000001 NAL2(3)
        let mut expected = vec![0, 0, 0, 1, 0x67, 0x64, 0, 0x28, 0, 0, 0, 1, 0x68, 0xEE, 0, 0, 0, 1, 0x65, 0x11, 0x22, 0, 0, 0, 1, 0x65, 0x33, 0x44];
        assert_eq!(annex, expected);
        assert!(mdat_off > 0);
    }

    #[test]
    fn smoke_real_mp4_when_env_set() {
        let Ok(path) = std::env::var("VID_SMOKE_PATH") else { return };
        let data = std::fs::read(&path).expect("read smoke mp4");
        let info = parse_mp4_video_info(&data);
        println!("SMOKE info = {:?}", info);
        let annex = extract_first_h264_annexb(&data);
        println!("SMOKE annex len = {:?}", annex.as_ref().map(|v| v.len()));
        if let Some(a) = &annex {
            println!("SMOKE first 32 bytes = {:02x?}", &a[..a.len().min(32)]);
            let dec = decode_annex_b_rgb(a);
            println!("SMOKE decoded dims = {:?}", dec.as_ref().map(|(w, h, _)| (*w, *h)));
        }
    }

    #[test]
    fn hevc_codec_reported_and_not_sent_to_h264_decoder() {
        let (data, _) = build_synthetic_mp4(b"hvc1");
        let info = parse_mp4_video_info(&data).unwrap();
        assert_eq!(info.codec_label, "HEVC (H.265)");
        assert!(extract_first_h264_annexb(&data).is_none());
    }
}
