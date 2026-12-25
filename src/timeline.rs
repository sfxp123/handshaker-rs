use crate::model::RemoteFile;
use chrono::{Datelike, Local, NaiveDate, TimeZone, Weekday};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct DayGroup {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub title: String,
    pub subtitle: String,
    pub files: Vec<RemoteFile>,
}

#[derive(Clone, Debug)]
pub struct MonthGroup {
    pub year: i32,
    pub month: u32,
    pub files: Vec<RemoteFile>,
}

#[derive(Clone, Debug)]
pub struct YearGroup {
    pub year: i32,
    pub month_count: usize,
    pub files: Vec<RemoteFile>,
}

pub fn local_ymd(ts: i64) -> Option<(i32, u32, u32)> {
    if ts <= 0 {
        return None;
    }
    match Local.timestamp_opt(ts, 0) {
        chrono::LocalResult::Single(dt) => Some((dt.year(), dt.month(), dt.day())),
        _ => None,
    }
}

pub fn weekday_cn(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "星期一",
        Weekday::Tue => "星期二",
        Weekday::Wed => "星期三",
        Weekday::Thu => "星期四",
        Weekday::Fri => "星期五",
        Weekday::Sat => "星期六",
        Weekday::Sun => "星期日",
    }
}

pub fn in_scope_ts(ts: i64, scope: Option<(i32, u32)>) -> bool {
    match scope {
        None => true,
        Some((y, 0)) => local_ymd(ts).map(|(fy, _, _)| fy == y).unwrap_or(false),
        Some((y, m)) => local_ymd(ts).map(|(fy, fm, _)| fy == y && fm == m).unwrap_or(false),
    }
}

pub fn group_by_day(files: &[RemoteFile], now_ts: i64) -> Vec<DayGroup> {
    let (ny, nm, nd) = local_ymd(now_ts).unwrap_or((1970, 1, 1));
    let yesterday = NaiveDate::from_ymd_opt(ny, nm, nd)
        .and_then(|d| d.pred_opt())
        .map(|d| (d.year(), d.month(), d.day()))
        .unwrap_or((ny, nm, nd));

    let mut buckets: BTreeMap<(i32, u32, u32), Vec<RemoteFile>> = BTreeMap::new();
    for f in files {
        if let Some(ymd) = local_ymd(f.mtime_secs) {
            buckets.entry(ymd).or_default().push(f.clone());
        }
    }

    let mut out = Vec::new();
    for ((y, m, d), mut list) in buckets.into_iter().rev() {
        list.sort_by(|a, b| b.mtime_secs.cmp(&a.mtime_secs));
        let is_today = (y, m, d) == (ny, nm, nd);
        let is_yest = (y, m, d) == yesterday;
        let title = if is_today {
            "今天".to_string()
        } else if is_yest {
            "昨天".to_string()
        } else if y == ny {
            format!("{}月{}日", m, d)
        } else {
            format!("{}年{}月{}日", y, m, d)
        };
        let wd = NaiveDate::from_ymd_opt(y, m, d).map(|dt| weekday_cn(dt.weekday())).unwrap_or("");
        let subtitle = if is_today || is_yest {
            format!("{} · {}年{}月{}日", wd, y, m, d)
        } else {
            wd.to_string()
        };
        out.push(DayGroup {
            year: y,
            month: m,
            day: d,
            title,
            subtitle,
            files: list,
        });
    }
    out
}

pub fn group_by_month(files: &[RemoteFile]) -> Vec<MonthGroup> {
    let mut buckets: BTreeMap<(i32, u32), Vec<RemoteFile>> = BTreeMap::new();
    for f in files {
        if let Some((y, m, _)) = local_ymd(f.mtime_secs) {
            buckets.entry((y, m)).or_default().push(f.clone());
        }
    }
    let mut out = Vec::new();
    for ((y, m), mut list) in buckets.into_iter().rev() {
        list.sort_by(|a, b| b.mtime_secs.cmp(&a.mtime_secs));
        out.push(MonthGroup {
            year: y,
            month: m,
            files: list,
        });
    }
    out
}

