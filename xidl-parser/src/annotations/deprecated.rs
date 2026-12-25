//! Timestamp normalization and range validation for `@deprecated`.

use jiff::{Timestamp, civil, tz::TimeZone};
use std::fmt;

/// Typed failure returned while parsing or comparing `@deprecated` timestamps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DeprecatedTimestampError {
    /// Timestamp or calendar date literal failed to parse.
    InvalidLiteral { value: String },
    /// Calendar date could not be converted to a UTC timestamp.
    UtcConversion { value: String, detail: String },
    /// `@deprecated(since)` timestamp failed to parse.
    InvalidSince { value: String },
    /// `@deprecated(after)` timestamp failed to parse.
    InvalidAfter { value: String },
    /// `@deprecated(since)` is strictly later than `@deprecated(after)`.
    InvalidRange,
}

impl fmt::Display for DeprecatedTimestampError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLiteral { value } => {
                write!(f, "invalid @deprecated timestamp literal '{value}'")
            }
            Self::UtcConversion { value, detail } => {
                write!(f, "invalid @deprecated UTC timestamp '{value}': {detail}")
            }
            Self::InvalidSince { value } => {
                write!(f, "invalid @deprecated(since) timestamp '{value}'")
            }
            Self::InvalidAfter { value } => {
                write!(f, "invalid @deprecated(after) timestamp '{value}'")
            }
            Self::InvalidRange => {
                f.write_str("@deprecated(since=..., after=...) requires since <= after")
            }
        }
    }
}

impl std::error::Error for DeprecatedTimestampError {}

/// Pure timestamp parser and range validator for `@deprecated` metadata.
pub(crate) struct DeprecatedTimestamp;

impl DeprecatedTimestamp {
    /// Normalizes an ISO 8601 timestamp or calendar date to UTC RFC 3339 format.
    pub(crate) fn normalize(
        value: &str,
        end_of_day: bool,
    ) -> Result<String, DeprecatedTimestampError> {
        if let Ok(ts) = value.parse::<Timestamp>() {
            return Ok(ts.to_zoned(TimeZone::UTC).timestamp().to_string());
        }
        let date: civil::Date =
            value
                .parse()
                .map_err(|_| DeprecatedTimestampError::InvalidLiteral {
                    value: value.to_string(),
                })?;
        let dt = if end_of_day {
            date.at(23, 59, 59, 0)
        } else {
            date.to_datetime(civil::Time::midnight())
        };
        let zoned =
            dt.to_zoned(TimeZone::UTC)
                .map_err(|err| DeprecatedTimestampError::UtcConversion {
                    value: value.to_string(),
                    detail: err.to_string(),
                })?;
        Ok(zoned.timestamp().to_string())
    }

    /// Validates that `since` is not later than `after`.
    pub(crate) fn validate_range(since: &str, after: &str) -> Result<(), DeprecatedTimestampError> {
        let since_ts: Timestamp =
            since
                .parse()
                .map_err(|_| DeprecatedTimestampError::InvalidSince {
                    value: since.to_string(),
                })?;
        let after_ts: Timestamp =
            after
                .parse()
                .map_err(|_| DeprecatedTimestampError::InvalidAfter {
                    value: after.to_string(),
                })?;
        if since_ts > after_ts {
            return Err(DeprecatedTimestampError::InvalidRange);
        }
        Ok(())
    }
}
