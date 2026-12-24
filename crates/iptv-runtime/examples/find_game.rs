//! Rank the channels in a playlist file for one game.
//!
//! ```sh
//! cargo run --release -p iptv-runtime --example find_game -- \
//!     --playlist lineup.m3u --guide guide.xml Browns Ravens
//! ```
//!
//! Channel names go to standard output only. The files stay on this machine.
//! The public schedule request holds a league and dates.
use iptv_core::sports::Interval;
use iptv_runtime::sports::finder::{self, GameQuery, Tier, Viewer, files};
use std::error::Error;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: i64 = 86_400;
const USAGE: &str = "usage: find_game --playlist FILE --guide FILE [--date YYYY-MM-DD] \
                     [--league KEY] TEAM TEAM";

fn main() -> Result<(), Box<dyn Error>> {
    let (mut playlist, mut guide, mut date, mut league) = (None, None, None, None);
    let mut teams = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(USAGE);
        match arg.as_str() {
            "--playlist" => playlist = Some(PathBuf::from(value()?)),
            "--guide" => guide = Some(PathBuf::from(value()?)),
            "--date" => date = Some(value()?),
            "--league" => league = Some(value()?),
            _ if arg.starts_with("--") => return Err(USAGE.into()),
            _ => teams.push(arg),
        }
    }
    let ([first, second], Some(playlist), Some(guide)) = (teams.as_slice(), playlist, guide) else {
        return Err(USAGE.into());
    };
    let league = league.as_deref().or(Some("nfl"));
    let now = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())?;
    let day = date.as_deref().map(local_day).transpose()?;
    let period = match day {
        Some(day) => Interval::new(day.start() - DAY / 4, day.end() + DAY / 4),
        None => Interval::new(now - DAY / 4, now + 8 * DAY),
    }
    .ok_or("the date is out of range")?;

    let private = std::env::temp_dir().join(format!("find-game-{}-{now}", std::process::id()));
    std::fs::create_dir(&private)?;
    let records = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(files::schedule(&private, league, period));
    std::fs::remove_dir_all(&private)?;
    let records = records?;

    let query = GameQuery {
        teams: [first, second],
        league,
        day,
    };
    let answer = match finder::fixture(&query, &records, now) {
        Err(answer) => *answer,
        Ok(record) => {
            let kickoff = record.event.interval.ok_or("the game has no time")?.start();
            let nearby = Interval::new(kickoff - DAY / 4, kickoff + DAY / 4)
                .ok_or("the game has no time")?;
            let evidence =
                files::evidence(&std::fs::read(playlist)?, &std::fs::read(guide)?, nearby)?;
            let viewer = Viewer {
                rules: &Default::default(),
                resolver: &Default::default(),
            };
            finder::find(&query, &records, &evidence, viewer, now)
        }
    };
    if let Some(game) = &answer.game {
        let names: Vec<_> = game.participants.iter().map(|t| t.name.as_str()).collect();
        let start = game.interval.map_or(0, Interval::start);
        println!("{}, {} UTC", names.join(" vs "), utc(start));
        println!("Announced on: {}", answer.networks.join(", "));
    }
    if let Some(reason) = &answer.abstained {
        println!("No suggestion. {reason}");
    }
    for (place, found) in answer.channels.iter().enumerate() {
        let tier = match found.tier {
            Tier::VeryLikely => "very likely",
            Tier::Likely => "likely",
            Tier::Possible => "possible",
        };
        println!("{}. {} [{tier}]", place + 1, found.name);
        for reason in &found.reasons {
            println!("   - {reason}");
        }
    }
    Ok(())
}

fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        yoe + era * 400 + i64::from(month <= 2),
        month,
        doy - (153 * mp + 2) / 5 + 1,
    )
}

fn utc(time: i64) -> String {
    let (year, month, day) = civil(time.div_euclid(DAY));
    let minutes = time.rem_euclid(DAY) / 60;
    format!(
        "{year}-{month:02}-{day:02} {:02}:{:02}",
        minutes / 60,
        minutes % 60
    )
}

/// A US broadcast day, which runs into the next UTC day.
fn local_day(text: &str) -> Result<Interval, Box<dyn Error>> {
    let mut parts = text.split('-').map(str::parse::<i64>);
    let (Some(Ok(year)), Some(Ok(month)), Some(Ok(day)), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err("use --date YYYY-MM-DD".into());
    };
    let near = (year - 1970) * 365;
    let days = (near..near + 800)
        .find(|days| civil(*days) == (year, month, day))
        .ok_or("that date doesn't exist")?;
    Interval::new(days * DAY + DAY / 4, days * DAY + DAY + DAY / 4)
        .ok_or_else(|| "that date is out of range".into())
}
