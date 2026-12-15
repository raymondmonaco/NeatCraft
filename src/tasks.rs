//! Quick Tasks & Checklists: natural-language Quick Add (`p1`–`p4`, `#Project`, `@label`,
//! `today`, `tomorrow`, `next monday`, `every day`/`every week`/`every friday`), subtasks,
//! custom filters, and List + Kanban Board views.

use crate::state::TaskItem;
use chrono::{Datelike, Duration, Local, NaiveDate, Weekday};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskViewMode {
    List,
    Board,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskFilter {
    All,
    Today,
    Upcoming,
    HighPriority,
    Completed,
}

impl TaskFilter {
    pub const ALL: [TaskFilter; 5] = [
        TaskFilter::All,
        TaskFilter::Today,
        TaskFilter::Upcoming,
        TaskFilter::HighPriority,
        TaskFilter::Completed,
    ];
    pub fn label(self) -> &'static str {
        match self {
            TaskFilter::All => "All Active",
            TaskFilter::Today => "Today",
            TaskFilter::Upcoming => "Upcoming",
            TaskFilter::HighPriority => "High Priority",
            TaskFilter::Completed => "Completed",
        }
    }
}

pub struct TasksUiState {
    pub quick_input: String,
    pub search_query: String,
    pub view: TaskViewMode,
    pub filter: TaskFilter,
    pub selected_project: String,
    pub expanded_id: Option<u64>,
    pub new_subtask: String,
}

impl Default for TasksUiState {
    fn default() -> Self {
        Self {
            quick_input: String::new(),
            search_query: String::new(),
            view: TaskViewMode::List,
            filter: TaskFilter::All,
            selected_project: String::new(),
            expanded_id: None,
            new_subtask: String::new(),
        }
    }
}

/// Parses natural-language task entry:
/// Example: `"Clean Xcode caches every friday p1 #Mac @maintenance"`
pub fn parse_natural_task(raw: &str, id: u64, today: NaiveDate) -> TaskItem {
    let mut title_words: Vec<String> = Vec::new();
    let mut project = "Inbox".to_string();
    let mut priority: u8 = 4;
    let mut due: Option<String> = None;
    let mut recur: Option<String> = None;
    let mut labels: Vec<String> = Vec::new();

    let tokens: Vec<&str> = raw.split_whitespace().collect();
    let mut i = 0usize;
    while i < tokens.len() {
        let t = tokens[i];
        let tl = t.to_lowercase();
        if let Some(proj) = t.strip_prefix('#') {
            if !proj.is_empty() {
                project = proj.to_string();
            }
            i += 1;
            continue;
        }
        if let Some(lbl) = t.strip_prefix('@') {
            if !lbl.is_empty() {
                labels.push(lbl.to_string());
            }
            i += 1;
            continue;
        }
        if matches!(tl.as_str(), "p1" | "!1" | "urgent") {
            priority = 1;
            i += 1;
            continue;
        }
        if matches!(tl.as_str(), "p2" | "!2") {
            priority = 2;
            i += 1;
            continue;
        }
        if matches!(tl.as_str(), "p3" | "!3") {
            priority = 3;
            i += 1;
            continue;
        }
        if matches!(tl.as_str(), "p4" | "!4") {
            priority = 4;
            i += 1;
            continue;
        }
        if tl == "today" {
            due = Some(today.format("%Y-%m-%d").to_string());
            i += 1;
            continue;
        }
        if tl == "tomorrow" || tl == "tmrw" {
            due = Some((today + Duration::days(1)).format("%Y-%m-%d").to_string());
            i += 1;
            continue;
        }
        if tl == "daily" {
            recur = Some("daily".into());
            due.get_or_insert_with(|| today.format("%Y-%m-%d").to_string());
            i += 1;
            continue;
        }
        if tl == "weekly" {
            recur = Some("weekly".into());
            due.get_or_insert_with(|| today.format("%Y-%m-%d").to_string());
            i += 1;
            continue;
        }
        if tl == "monthly" {
            recur = Some("monthly".into());
            due.get_or_insert_with(|| today.format("%Y-%m-%d").to_string());
            i += 1;
            continue;
        }
        if tl == "every" && i + 1 < tokens.len() {
            let nxt = tokens[i + 1].to_lowercase();
            if matches!(nxt.as_str(), "day" | "week" | "month" | "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday") {
                recur = Some(format!("every {nxt}"));
                if let Some(wd) = parse_weekday(&nxt) {
                    due = Some(next_weekday(today, wd).format("%Y-%m-%d").to_string());
                } else {
                    due.get_or_insert_with(|| today.format("%Y-%m-%d").to_string());
                }
                i += 2;
                continue;
            }
        }
        if tl == "next" && i + 1 < tokens.len() {
            if let Some(wd) = parse_weekday(&tokens[i + 1].to_lowercase()) {
                due = Some(next_weekday(today, wd).format("%Y-%m-%d").to_string());
                i += 2;
                continue;
            }
        }
        if NaiveDate::parse_from_str(t, "%Y-%m-%d").is_ok() {
            due = Some(t.to_string());
            i += 1;
            continue;
        }
        title_words.push(t.to_string());
        i += 1;
    }

    let title = if title_words.is_empty() { raw.trim().to_string() } else { title_words.join(" ") };
    TaskItem {
        id,
        title,
        project,
        priority,
        due,
        recur,
        labels,
        status: 0,
        subtasks: vec![],
        notes: String::new(),
        created_ts: crate::fsutil::now_secs(),
    }
}

