use serde::{Deserialize, Deserializer, Serialize};
use std::{cmp::Ordering, error::Error, fmt};

/// An exact amount of seconds stored as a normalized rational number.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
pub struct RationalTime {
    numerator: i64,
    denominator: u32,
}

impl RationalTime {
    pub const ZERO: Self = Self {
        numerator: 0,
        denominator: 1,
    };

    /// Constructs and normalizes an exact number of seconds.
    pub fn new(numerator: i64, denominator: u32) -> Result<Self, TimeError> {
        if denominator == 0 {
            return Err(TimeError::ZeroDenominator);
        }

        Self::from_wide(i128::from(numerator), u128::from(denominator))
    }

    /// Converts an integer count of units to seconds without rounding.
    pub fn from_units(units: i64, rate: RationalRate) -> Result<Self, TimeError> {
        let numerator = i128::from(units) * i128::from(rate.denominator);
        Self::from_wide(numerator, u128::from(rate.numerator))
    }

    pub const fn zero() -> Self {
        Self::ZERO
    }

    pub const fn numerator(self) -> i64 {
        self.numerator
    }

    pub const fn denominator(self) -> u32 {
        self.denominator
    }

    pub const fn is_zero(self) -> bool {
        self.numerator == 0
    }

    pub const fn is_negative(self) -> bool {
        self.numerator < 0
    }

    pub const fn is_positive(self) -> bool {
        self.numerator > 0
    }

    pub fn checked_add(self, other: Self) -> Result<Self, TimeError> {
        self.checked_add_signed(other, 1)
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, TimeError> {
        self.checked_add_signed(other, -1)
    }

    fn checked_add_signed(self, other: Self, sign: i128) -> Result<Self, TimeError> {
        let self_denominator = u128::from(self.denominator);
        let other_denominator = u128::from(other.denominator);
        let common = gcd(self_denominator, other_denominator);
        let self_scale = other_denominator / common;
        let other_scale = self_denominator / common;

        let numerator = i128::from(self.numerator) * self_scale as i128
            + i128::from(other.numerator) * other_scale as i128 * sign;
        let denominator = self_denominator * self_scale;

        Self::from_wide(numerator, denominator)
    }

    fn from_wide(numerator: i128, denominator: u128) -> Result<Self, TimeError> {
        if denominator == 0 {
            return Err(TimeError::ZeroDenominator);
        }

        let divisor = gcd(numerator.unsigned_abs(), denominator);
        let divisor = i128::try_from(divisor).map_err(|_| TimeError::ArithmeticOverflow)?;
        let numerator =
            i64::try_from(numerator / divisor).map_err(|_| TimeError::ArithmeticOverflow)?;
        let denominator = u32::try_from(denominator / divisor as u128)
            .map_err(|_| TimeError::ArithmeticOverflow)?;

        Ok(Self {
            numerator,
            denominator,
        })
    }
}

impl Default for RationalTime {
    fn default() -> Self {
        Self::ZERO
    }
}

impl Ord for RationalTime {
    fn cmp(&self, other: &Self) -> Ordering {
        (i128::from(self.numerator) * i128::from(other.denominator))
            .cmp(&(i128::from(other.numerator) * i128::from(self.denominator)))
    }
}

impl PartialOrd for RationalTime {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<'de> Deserialize<'de> for RationalTime {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Repr {
            numerator: i64,
            denominator: u32,
        }

        let value = Repr::deserialize(deserializer)?;
        Self::new(value.numerator, value.denominator).map_err(serde::de::Error::custom)
    }
}

/// An exact positive number of units per second.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
pub struct RationalRate {
    numerator: u32,
    denominator: u32,
}

impl RationalRate {
    /// Constructs and normalizes an exact rate.
    pub fn new(numerator: u32, denominator: u32) -> Result<Self, TimeError> {
        if numerator == 0 {
            return Err(TimeError::ZeroRateNumerator);
        }
        if denominator == 0 {
            return Err(TimeError::ZeroRateDenominator);
        }

        let divisor = gcd(u128::from(numerator), u128::from(denominator));
        Ok(Self {
            numerator: (u128::from(numerator) / divisor) as u32,
            denominator: (u128::from(denominator) / divisor) as u32,
        })
    }

