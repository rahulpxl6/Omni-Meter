//! Build P02 profiles in a new temporary directory using the shipping storage API.
use chrono::{Local, TimeZone};
use omnimeter_storage as db;
use std::{error::Error, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const DAY: &str = "2026-12-03";

fn populate(path: &Path, apps: u32, hours: &[u32]) -> Result<()> {
    let mut c = db::open_writer(path)?;
    for &hour in hours {
        let ts = Local
            .with_ymd_and_hms(2026, 12, 3, hour, 0, 0)
            .single()
            .ok_or("invalid local hour")?
            .timestamp();
        for i in 1..=apps {
            let weight = u64::from(i);
            let file = format!(r"C:\Fixture\App{i:02}.exe");
            let name = format!("Fixture App {i:02}");
            let rx = weight * 100_000;
            let tx = weight * 10_000;
            db::write_minute(
                &mut c,
                &db::MinuteRecord {
                    ts: ts + 60 * i64::from(i - 1),
                    day: DAY.into(),
                    rx,
                    tx,
                    peak_rx: rx as f64 / 60.0,
                    peak_tx: tx as f64 / 60.0,
                    sample_count: 60,
                    ..Default::default()
                },
            )?;
            db::write_apps(
                &mut c,
                &db::AppMinute {
                    hour: ts,
                    day: DAY.into(),
                    rows: vec![db::AppDelta {
                        key: file.to_lowercase(),
                        file: file.clone(),
                        name: name.clone(),
                        rx,
                        tx,
                        disk_read: rx * 5,
                        ..Default::default()
                    }],
                },
            )?;
            db::write_focus(
                &mut c,
                &db::FocusMinute {
                    hour: ts,
                    day: DAY.into(),
                    active_secs: weight,
                    bg_work_secs: 5,
                    apps: vec![db::FocusAppDelta {
                        key: file.to_lowercase(),
                        name: name.clone(),
                        file: file.clone(),
                        active_secs: weight,
                        bg_work_secs: 5,
                        ..Default::default()
                    }],
                    contexts: vec![db::FocusContextDelta {
                        app_key: file.to_lowercase(),
                        app_name: name,
                        app_file: file,
                        context: format!("Project {i:02}"),
                        active_secs: weight,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            )?;
        }
    }
    Ok(())
}

fn verify(path: &Path, apps: u32, hours: &[u32]) -> Result<()> {
    let c = db::open_readonly(path)?;
    let total_weight = u64::from(apps * (apps + 1) / 2) * hours.len() as u64;
    assert_eq!(
        db::day_totals(&c, DAY),
        (total_weight * 100_000, total_weight * 10_000)
    );
    assert_eq!(db::month_totals(&c, 2026, 12), db::day_totals(&c, DAY));
    let rows = db::apps_between(&c, DAY, DAY);
    assert_eq!(rows.len(), apps as usize);
    if apps > 0 {
        let leader = rows.iter().max_by_key(|r| r.total()).unwrap();
        assert_eq!(leader.key, format!(r"c:\fixture\app{apps:02}.exe"));
        assert_eq!(
            leader.total(),
            u64::from(apps) * 110_000 * hours.len() as u64
        );
    }
    let totals = db::focus_day_totals(&c, DAY);
    assert_eq!(totals.active_secs, total_weight);
    assert_eq!(
        totals.bg_work_secs,
        u64::from(apps) * 5 * hours.len() as u64
    );
    assert_eq!(
        db::focus_contexts_between(&c, DAY, DAY).len(),
        apps as usize
    );
    let date = chrono::NaiveDate::parse_from_str(DAY, "%Y-%m-%d")?;
    for (hour, row) in db::hours_of_day(&c, date).iter().enumerate() {
        let weight = if hours.contains(&(hour as u32)) {
            u64::from(apps * (apps + 1) / 2)
        } else {
            0
        };
        assert_eq!((row.rx, row.tx), (weight * 100_000, weight * 10_000));
    }
    Ok(())
}

fn main() -> Result<()> {
    let root = tempfile::Builder::new()
        .prefix("omnimeter-p02-")
        .tempdir()?;
    for (label, apps, hours) in [
        ("fresh", 0, &[][..]),
        ("sparse", 1, &[17][..]),
        ("dense", 24, &[9, 12, 17][..]),
    ] {
        let dir = root.path().join(label);
        fs::create_dir(&dir)?;
        let path = dir.join("telemetry.db");
        populate(&path, apps, hours)?;
        verify(&path, apps, hours)?;
        verify(&path, apps, hours)?;
    }
    println!("{}", root.keep().display());
    Ok(())
}