pub fn group_by_year(files: &[RemoteFile]) -> Vec<YearGroup> {
    let mut buckets: BTreeMap<i32, Vec<RemoteFile>> = BTreeMap::new();
    for f in files {
        if let Some((y, _, _)) = local_ymd(f.mtime_secs) {
            buckets.entry(y).or_default().push(f.clone());
        }
    }
    let mut out = Vec::new();
    for (y, mut list) in buckets.into_iter().rev() {
        let months: BTreeSet<u32> = list.iter().filter_map(|f| local_ymd(f.mtime_secs).map(|(_, m, _)| m)).collect();
        list.sort_by(|a, b| b.mtime_secs.cmp(&a.mtime_secs));
        out.push(YearGroup {
            year: y,
            month_count: months.len(),
            files: list,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rf(path: &str, ts: i64) -> RemoteFile {
        RemoteFile {
            path: path.into(),
            name: path.rsplit('/').next().unwrap().into(),
            is_dir: false,
            size: 100,
            mtime_secs: ts,
            duration_ms: None,
        }
    }

    #[test]
    fn rounded_thumb_is_square_and_has_transparent_corners() {
        let mut src = image::RgbImage::new(120, 60);
        for y in 0..60u32 {
            for x in 0..120u32 {
                let c = if x < 30 { [255, 0, 0] } else if x < 90 { [0, 200, 0] } else { [0, 0, 255] };
                src.put_pixel(x, y, image::Rgb(c));
            }
        }
        let dyn_img = image::DynamicImage::ImageRgb8(src);
        let t = crate::thumbs::make_square_rounded_thumb(&dyn_img, 64, 14);
        assert_eq!(t.width(), 64);
        assert_eq!(t.height(), 64);
        assert_eq!(t.get_pixel(0, 0).0[3], 0);
        assert_eq!(t.get_pixel(63, 63).0[3], 0);
        assert_eq!(t.get_pixel(32, 32).0[3], 255);
        assert!((t.get_pixel(32, 32).0[1] as i32 - 200).abs() <= 2);
        assert_eq!(t.get_pixel(32, 32).0[0], 0);
        assert_eq!(t.get_pixel(32, 32).0[2], 0);
        assert_eq!(t.get_pixel(2, 32).0[2], 0, "cropped square excludes outer blue strip");
    }

    #[test]
    fn day_groups_labels_and_desc_order() {
        let now_ts = Local.with_ymd_and_hms(2026, 12, 25, 15, 0, 0).single().unwrap().timestamp();
        let t_today_1 = Local.with_ymd_and_hms(2026, 12, 25, 9, 0, 0).single().unwrap().timestamp();
        let t_today_2 = Local.with_ymd_and_hms(2026, 12, 25, 14, 0, 0).single().unwrap().timestamp();
        let t_yest = Local.with_ymd_and_hms(2026, 12, 24, 20, 0, 0).single().unwrap().timestamp();
        let t_old = Local.with_ymd_and_hms(2025, 11, 3, 10, 0, 0).single().unwrap().timestamp();
        let files = vec![rf("/a/1.jpg", t_today_1), rf("/a/old.jpg", t_old), rf("/a/2.jpg", t_today_2), rf("/a/y.jpg", t_yest)];
        let groups = group_by_day(&files, now_ts);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].title, "今天");
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(groups[0].files[0].path, "/a/2.jpg");
        assert!(groups[0].subtitle.contains("2026年12月25日"));
        assert_eq!(groups[1].title, "昨天");
        assert_eq!(groups[2].title, "2025年11月3日");
    }

    #[test]
    fn scope_and_month_year_groups() {
        let ts_a = Local.with_ymd_and_hms(2026, 12, 10, 8, 0, 0).single().unwrap().timestamp();
        let ts_b = Local.with_ymd_and_hms(2026, 5, 1, 8, 0, 0).single().unwrap().timestamp();
        let ts_c = Local.with_ymd_and_hms(2025, 12, 1, 8, 0, 0).single().unwrap().timestamp();
        let files = vec![rf("/a/1.jpg", ts_a), rf("/a/2.jpg", ts_b), rf("/a/3.jpg", ts_c)];
        assert_eq!(files.iter().filter(|f| in_scope_ts(f.mtime_secs, Some((2026, 0)))).count(), 2);
        assert_eq!(files.iter().filter(|f| in_scope_ts(f.mtime_secs, Some((2026, 12)))).count(), 1);
        assert_eq!(files.iter().filter(|f| in_scope_ts(f.mtime_secs, None)).count(), 3);

        let months = group_by_month(&files);
        assert_eq!(months.len(), 3);
        assert_eq!((months[0].year, months[0].month), (2026, 12));
        let years = group_by_year(&files);
        assert_eq!(years.len(), 2);
        assert_eq!(years[0].year, 2026);
        assert_eq!(years[0].month_count, 2);
        assert_eq!(years[0].files.len(), 2);
    }
}