    /// The identity rate: one unit of source per unit of timeline.
    pub const ONE: Self = Self {
        numerator: 1,
        denominator: 1,
    };

    /// The exact ratio `numerator / denominator` between two positive times.
    ///
    /// A clip that keeps its source span while its timeline duration changes
    /// needs exactly this ratio: the new rate is `spanned_source / new_duration`,
    /// which is also `old_rate * old_duration / new_duration` by the clip's own
    /// invariant. The arithmetic stays rational, and a ratio that cannot be
    /// represented in a `u32` pair is an overflow rather than a rounded rate.
    pub fn ratio_between(
        numerator: RationalTime,
        denominator: RationalTime,
    ) -> Result<Self, TimeError> {
        if numerator.is_negative() || denominator.is_negative() {
            return Err(TimeError::NegativeTime);
        }
        if numerator.is_zero() || denominator.is_zero() {
            return Err(TimeError::ZeroRateNumerator);
        }
        let num = i128::from(numerator.numerator)
            .checked_mul(i128::from(denominator.denominator))
            .ok_or(TimeError::ArithmeticOverflow)?;
        let den = i128::from(numerator.denominator)
            .checked_mul(i128::from(denominator.numerator))
            .ok_or(TimeError::ArithmeticOverflow)?;
        let num = u128::try_from(num).map_err(|_| TimeError::ArithmeticOverflow)?;
        let den = u128::try_from(den).map_err(|_| TimeError::ArithmeticOverflow)?;
        let divisor = gcd(num, den);
        let numerator = u32::try_from(num / divisor).map_err(|_| TimeError::ArithmeticOverflow)?;
        let denominator =
            u32::try_from(den / divisor).map_err(|_| TimeError::ArithmeticOverflow)?;
        Self::new(numerator, denominator)
    }

    /// Scales a duration or offset by this rate: `time * rate`.
    ///
    /// A clip that plays at 2x consumes two units of source per unit of timeline, so the
    /// mapping from timeline time to source time is this multiplication and not the
    /// offset alone. It is exact rational arithmetic, never floating point, so a rate
    /// that cannot be represented as a binary fraction still maps without drift.
    pub fn apply(self, time: RationalTime) -> Result<RationalTime, TimeError> {
        let numerator = i128::from(time.numerator)
            .checked_mul(i128::from(self.numerator))
            .ok_or(TimeError::ArithmeticOverflow)?;
        let denominator = u128::from(time.denominator)
            .checked_mul(u128::from(self.denominator))
            .ok_or(TimeError::ArithmeticOverflow)?;
        RationalTime::from_wide(numerator, denominator)
    }

    pub const fn numerator(self) -> u32 {
        self.numerator
    }

    pub const fn denominator(self) -> u32 {
        self.denominator
    }

    /// Returns the greatest frame index whose presentation time is at or before `time`.
    pub fn frame_index_floor(self, time: RationalTime) -> Result<u64, TimeError> {
        let (quotient, _) = self.frame_index_quotient(time)?;
        u64::try_from(quotient).map_err(|_| TimeError::ArithmeticOverflow)
    }

    /// Returns the least frame index whose presentation time is at or after `time`.
    pub fn frame_index_ceil(self, time: RationalTime) -> Result<u64, TimeError> {
        let (quotient, remainder) = self.frame_index_quotient(time)?;
        let rounded = quotient
            .checked_add(if remainder == 0 { 0 } else { 1 })
            .ok_or(TimeError::ArithmeticOverflow)?;
        u64::try_from(rounded).map_err(|_| TimeError::ArithmeticOverflow)
    }

    /// Converts an output frame index to its exact presentation time.
    pub fn frame_time(self, frame_index: u64) -> Result<RationalTime, TimeError> {
        let numerator = i128::from(frame_index)
            .checked_mul(i128::from(self.denominator))
            .ok_or(TimeError::ArithmeticOverflow)?;
        RationalTime::from_wide(numerator, u128::from(self.numerator))
    }

