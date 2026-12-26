//! What `--profile` writes.

use openscad_rs_evaluator::profile::{CallSiteProfile, ProfileResult};
use std::cmp::Ordering;
use std::path::Path;

#[derive(Default)]
pub struct ProfileReport {
    pub csv: bool,
    /// "cumulative", "calls", "name" or, for all else, by own time.
    pub sort: String,
    pub min_self: f64,
    pub min_calls: i32,
}

fn select_and_sort<'a>(profile: &'a ProfileResult, report: &ProfileReport) -> Vec<&'a CallSiteProfile> {
    let wanted = |s: &&CallSiteProfile| {
        !(s.self_time < report.min_self) && s.call_count as i64 >= report.min_calls as i64
    };
    let mut sites: Vec<_> = profile.call_sites.iter().filter(wanted).collect();
    let more = |a: f64, b: f64| b.partial_cmp(&a).unwrap_or(Ordering::Equal);
    sites.sort_by(|a, b| {
        let place = |s: &CallSiteProfile| (s.call_origin.clone(), s.call_line, s.call_column);
        let first = match &*report.sort {
            "cumulative" => more(a.cumulative_time, b.cumulative_time),
            "calls" => b.call_count.cmp(&a.call_count),
            "name" => a.name.cmp(&b.name),
            _ => more(a.self_time, b.self_time),
        };
        first.then_with(|| place(a).cmp(&place(b))).then_with(|| a.name.cmp(&b.name))
    });
    sites
}

/// `s` in a column that is `width` bytes wide.
fn column(s: &str, width: usize) -> String {
    format!("{s}{}", " ".repeat(width.saturating_sub(s.len())))
}
fn text(source_path: &str, profile: &ProfileResult, sites: &[&CallSiteProfile]) -> String {
    let mut out = format!(
        "Profile report for {source_path}\n\n\
         Total time:      {:.6}s\n  resolve:       {:.6}s\n  generate:      {:.6}s\n  unattributed:  {:.6}s\n\n",
        profile.total_time, profile.resolve_time, profile.generate_time, profile.unattributed_time
    );
    let (kind, name, caller, location) = ("kind", "name", "caller", "location");
    out += &format!("{kind:8} {name:24} {caller:24} {location:28} ");
    out += &format!("{:>6} {:>12} {:>14}\n", "calls", "self(s)", "cumulative(s)");
    for s in sites {
        let origin = if s.call_origin.is_empty() { source_path } else { &s.call_origin };
        let file = Path::new(origin).file_name().unwrap_or_default().to_string_lossy();
        let location = format!("{file}:{}:{}", s.call_line, s.call_column);
        let columns = [column(&s.kind, 8), column(&s.name, 24), column(&s.caller_name, 24), column(&location, 28)];
        out += &columns.join(" ");
        out += &format!(" {:6} {:12.6} {:14.6}\n", s.call_count, s.self_time, s.cumulative_time);
    }
    out
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.into() }
}
fn csv(source_path: &str, profile: &ProfileResult, sites: &[&CallSiteProfile]) -> String {
    let mut out = format!(
        "# source,{source_path}\n# total_time,{:.6}\n# resolve_time,{:.6}\n# generate_time,{:.6}\n\
         # unattributed_time,{:.6}\n\
         kind,name,caller,call_origin,call_line,call_column,call_count,self_time,cumulative_time\n",
        profile.total_time, profile.resolve_time, profile.generate_time, profile.unattributed_time
    );
    for s in sites {
        let origin = if s.call_origin.is_empty() { source_path } else { &s.call_origin };
        out += &[&*s.kind, &s.name, &s.caller_name, origin].map(csv_field).join(",");
        out += &format!(",{},{},{}", s.call_line, s.call_column, s.call_count);
        out += &format!(",{:.6},{:.6}\n", s.self_time, s.cumulative_time);
    }
    out
}

pub fn format_profile_report(source_path: &str, profile: &ProfileResult, report: &ProfileReport) -> String {
    let sites = select_and_sort(profile, report);
    if report.csv { csv(source_path, profile, &sites) } else { text(source_path, profile, &sites) }
}
