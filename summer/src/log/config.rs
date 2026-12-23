use crate::config::Configurable;
use jiff::fmt::strtime::BrokenDownTime;
use jiff::fmt::StdFmtWrite;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use schemars::JsonSchema;
use serde::Deserialize;
use std::fmt::Display;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;

impl Configurable for LoggerConfig {
    fn config_prefix() -> &'static str {
        "logger"
    }
}

crate::submit_inventory! {
    crate::config::ConfigSchema {
        prefix: "logger",
        schema: || crate::config::schema_for!(LoggerConfig),
    }
}

#[derive(Debug, Clone, JsonSchema, Deserialize)]
pub(crate) struct LoggerConfig {
    #[serde(default = "default_true")]
    pub enable: bool,

    /// Enable nice display of backtraces, in development this should be on.
    /// Turn it off in performance sensitive production deployments.
    #[serde(default)]
    pub pretty_backtrace: bool,

    /// Set the logger level.
    ///
    /// * options: `trace` | `debug` | `info` | `warn` | `error`
    #[serde(default)]
    pub level: LogLevel,

    /// Set the logger format.
    ///
    /// * options: `compact` | `pretty` | `json`
    #[serde(default)]
    pub format: Format,

    /// Formatters for event timestamps.
    #[serde(default)]
    pub time_style: TimeStyle,

    #[serde(default)]
    pub time_pattern: TimePattern,

    #[serde(default)]
    pub with_fields: Vec<WithFields>,

    /// Override our custom tracing filter.
    ///
    /// Set this to your own filter if you want to see traces from internal
    /// libraries. See more [here](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html#directives)
    pub override_filter: Option<String>,

    /// Set this if you want to write log to file
    #[serde(rename = "file")]
    pub file_appender: Option<LoggerFileAppender>,
}

#[derive(Debug, Default, Clone, JsonSchema, Deserialize)]
pub(crate) enum LogLevel {
    /// The "off" level.
    #[serde(rename = "off")]
    Off,
    /// The "trace" level.
    #[serde(rename = "trace")]
    Trace,
    /// The "debug" level.
    #[serde(rename = "debug")]
    Debug,
    /// The "info" level.
    #[serde(rename = "info")]
    #[default]
    Info,
    /// The "warn" level.
    #[serde(rename = "warn")]
    Warn,
    /// The "error" level.
    #[serde(rename = "error")]
    Error,
}

impl Display for LogLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Self::Off => "off",
                Self::Trace => "trace",
                Self::Debug => "debug",
                Self::Info => "info",
                Self::Warn => "warn",
                Self::Error => "error",
            }
        )
    }
}

#[derive(Debug, Default, Clone, JsonSchema, Deserialize)]
pub(crate) enum Format {
    #[serde(rename = "compact")]
    #[default]
    Compact,
    #[serde(rename = "pretty")]
    Pretty,
    #[serde(rename = "json")]
    Json,
}

/// https://docs.rs/tracing-subscriber/latest/tracing_subscriber/fmt/time/index.html
#[derive(Debug, Default, Clone, JsonSchema, Deserialize)]
pub(crate) enum TimeStyle {
    /// Retrieve and print the current wall-clock time.
    #[serde(rename = "system")]
    SystemTime,
    /// Retrieve and print the relative elapsed wall-clock time since an epoch.
    #[serde(rename = "uptime")]
    Uptime,
    /// Formats the current local time with `time_pattern`.
    #[default]
    #[serde(rename = "local")]
    Local,
    /// Formats the current UTC time with `time_pattern`.
    #[serde(rename = "utc")]
    Utc,
    #[serde(rename = "none")]
    None,
}

#[derive(Debug, Clone, JsonSchema, Deserialize)]
#[serde(transparent)]
pub(crate) struct TimePattern(String);

impl Default for TimePattern {
    fn default() -> Self {
        Self("%Y-%m-%dT%H:%M:%S".to_string())
    }
}

impl TimePattern {
    /// A timer that formats the current local (or UTC) time with this strftime pattern.
    ///
    /// Panics if the pattern is invalid, so a typo fails at startup instead of on every log line.
    pub(crate) fn timer(&self, utc: bool) -> PatternTime {
        let timer = PatternTime {
            pattern: self.0.clone(),
            utc,
        };
        if let Err(e) = BrokenDownTime::from(&timer.now()).to_string(&timer.pattern) {
            panic!(
                "logger time_pattern `{}` is not a valid strftime pattern: {e}",
                timer.pattern
            );
        }
        timer
    }
}

