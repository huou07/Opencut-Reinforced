//! A tone curve: the grader's shape, stored as points rather than a table.
//!
//! A curve is how a colourist says "keep the shadows where they are, open the
//! midtones, and do not clip the highlights". The alternative — an offset and a
//! gain — cannot bend a shape, and a lookup table cannot be edited after the
//! fact, so this stores the few points a person actually moved and interpolates
//! between them with a monotone cubic.
//!
//! Monotone, not Catmull-Rom, because an interpolating spline that overshoots
//! makes a smooth gradient band in the opposite direction: a curve that goes
//! 0 → 128 → 200 and back down would produce a segment that rises and falls
//! between two points that only rise. Fritsch–Carlson limits the tangents so the
//! interpolant never leaves the interval its endpoints define.
//!
//! Values are 8-bit inputs and outputs, because the frame this runs on is 8-bit
//! RGBA. A 16-bit path would be a different decision and is not pretended here.

use serde::{Deserialize, Serialize};

/// The most points one curve may hold.
///
/// A curve with a point every few levels is a lookup table wearing a curve's
/// clothes, and a person cannot drag 256 handles. Sixteen is more than a grade
/// needs and few enough that a JSON file stays readable.
pub const MAX_CURVE_POINTS: usize = 16;

/// The fewest points a curve may hold. Two points is a straight line, which is
/// still a curve — and an identity curve is written as absent rather than as two
/// points that happen to be diagonal.
pub const MIN_CURVE_POINTS: usize = 2;

/// One handle: an input level and the level it becomes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurvePoint {
    pub input: u8,
    pub output: u8,
}

impl CurvePoint {
    pub const fn new(input: u8, output: u8) -> Self {
        Self { input, output }
    }
}

/// Why a curve was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToneCurveError {
    /// Fewer than two points, or more than the maximum.
    PointCount,
    /// Two points share an input level, so the curve is not a function.
    DuplicateInput,
    /// The points are not in increasing input order.
    OutOfOrder,
}

impl ToneCurveError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::PointCount => "CURVE_POINT_COUNT",
            Self::DuplicateInput => "CURVE_DUPLICATE_INPUT",
            Self::OutOfOrder => "CURVE_OUT_OF_ORDER",
        }
    }

    pub const fn message(self) -> &'static str {
        match self {
            Self::PointCount => "A curve needs between 2 and 16 points.",
            Self::DuplicateInput => "Two curve points cannot share the same input level.",
            Self::OutOfOrder => "Curve points must have increasing input levels.",
        }
    }
}

/// A shape applied to one channel or to all three.
///
/// Points are held in input order. Outside the first and last point the curve
/// holds the nearest output, the same rule a keyframe track follows: a value is
/// never invented beyond what a person stated.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToneCurve {
    points: Vec<CurvePoint>,
}

impl Default for ToneCurve {
    fn default() -> Self {
        Self::identity()
    }
}

impl ToneCurve {
    /// The curve that changes nothing.
    pub fn identity() -> Self {
        Self {
            points: vec![CurvePoint::new(0, 0), CurvePoint::new(255, 255)],
        }
    }

    /// A curve from points, refusing anything that is not a function.
    pub fn new(mut points: Vec<CurvePoint>) -> Result<Self, ToneCurveError> {
        points.sort_by_key(|point| point.input);
        let curve = Self { points };
        curve.validate()?;
        Ok(curve)
    }

    pub fn points(&self) -> &[CurvePoint] {
        &self.points
    }

    /// Whether this curve is a straight line from black to white.
    ///
    /// Checked by sampling rather than by comparing two points, because a curve
    /// spelled `0→0, 128→128, 255→255` is the identity too, and a project that
    /// carries it should not pay for a pass that changes nothing.
    pub fn is_identity(&self) -> bool {
        let table = self.lookup_table();
        (0..256usize).all(|level| table[level] as usize == level)
    }

    /// The curve's complete 8-bit lookup table, computed once.
    ///
    /// Building it evaluates the Hermite spline and its tangents once per
    /// curve rather than once per sample, so a frame-wide grade pays for four
    /// tables instead of a thousand temporary tangent vectors.
    pub fn lookup_table(&self) -> [u8; 256] {
        let tangents = self.tangents();
        let mut table = [0u8; 256];
        for (level, entry) in table.iter_mut().enumerate() {
            *entry = self.sample_with_tangents(level as u8, &tangents);
        }
        table
    }

