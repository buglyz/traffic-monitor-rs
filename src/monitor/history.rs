use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use chrono::{Datelike, Local};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// Daily recorded upload and download totals in bytes.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DailyTraffic {
    pub upload_bytes: u64,
    pub download_bytes: u64,
}

impl DailyTraffic {
    pub fn total_bytes(&self) -> u64 {
        self.upload_bytes.saturating_add(self.download_bytes)
    }
}

/// Aggregated traffic summary across multiple time windows.
#[derive(Debug, Clone, Default)]
pub struct TrafficSummary {
    pub today: DailyTraffic,
    pub this_month: DailyTraffic,
    pub this_year: DailyTraffic,
    pub all_time: DailyTraffic,
}

/// Persisted daily traffic history ledger.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrafficHistory {
    pub daily: BTreeMap<String, DailyTraffic>,
    #[serde(skip)]
    dirty_updates: u32,
}

impl TrafficHistory {
    pub fn load_from(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_to(&mut self, path: &Path) -> AppResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = serde_json::to_string_pretty(self)?;
        fs::write(path, encoded)?;
        self.dirty_updates = 0;
        Ok(())
    }

    pub fn record_today(&mut self, upload_delta: u64, download_delta: u64) {
        if upload_delta == 0 && download_delta == 0 {
            return;
        }
        let key = today_key();
        self.record_for_date(&key, upload_delta, download_delta);
    }

    pub fn record_for_date(&mut self, date_key: &str, upload_delta: u64, download_delta: u64) {
        let entry = self.daily.entry(date_key.to_owned()).or_default();
        entry.upload_bytes = entry.upload_bytes.saturating_add(upload_delta);
        entry.download_bytes = entry.download_bytes.saturating_add(download_delta);
        self.dirty_updates = self.dirty_updates.saturating_add(1);
    }

    /// Returns true when enough ticks have accumulated to warrant a periodic disk flush.
    pub fn should_flush(&self) -> bool {
        self.dirty_updates >= 30
    }

    pub fn summary(&self) -> TrafficSummary {
        let now = Local::now().date_naive();
        let today_str = format!("{:04}-{:02}-{:02}", now.year(), now.month(), now.day());
        let month_prefix = format!("{:04}-{:02}-", now.year(), now.month());
        let year_prefix = format!("{:04}-", now.year());
        self.summary_for(&today_str, &month_prefix, &year_prefix)
    }

    pub fn summary_for(
        &self,
        today_str: &str,
        month_prefix: &str,
        year_prefix: &str,
    ) -> TrafficSummary {
        let mut summary = TrafficSummary::default();
        for (date, item) in &self.daily {
            add_into(&mut summary.all_time, item);
            if date.starts_with(year_prefix) {
                add_into(&mut summary.this_year, item);
            }
            if date.starts_with(month_prefix) {
                add_into(&mut summary.this_month, item);
            }
            if date == today_str {
                add_into(&mut summary.today, item);
            }
        }
        summary
    }

    /// Return recent daily entries ordered newest-first.
    pub fn recent_days(&self, limit: usize) -> Vec<(String, DailyTraffic)> {
        self.daily
            .iter()
            .rev()
            .take(limit)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }
}

fn add_into(dst: &mut DailyTraffic, src: &DailyTraffic) {
    dst.upload_bytes = dst.upload_bytes.saturating_add(src.upload_bytes);
    dst.download_bytes = dst.download_bytes.saturating_add(src.download_bytes);
}

fn today_key() -> String {
    let now = Local::now().date_naive();
    format!("{:04}-{:02}-{:02}", now.year(), now.month(), now.day())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_daily_monthly_yearly_and_all_time() {
        let mut hist = TrafficHistory::default();
        hist.record_for_date("2025-12-31", 100, 200);
        hist.record_for_date("2026-01-15", 300, 400);
        hist.record_for_date("2026-02-01", 500, 600);
        hist.record_for_date("2026-02-10", 700, 800);

        let sum = hist.summary_for("2026-02-10", "2026-02-", "2026-");
        assert_eq!(sum.today.total_bytes(), 1500);
        assert_eq!(sum.this_month.total_bytes(), 2600);
        assert_eq!(sum.this_year.total_bytes(), 3300);
        assert_eq!(sum.all_time.total_bytes(), 3600);
    }
}