/// Formats the current time with a strftime pattern via jiff (chrono-compatible, e.g. `%.3f`, `%:z`).
pub(crate) struct PatternTime {
    pattern: String,
    utc: bool,
}

impl PatternTime {
    fn now(&self) -> Zoned {
        if self.utc {
            Timestamp::now().to_zoned(TimeZone::UTC)
        } else {
            Zoned::now()
        }
    }
}

impl FormatTime for PatternTime {
    fn format_time(&self, w: &mut Writer<'_>) -> std::fmt::Result {
        BrokenDownTime::from(&self.now())
            .format(&self.pattern, StdFmtWrite(w))
            .map_err(|_| std::fmt::Error)
    }
}

#[derive(Debug, Clone, JsonSchema, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WithFields {
    File,
    LineNumber,
    ThreadId,
    ThreadName,
    InternalErrors,
}

#[derive(Debug, Clone, JsonSchema, Deserialize)]
pub(crate) struct LoggerFileAppender {
    pub enable: bool,
    #[serde(default = "default_true")]
    pub non_blocking: bool,
    #[serde(default)]
    pub format: Format,
    #[serde(default)]
    pub rotation: Rotation,
    #[serde(default = "default_dir")]
    pub dir: String,
    #[serde(default = "default_prefix")]
    pub filename_prefix: String,
    #[serde(default = "default_suffix")]
    pub filename_suffix: String,
    #[serde(default = "default_max_log_files")]
    pub max_log_files: usize,
}

#[derive(Debug, Default, Clone, JsonSchema, Deserialize)]
pub(crate) enum Rotation {
    #[serde(rename = "minutely")]
    Minutely,
    #[serde(rename = "hourly")]
    Hourly,
    #[serde(rename = "daily")]
    #[default]
    Daily,
    #[serde(rename = "never")]
    Never,
}

fn default_dir() -> String {
    "./logs".to_string()
}

fn default_prefix() -> String {
    "app".to_string()
}

fn default_suffix() -> String {
    "log".to_string()
}

fn default_max_log_files() -> usize {
    365
}

fn default_true() -> bool {
    true
}

#[allow(clippy::from_over_into)]
impl Into<tracing_appender::rolling::Rotation> for Rotation {
    fn into(self) -> tracing_appender::rolling::Rotation {
        match self {
            Self::Minutely => tracing_appender::rolling::Rotation::MINUTELY,
            Self::Hourly => tracing_appender::rolling::Rotation::HOURLY,
            Self::Daily => tracing_appender::rolling::Rotation::DAILY,
            Self::Never => tracing_appender::rolling::Rotation::NEVER,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TimePattern;
    use jiff::civil::date;
    use jiff::fmt::strtime;
    use tracing_subscriber::fmt::format::Writer;
    use tracing_subscriber::fmt::time::FormatTime;

    #[test]
    fn chrono_style_patterns_keep_working() {
        let zdt = date(2024, 1, 2)
            .at(3, 4, 5, 123_456_789)
            .to_zoned(jiff::tz::offset(1).to_time_zone())
            .unwrap();
        for (pattern, expected) in [
            (TimePattern::default().0.as_str(), "2024-01-02T03:04:05"),
            ("%Y-%m-%d %H:%M:%S%.3f", "2024-01-02 03:04:05.123"),
            ("%F %T%.6f %:z", "2024-01-02 03:04:05.123456 +01:00"),
            ("%Y-%m-%d %H:%M:%S %z", "2024-01-02 03:04:05 +0100"),
        ] {
            assert_eq!(
                strtime::format(pattern, &zdt).unwrap(),
                expected,
                "{pattern}"
            );
        }
    }

    #[test]
    fn timer_writes_a_timestamp() {
        let mut out = String::new();
        TimePattern::default()
            .timer(true)
            .format_time(&mut Writer::new(&mut out))
            .unwrap();
        assert_eq!(out.len(), "2024-01-02T03:04:05".len(), "{out}");
    }

    #[test]
    #[should_panic(expected = "not a valid strftime pattern")]
    fn invalid_pattern_fails_at_startup() {
        TimePattern("%Y-%".to_string()).timer(false);
    }
}