    pub fn validate(&self) -> Result<(), ToneCurveError> {
        if self.points.len() < MIN_CURVE_POINTS || self.points.len() > MAX_CURVE_POINTS {
            return Err(ToneCurveError::PointCount);
        }
        let mut previous: Option<u8> = None;
        for point in &self.points {
            if let Some(previous) = previous {
                if point.input == previous {
                    return Err(ToneCurveError::DuplicateInput);
                }
                if point.input < previous {
                    return Err(ToneCurveError::OutOfOrder);
                }
            }
            previous = Some(point.input);
        }
        Ok(())
    }

    /// The level this curve maps an input to.
    ///
    /// The interpolant is a monotone cubic Hermite in the Fritsch–Carlson form:
    /// a tangent at every point, limited so no segment can leave the interval its
    /// two endpoints define. Computed per call from the points — sixteen points
    /// costs less than caching a table, and the type must stay `Eq` and cheap to
    /// clone into a project document.
    pub fn sample(&self, input: u8) -> u8 {
        let tangents = self.tangents();
        self.sample_with_tangents(input, &tangents)
    }

    fn sample_with_tangents(&self, input: u8, tangents: &[f64; MAX_CURVE_POINTS]) -> u8 {
        let points = &self.points;
        let last = points.len() - 1;
        let x = f64::from(input);
        if x <= f64::from(points[0].input) {
            return points[0].output;
        }
        if x >= f64::from(points[last].input) {
            return points[last].output;
        }
        let mut segment = 0;
        while segment + 1 < points.len() && f64::from(points[segment + 1].input) < x {
            segment += 1;
        }
        let x0 = f64::from(points[segment].input);
        let x1 = f64::from(points[segment + 1].input);
        let y0 = f64::from(points[segment].output);
        let y1 = f64::from(points[segment + 1].output);
        let width = x1 - x0;
        if width <= 0.0 {
            return points[segment].output;
        }
        let t = (x - x0) / width;
        let t2 = t * t;
        let t3 = t2 * t;
        let value = (2.0 * t3 - 3.0 * t2 + 1.0) * y0
            + (t3 - 2.0 * t2 + t) * width * tangents[segment]
            + (-2.0 * t3 + 3.0 * t2) * y1
            + (t3 - t2) * width * tangents[segment + 1];
        value.round().clamp(0.0, 255.0) as u8
    }

    /// One tangent per point, limited so no segment can overshoot.
    ///
    /// A point whose neighbouring slopes disagree is an extremum, so its tangent
    /// is flat — that single rule is what stops a spline dipping between two
    /// rising points. Otherwise the tangent is the mean of the two slopes, capped
    /// at three times the smaller one, which is the Fritsch–Carlson condition for
    /// monotonicity.
    fn tangents(&self) -> [f64; MAX_CURVE_POINTS] {
        let points = &self.points;
        let last = points.len() - 1;
        let slope = |index: usize| -> f64 {
            let left = &points[index];
            let right = &points[index + 1];
            let width = f64::from(right.input) - f64::from(left.input);
            if width <= 0.0 {
                0.0
            } else {
                (f64::from(right.output) - f64::from(left.output)) / width
            }
        };
        let mut tangents = [0.0f64; MAX_CURVE_POINTS];
        if points.len() < 2 {
            return tangents;
        }
        tangents[0] = slope(0);
        tangents[last] = slope(last - 1);
        #[allow(clippy::needless_range_loop)]
        for index in 1..last {
            let before = slope(index - 1);
            let after = slope(index);
            tangents[index] = if before * after <= 0.0 {
                0.0
            } else {
                let mean = (before + after) / 2.0;
                let cap = 3.0 * before.abs().min(after.abs());
                mean.clamp(-cap, cap)
            };
        }
        tangents
    }
}

/// The four curves a grade can carry: one for luma and one per channel.
///
/// Master first, then per channel, because that is the order a colourist works:
/// shape the picture, then correct the cast. Applying master last would let a
/// per-channel correction undo the shape.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToneCurves {
    #[serde(default)]
    pub master: ToneCurve,
    #[serde(default)]
    pub red: ToneCurve,
    #[serde(default)]
    pub green: ToneCurve,
    #[serde(default)]
    pub blue: ToneCurve,
}