    fn frame_index_quotient(self, time: RationalTime) -> Result<(u128, u128), TimeError> {
        if time.is_negative() {
            return Err(TimeError::NegativeTime);
        }
        let numerator = u128::try_from(time.numerator)
            .map_err(|_| TimeError::ArithmeticOverflow)?
            .checked_mul(u128::from(self.numerator))
            .ok_or(TimeError::ArithmeticOverflow)?;
        let denominator = u128::from(time.denominator)
            .checked_mul(u128::from(self.denominator))
            .ok_or(TimeError::ArithmeticOverflow)?;
        Ok((numerator / denominator, numerator % denominator))
    }
}

impl<'de> Deserialize<'de> for RationalRate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            numerator: u32,
            denominator: u32,
        }

        let value = Repr::deserialize(deserializer)?;
        Self::new(value.numerator, value.denominator).map_err(serde::de::Error::custom)
    }
}

/// A start position and nonnegative duration.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
pub struct TimeRange {
    start: RationalTime,
    duration: RationalTime,
}

impl TimeRange {
    pub fn new(start: RationalTime, duration: RationalTime) -> Result<Self, TimeError> {
        if duration.is_negative() {
            return Err(TimeError::NegativeDuration);
        }

        Ok(Self { start, duration })
    }

    pub const fn start(self) -> RationalTime {
        self.start
    }

    pub const fn duration(self) -> RationalTime {
        self.duration
    }
}

impl<'de> Deserialize<'de> for TimeRange {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Repr {
            start: RationalTime,
            duration: RationalTime,
        }

        let value = Repr::deserialize(deserializer)?;
        Self::new(value.start, value.duration).map_err(serde::de::Error::custom)
    }
}

fn gcd(mut left: u128, mut right: u128) -> u128 {
    while right != 0 {
        (left, right) = (right, left % right);
    }
    left
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeError {
    ZeroDenominator,
    ZeroRateNumerator,
    ZeroRateDenominator,
    ArithmeticOverflow,
    NegativeDuration,
    NegativeTime,
}

impl fmt::Display for TimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ZeroDenominator => "rational denominator must be positive",
            Self::ZeroRateNumerator => "rate numerator must be positive",
            Self::ZeroRateDenominator => "rate denominator must be positive",
            Self::ArithmeticOverflow => "rational time result is outside the supported range",
            Self::NegativeDuration => "time range duration must be nonnegative",
            Self::NegativeTime => "frame timing requires a nonnegative timeline time",
        })
    }
}

impl Error for TimeError {}

#[cfg(test)]
mod tests {
    use super::{RationalRate, RationalTime, TimeError, TimeRange};
    use std::cmp::Ordering;

    fn time(numerator: i64, denominator: u32) -> RationalTime {
        RationalTime::new(numerator, denominator).unwrap()
    }

    fn rate(numerator: u32, denominator: u32) -> RationalRate {
        RationalRate::new(numerator, denominator).unwrap()
    }

    #[test]
    fn rational_values_normalize_and_reject_zero_denominators() {
        assert_eq!(time(1, 2), time(2, 4));
        assert_eq!(time(-2, 4), time(-1, 2));
        assert_eq!(time(0, 123), time(0, 1));
        assert_eq!(time(0, 123).numerator(), 0);
        assert_eq!(time(0, 123).denominator(), 1);
        assert_eq!(RationalTime::new(1, 0), Err(TimeError::ZeroDenominator));
        assert_eq!(RationalRate::new(0, 1), Err(TimeError::ZeroRateNumerator));
        assert_eq!(RationalRate::new(1, 0), Err(TimeError::ZeroRateDenominator));
        assert_eq!(rate(2, 4), rate(1, 2));
    }