fn parse_weekday(s: &str) -> Option<Weekday> {
    match s {
        "mon" | "monday" => Some(Weekday::Mon),
        "tue" | "tuesday" => Some(Weekday::Tue),
        "wed" | "wednesday" => Some(Weekday::Wed),
        "thu" | "thursday" => Some(Weekday::Thu),
        "fri" | "friday" => Some(Weekday::Fri),
        "sat" | "saturday" => Some(Weekday::Sat),
        "sun" | "sunday" => Some(Weekday::Sun),
        _ => None,
    }
}

fn next_weekday(from: NaiveDate, target: Weekday) -> NaiveDate {
    let mut d = from + Duration::days(1);
    while d.weekday() != target {
        d += Duration::days(1);
    }
    d
}

/// Computes the next due date when a recurring task is completed!
pub fn next_recurrence(due: Option<&str>, recur: &str) -> String {
    let base = due
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .unwrap_or_else(|| Local::now().date_naive());
    let r = recur.to_lowercase();
    let next = if r.contains("day") || r == "daily" {
        base + Duration::days(1)
    } else if r.contains("month") || r == "monthly" {
        base + Duration::days(30)
    } else {
        base + Duration::days(7)
    };
    next.format("%Y-%m-%d").to_string()
}

pub fn matches_query(t: &TaskItem, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    for term in q.split_whitespace() {
        if let Some(proj) = term.strip_prefix('#') {
            if !t.project.to_lowercase().contains(proj) {
                return false;
            }
        } else if let Some(lbl) = term.strip_prefix('@') {
            if !t.labels.iter().any(|l| l.to_lowercase().contains(lbl)) {
                return false;
            }
        } else if term == "p1" || term == "p2" || term == "p3" || term == "p4" {
            let want = term.as_bytes()[1] - b'0';
            if t.priority != want {
                return false;
            }
        } else {
            let hit = t.title.to_lowercase().contains(term)
                || t.project.to_lowercase().contains(term)
                || t.notes.to_lowercase().contains(term)
                || t.labels.iter().any(|l| l.to_lowercase().contains(term));
            if !hit {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_language_task_parser_extracts_metadata() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let t = parse_natural_task("Back up Mac photos every friday p1 #Mac @backup", 1, today);
        assert_eq!(t.title, "Back up Mac photos");
        assert_eq!(t.project, "Mac");
        assert_eq!(t.priority, 1);
        assert_eq!(t.recur.as_deref(), Some("every friday"));
        assert_eq!(t.due.as_deref(), Some("2026-12-18"));
        assert_eq!(t.labels, vec!["backup"]);
        assert!(matches_query(&t, "p1 #mac @backup"));
        assert!(!matches_query(&t, "p2"));
    }
}