impl ToneCurves {
    /// Whether every curve in the set is a no-op.
    pub fn is_identity(&self) -> bool {
        self.master.is_identity()
            && self.red.is_identity()
            && self.green.is_identity()
            && self.blue.is_identity()
    }

    pub fn validate(&self) -> Result<(), ToneCurveError> {
        for curve in [&self.master, &self.red, &self.green, &self.blue] {
            curve.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_identity_curve_changes_nothing() {
        let curve = ToneCurve::identity();
        for level in 0..=255u8 {
            assert_eq!(curve.sample(level), level, "level {level}");
        }
        assert!(curve.is_identity());
    }

    #[test]
    fn an_identity_spelled_with_a_middle_point_is_still_identity() {
        // A person who dragged the midpoint and put it back leaves this behind;
        // a project paying for a pass that changes nothing is the defect.
        let curve = ToneCurve::new(vec![
            CurvePoint::new(0, 0),
            CurvePoint::new(128, 128),
            CurvePoint::new(255, 255),
        ])
        .expect("valid");
        assert!(curve.is_identity());
    }

    #[test]
    fn a_two_point_curve_is_exactly_the_line_it_states() {
        let curve =
            ToneCurve::new(vec![CurvePoint::new(0, 16), CurvePoint::new(255, 235)]).expect("valid");
        // The midpoint of a straight line is the average of its ends, rounded.
        assert_eq!(curve.sample(0), 16);
        assert_eq!(curve.sample(128), 126);
        assert_eq!(curve.sample(255), 235);
    }

    #[test]
    fn a_curve_holds_its_end_value_beyond_the_last_point() {
        let curve = ToneCurve::new(vec![CurvePoint::new(32, 10), CurvePoint::new(200, 240)])
            .expect("valid");
        assert_eq!(
            curve.sample(0),
            10,
            "below the first point holds the first output"
        );
        assert_eq!(
            curve.sample(255),
            240,
            "above the last point holds the last output"
        );
    }

    #[test]
    fn a_curve_never_overshoots_between_two_rising_points() {
        // The reason for monotone cubic rather than Catmull-Rom: a rising pair of
        // points must not produce a dip, which would band a gradient the wrong
        // way.
        let curve = ToneCurve::new(vec![
            CurvePoint::new(0, 0),
            CurvePoint::new(64, 200),
            CurvePoint::new(128, 210),
            CurvePoint::new(255, 255),
        ])
        .expect("valid");
        let mut previous = 0i16;
        for level in 0..=255u8 {
            let value = i16::from(curve.sample(level));
            assert!(
                value >= previous,
                "level {level} dropped from {previous} to {value}"
            );
            previous = value;
        }
    }

    #[test]
    fn a_curve_refuses_what_is_not_a_function() {
        assert_eq!(
            ToneCurve::new(vec![CurvePoint::new(0, 0)]).err(),
            Some(ToneCurveError::PointCount)
        );
        assert_eq!(
            ToneCurve::new(vec![
                CurvePoint::new(0, 0),
                CurvePoint::new(64, 64),
                CurvePoint::new(64, 90),
            ])
            .err(),
            Some(ToneCurveError::DuplicateInput)
        );
        let mut too_many = Vec::new();
        for index in 0..=MAX_CURVE_POINTS {
            too_many.push(CurvePoint::new((index * 4) as u8, 0));
        }
        assert_eq!(
            ToneCurve::new(too_many).err(),
            Some(ToneCurveError::PointCount)
        );
    }

    #[test]
    fn points_written_out_of_order_are_sorted_rather_than_refused() {
        // A caller that lists 255 before 0 meant the same curve, and refusing it
        // would be a formality rather than a rule.
        let curve =
            ToneCurve::new(vec![CurvePoint::new(255, 255), CurvePoint::new(0, 0)]).expect("valid");
        assert_eq!(curve.points()[0].input, 0);
        assert!(curve.is_identity());
    }

    #[test]
    fn a_curve_set_is_the_identity_only_when_every_curve_is() {
        let mut curves = ToneCurves::default();
        assert!(curves.is_identity());
        curves.blue =
            ToneCurve::new(vec![CurvePoint::new(0, 0), CurvePoint::new(255, 200)]).expect("valid");
        assert!(!curves.is_identity(), "one channel is enough to be a grade");
        curves.blue = ToneCurve::identity();
        assert!(curves.is_identity());
    }
}