    #[test]
    fn video_frame_rates_convert_exactly_to_seconds() {
        assert_eq!(
            RationalTime::from_units(1, rate(24, 1)).unwrap(),
            time(1, 24)
        );
        assert_eq!(
            RationalTime::from_units(1, rate(24_000, 1_001)).unwrap(),
            time(1_001, 24_000)
        );
        assert_eq!(
            RationalTime::from_units(1, rate(30_000, 1_001)).unwrap(),
            time(1_001, 30_000)
        );
        assert_eq!(
            RationalTime::from_units(30_000, rate(30_000, 1_001)).unwrap(),
            time(1_001, 1)
        );
    }

    #[test]
    fn sequence_frame_indices_use_checked_exact_rational_arithmetic() {
        let rate = rate(24_000, 1_001);
        assert_eq!(rate.frame_index_floor(time(1, 1)), Ok(23));
        assert_eq!(rate.frame_index_ceil(time(1, 1)), Ok(24));
        assert_eq!(rate.frame_time(24_000), Ok(time(1_001, 1)));
        assert_eq!(rate.frame_index_floor(time(1_001, 24_000)), Ok(1));
        assert_eq!(rate.frame_index_ceil(time(1_001, 24_000)), Ok(1));
        assert_eq!(rate.frame_index_floor(time(1, 30)), Ok(0));
        assert_eq!(rate.frame_index_ceil(time(1, 30)), Ok(1));
        assert_eq!(
            rate.frame_index_floor(time(-1, 24)),
            Err(TimeError::NegativeTime)
        );
        let wide_rate = RationalRate::new(2, 1).unwrap();
        let high_index = u64::MAX - 1;
        let high_index_time = wide_rate.frame_time(high_index).unwrap();
        assert_eq!(high_index_time, time(i64::MAX, 1));
        assert_eq!(wide_rate.frame_index_floor(high_index_time), Ok(high_index));
        assert_eq!(wide_rate.frame_index_ceil(high_index_time), Ok(high_index));
        assert_eq!(
            RationalRate::new(1, 1).unwrap().frame_time(u64::MAX),
            Err(TimeError::ArithmeticOverflow)
        );
        assert_eq!(
            RationalRate::new(u32::MAX, 1)
                .unwrap()
                .frame_index_floor(time(i64::MAX, 1)),
            Err(TimeError::ArithmeticOverflow)
        );
        assert!(
            serde_json::from_str::<RationalRate>(
                r#"{"numerator":24,"denominator":1,"approximate":true}"#
            )
            .is_err()
        );
    }

    #[test]
    fn audio_sample_rates_convert_exactly_to_seconds() {
        assert_eq!(
            RationalTime::from_units(48_000, rate(48_000, 1)).unwrap(),
            time(1, 1)
        );
        assert_eq!(
            RationalTime::from_units(24_000, rate(48_000, 1)).unwrap(),
            time(1, 2)
        );
    }

    #[test]
    fn addition_and_subtraction_are_exact_and_checked() {
        assert_eq!(time(1, 2).checked_add(time(1, 3)).unwrap(), time(5, 6));
        assert_eq!(time(1, 1).checked_sub(time(1, 3)).unwrap(), time(2, 3));
        assert_eq!(
            time(i64::MAX, 1).checked_add(time(1, 1)),
            Err(TimeError::ArithmeticOverflow)
        );
    }

    #[test]
    fn a_rate_scales_a_time_exactly() {
        let rate = RationalRate::new(2, 1).unwrap();
        // Two units of source per unit of timeline.
        assert_eq!(
            rate.apply(RationalTime::new(3, 2).unwrap()).unwrap(),
            RationalTime::new(3, 1).unwrap()
        );
        // The identity rate changes nothing, which is what every migrated clip has.
        assert_eq!(
            RationalRate::ONE
                .apply(RationalTime::new(7, 3).unwrap())
                .unwrap(),
            RationalTime::new(7, 3).unwrap()
        );
        // A rate that is not a binary fraction stays exact: a third of a second at 3x is
        // exactly one second, with no floating-point residue.
        assert_eq!(
            RationalRate::new(3, 1)
                .unwrap()
                .apply(RationalTime::new(1, 3).unwrap())
                .unwrap(),
            RationalTime::new(1, 1).unwrap()
        );
        // A fractional rate halves the source a second of timeline consumes.
        assert_eq!(
            RationalRate::new(1, 2)
                .unwrap()
                .apply(RationalTime::new(1, 1).unwrap())
                .unwrap(),
            RationalTime::new(1, 2).unwrap()
        );
    }

    #[test]
    fn ordering_compares_exact_rational_values() {
        assert_eq!(time(1, 3).cmp(&time(1, 2)), Ordering::Less);
        assert_eq!(time(1_001, 30_000).cmp(&time(1, 24)), Ordering::Less);
        assert_eq!(time(-1, 3).cmp(&RationalTime::ZERO), Ordering::Less);
    }

    #[test]
    fn time_range_accepts_nonnegative_duration_and_signed_start() {
        let zero = TimeRange::new(time(-1, 2), RationalTime::ZERO).unwrap();
        assert_eq!(zero.start(), time(-1, 2));
        assert_eq!(zero.duration(), RationalTime::ZERO);

        let positive = TimeRange::new(time(1, 3), time(2, 3)).unwrap();
        assert_eq!(positive.duration(), time(2, 3));
        assert_eq!(
            TimeRange::new(time(0, 1), time(-1, 3)),
            Err(TimeError::NegativeDuration)
        );
    }

    #[test]
    fn a_rate_between_two_times_is_exact_and_normalized() {
        assert_eq!(
            RationalRate::ratio_between(time(10, 1), time(20, 1)),
            Ok(rate(1, 2))
        );
        assert_eq!(
            RationalRate::ratio_between(time(10, 1), time(5, 1)),
            Ok(rate(2, 1))
        );
        assert_eq!(
            RationalRate::ratio_between(time(3, 2), time(1, 4)),
            Ok(rate(6, 1))
        );
        assert_eq!(
            RationalRate::ratio_between(time(1, 1), time(-1, 1)),
            Err(TimeError::NegativeTime)
        );
        assert_eq!(
            RationalRate::ratio_between(time(0, 1), time(1, 1)),
            Err(TimeError::ZeroRateNumerator)
        );
        assert_eq!(
            RationalRate::ratio_between(time(1, 1), time(0, 1)),
            Err(TimeError::ZeroRateNumerator)
        );
    }

    #[test]
    fn serde_rejects_invalid_rationals_and_normalizes_valid_ones() {
        let serialized_time = serde_json::to_string(&time(2, 4)).unwrap();
        assert_eq!(serialized_time, r#"{"numerator":1,"denominator":2}"#);
        assert_eq!(
            serde_json::from_str::<RationalTime>(&serialized_time).unwrap(),
            time(1, 2)
        );

        assert!(
            serde_json::from_str::<RationalTime>(r#"{"numerator":1,"denominator":0}"#).is_err()
        );
        assert_eq!(
            serde_json::from_str::<RationalTime>(r#"{"numerator":2,"denominator":4}"#).unwrap(),
            time(1, 2)
        );

        assert!(
            serde_json::from_str::<RationalRate>(r#"{"numerator":0,"denominator":1}"#).is_err()
        );
        assert!(
            serde_json::from_str::<RationalRate>(r#"{"numerator":1,"denominator":0}"#).is_err()
        );
        assert_eq!(
            serde_json::from_str::<RationalRate>(r#"{"numerator":48000,"denominator":48000}"#)
                .unwrap(),
            rate(1, 1)
        );
        let range = TimeRange::new(time(-1, 3), time(2, 3)).unwrap();
        let serialized_range = serde_json::to_string(&range).unwrap();
        assert_eq!(
            serde_json::from_str::<TimeRange>(&serialized_range).unwrap(),
            range
        );
        assert!(serde_json::from_str::<TimeRange>(
            r#"{"start":{"numerator":0,"denominator":1},"duration":{"numerator":-1,"denominator":1}}"#
        )
        .is_err());
    }
}
