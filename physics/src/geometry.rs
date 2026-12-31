use crate::polynomial::Poly;
use crate::{Scalar, Time};
use std::array;
use std::sync::Arc;

pub type Vector = [Scalar; 3];
pub type Quaternion = [Scalar; 4];

/// World-space pivot and a nonzero quaternion in [w, x, y, z] order.
/// Quaternion endpoints are interpolated as supplied, then normalized.
#[derive(Clone, Debug)]
pub struct Pose {
    pub pivot: Vector,
    pub rotation: Quaternion,
}

/// A solid box with a local center offset from its pivot. The pivot moves
/// linearly. Keeping the offset local makes the center follow a real arc.
#[derive(Clone, Debug)]
pub struct Motion {
    half: Vector,
    offset: Vector,
    start: Pose,
    end: Pose,
    // The endpoints describe the physical suffix, even if it starts
    // partway through the tick. Bounds must never include extrapolation.
    revision: Option<Arc<Revision>>,
}

#[derive(Clone, Debug)]
struct Revision {
    at: Time,
    // Keep the unsampled trajectory for the shared boundary. Using its
    // original SAT polynomials avoids introducing algebraic coefficients.
    previous: Motion,
}

impl Motion {
    pub fn may_overlap(&self, other: &Self) -> bool {
        let a = self.bounds();
        let b = other.bounds();
        (0..3).all(|axis| a[axis].0 <= b[axis].1 && b[axis].0 <= a[axis].1)
    }

    /// Each corner follows a short rotation arc around the moving pivot.
    /// The arc stays within its sagitta of the chord between its endpoints.
    /// Bound the pivot independently because normalized interpolation need
    /// not advance along the chord at the same rate as the translation.
    pub fn bounds(&self) -> [(f64, f64); 3] {
        let normalize = |q: [f64; 4]| {
            let norm = q.into_iter().fold(0_f64, f64::hypot);
            q.map(|v| v / norm)
        };
        let a = normalize(self.start.rotation.each_ref().map(Scalar::sample));
        let b = normalize(self.end.rotation.each_ref().map(Scalar::sample));
        let half = self.half.each_ref().map(Scalar::sample);
        let offset = self.offset.each_ref().map(Scalar::sample);
        let rotated = |[w, x, y, z]: [f64; 4]| {
            let axes = [
                [
                    1. - 2. * (y * y + z * z),
                    2. * (x * y - w * z),
                    2. * (x * z + w * y),
                ],
                [
                    2. * (x * y + w * z),
                    1. - 2. * (x * x + z * z),
                    2. * (y * z - w * x),
                ],
                [
                    2. * (x * z - w * y),
                    2. * (y * z + w * x),
                    1. - 2. * (x * x + y * y),
                ],
            ];
            axes.map(|axis| {
                let center = (0..3).map(|k| axis[k] * offset[k]).sum::<f64>();
                let extent = (0..3).map(|k| axis[k].abs() * half[k]).sum::<f64>();
                (center - extent, center + extent)
            })
        };
        let first = rotated(a);
        let last = rotated(b);
        let radius = (0..3).fold(0_f64, |r, i| r.hypot(half[i] + offset[i].abs()));
        // The quaternion angle is half the angle swept by the corner.
        // 1 - cos(angle) equals half the squared quaternion chord.
        let sagitta = 0.5 * radius * (0..4).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>();
        array::from_fn(|i| {
            let start = self.start.pivot[i].sample();
            let end = self.end.pivot[i].sample();
            let arc = if i == 1 && self.upright() {
                0.
            } else {
                sagitta
            };
            let margin = 64. * f64::EPSILON * (1. + start.abs() + end.abs() + radius);
            let low = start.min(end) + first[i].0.min(last[i].0) - arc - margin;
            let high = start.max(end) + first[i].1.max(last[i].1) + arc + margin;
            if low.is_finite() && high.is_finite() {
                (low, high)
            } else {
                (f64::NEG_INFINITY, f64::INFINITY)
            }
        })
    }

    /// A point moving along a segment, for visibility and path queries.
    pub fn segment(from: Vector, to: Vector) -> Self {
        let pose = |pivot| Pose {
            pivot,
            rotation: [1.into(), 0.into(), 0.into(), 0.into()],
        };
        Self {
            half: std::array::from_fn(|_| 0.into()),
            offset: std::array::from_fn(|_| 0.into()),
            start: pose(from),
            end: pose(to),
            revision: None,
        }
    }

    /// Translate the whole path, preserving its start on the tick clock.
    pub fn translated(&self, displacement: &Vector) -> Self {
        let mut shifted = self.clone();
        for pose in [&mut shifted.start, &mut shifted.end] {
            for (p, d) in pose.pivot.iter_mut().zip(displacement) {
                *p = &*p + d;
            }
        }
        if let Some(revision) = &mut shifted.revision {
            let revision = Arc::make_mut(revision);
            revision.previous = revision.previous.translated(displacement);
        }
        shifted
    }

    /// Start a replacement path at the current pose, aiming at the new
    /// endpoint over the remaining fraction of this tick.
    pub fn retarget(&self, at: &Time, end: &Motion) -> Self {
        let mut end = end.end.clone();
        if self.end.pivot == end.pivot
            && (self.end.rotation == end.rotation
                || self
                    .end
                    .rotation
                    .iter()
                    .zip(&end.rotation)
                    .all(|(a, b)| *a == -b))
        {
            return self.clone();
        }
        let start = self.sample_pose(at);
        if *at == Time::at(1.into()) {
            end = start.clone();
        } else if start
            .rotation
            .iter()
            .zip(&end.rotation)
            .fold(Scalar::from(0), |sum, (a, b)| &sum + &(a * b))
            .sign()
            .is_lt()
        {
            end.rotation = end.rotation.map(|q| -&q);
        }
        Self {
            start,
            end,
            revision: Some(Arc::new(Revision {
                at: at.clone(),
                previous: self.before(at).clone(),
            })),
            ..self.clone()
        }
    }

    fn origin(&self) -> Option<&Time> {
        self.revision.as_ref().map(|revision| &revision.at)
    }

    /// Whether the current trajectory starts with a revision at this instant.
    pub fn revised_at(&self, time: &Time) -> bool {
        self.origin() == Some(time)
    }

    fn before(&self, at: &Time) -> &Self {
        match &self.revision {
            Some(revision) if revision.at == *at => &revision.previous,
            _ => self,
        }
    }

    fn local_time(&self, t: &Scalar) -> Scalar {
        let Some(origin) = self.origin() else {
            return t.clone();
        };
        let start = origin.exact_value();
        if t <= &start {
            0.into()
        } else if *t == Scalar::from(1) {
            1.into()
        } else {
            &(t - &start) / &(&Scalar::from(1) - &start)
        }
    }

    // A replacement path starts from a sampled joint pose. Its origin
    // and all contacts still use the exact tick clock.
    fn sample_pose(&self, at: &Time) -> Pose {
        if self.stationary() || self.origin() == Some(at) || at.is_start() {
            return self.start.clone();
        }
        if *at == Time::at(1.into()) {
            return self.end.clone();
        }
        self.interpolate(&at.pose_fraction(self.origin()))
    }

    fn suffix(&self, start: &Time) -> Self {
        Self {
            start: self.sample_pose(start),
            revision: None,
            ..self.clone()
        }
    }

    pub(crate) fn prefix(&self, t: &Scalar) -> Self {
        Self {
            end: self.pose(t),
            ..self.clone()
        }
    }

    pub(crate) fn stationary(&self) -> bool {
        self.fixed_pivot() && self.start.rotation == self.end.rotation
    }

    pub(crate) fn fixed_pivot(&self) -> bool {
        self.start.pivot == self.end.pivot
    }

    fn upright(&self) -> bool {
        [&self.start, &self.end]
            .iter()
            .all(|p| p.rotation[1].is_zero() && p.rotation[3].is_zero())
    }

    pub(crate) fn remaining(&self, t: &Scalar, displacement: &Vector, hold: bool) -> Self {
        let start = self.pose(t);
        let mut end = if hold {
            start.clone()
        } else {
            self.end.clone()
        };
        end.pivot = array::from_fn(|i| &start.pivot[i] + &displacement[i]);
        Self {
            start,
            end,
            ..self.clone()
        }
    }

    pub(crate) fn restart_at_grip(
        &self,
        grip_offset: &Vector,
        start: Pose,
        end: Pose,
    ) -> Result<Self, &'static str> {
        let offset = array::from_fn(|i| &self.offset[i] - &grip_offset[i]);
        Self::new(self.half.clone(), offset, start, end)
    }

    pub(crate) fn reversed_from(&self, contact: &Scalar, shoulder_end: Vector) -> Self {
        let mut end = self.start.clone();
        end.pivot = shoulder_end;
        // Keep the unnormalized quaternion at contact. Interpolating it
        // back to q(0) gives q(contact * (1 - progress)) identically.
        Self {
            start: self.pose(contact),
            end,
            ..self.clone()
        }
    }

    pub fn new(half: Vector, offset: Vector, start: Pose, end: Pose) -> Result<Self, &'static str> {
        if half.iter().any(|v| !v.sign().is_gt()) {
            return Err("half extents must be positive");
        }
        if [&start, &end]
            .iter()
            .any(|pose| pose.rotation.iter().all(Scalar::is_zero))
        {
            return Err("zero quaternion");
        }
        let dot = start
            .rotation
            .iter()
            .zip(&end.rotation)
            .fold(Scalar::from(0), |sum, (a, b)| &sum + &(a * b));
        if dot.sign().is_lt() {
            return Err("choose quaternion endpoints on the same hemisphere");
        }
        Ok(Self {
            half,
            offset,
            start,
            end,
            revision: None,
        })
    }

    /// Evaluate an exact pose in the coefficient field. A root outside
    /// that field must remain symbolic rather than being rounded here.
    pub fn pose(&self, t: &Scalar) -> Pose {
        let t = self.local_time(t);
        self.interpolate(&t)
    }

    fn interpolate(&self, t: &Scalar) -> Pose {
        let lerp = |a: &Scalar, b: &Scalar| a + &(&(b - a) * t);
        Pose {
            pivot: array::from_fn(|i| lerp(&self.start.pivot[i], &self.end.pivot[i])),
            rotation: array::from_fn(|i| lerp(&self.start.rotation[i], &self.end.rotation[i])),
        }
    }

    pub fn center(&self, t: &Scalar) -> Vector {
        self.point(&self.offset, t)
    }

    pub(crate) fn point(&self, offset: &Vector, t: &Scalar) -> Vector {
        let t = self.local_time(t);
        let shape = Shape::at_offset(self, offset);
        let denominator = shape.denominator.value(&t);
        shape.center.map(|p| &p.value(&t) / &denominator)
    }
}

type Axis = [Poly; 3];

fn dot(a: &Axis, b: &Axis) -> Poly {
    a[0].mul(&b[0]).add(&a[1].mul(&b[1])).add(&a[2].mul(&b[2]))
}

fn cross(a: &Axis, b: &Axis) -> Axis {
    array::from_fn(|i| {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        a[j].mul(&b[k]).sub(&a[k].mul(&b[j]))
    })
}

// The center and the three rotation columns share the strictly positive
// denominator q·q. No square root or division is needed in the SAT tests.
struct Shape {
    denominator: Poly,
    center: Axis,
    axes: [Axis; 3],
}

impl Shape {
    fn at_offset(motion: &Motion, offset: &Vector) -> Self {
        let q: [Poly; 4] =
            array::from_fn(|i| Poly::linear(&motion.start.rotation[i], &motion.end.rotation[i]));
        let [w, x, y, z] = &q;
        let squared = q.each_ref().map(|v| v.mul(v));
        let denominator = squared
            .iter()
            .fold(Poly::constant(0.into()), |s, v| s.add(v));
        let twice = |a: &Poly, b: &Poly| a.mul(b).scale(&2.into());
        let diagonal =
            |i: usize, j: usize| denominator.sub(&squared[i].add(&squared[j]).scale(&2.into()));
        let axes = [
            [
                diagonal(2, 3),
                twice(x, y).add(&twice(w, z)),
                twice(x, z).sub(&twice(w, y)),
            ],
            [
                twice(x, y).sub(&twice(w, z)),
                diagonal(1, 3),
                twice(y, z).add(&twice(w, x)),
            ],
            [
                twice(x, z).add(&twice(w, y)),
                twice(y, z).sub(&twice(w, x)),
                diagonal(1, 2),
            ],
        ];
        let center = array::from_fn(|i| {
            let pivot = Poly::linear(&motion.start.pivot[i], &motion.end.pivot[i]);
            axes.iter()
                .zip(offset)
                .fold(pivot.mul(&denominator), |sum, (axis, offset)| {
                    sum.add(&axis[i].scale(offset))
                })
        });
        Self {
            denominator,
            center,
            axes,
        }
    }
}

// An axis separates the boxes iff |distance| > sum |support_i|.
// All terms have the same positive denominator. A zero cross product
// imposes no constraint, including at isolated instants of parallelism.
struct Projection {
    axis: Axis,
    distance: Poly,
    support: Vec<Poly>,
}

impl Projection {
    // A fixed wall face with a nonnegative gap throughout the return
    // excludes penetration, even if the blade starts on that face.
    fn clear_face(&self) -> bool {
        let Some(sign) = self.distance.unit_sign() else {
            return false;
        };
        let mut gap = if sign.is_lt() {
            self.distance.scale(&(-1).into())
        } else {
            self.distance.clone()
        };
        // A rotating edge can change sign even when every corner stays
        // outside the wall. Check both signs for those support terms.
        let mut uncertain = Vec::new();
        for term in &self.support {
            match term.unit_sign() {
                Some(std::cmp::Ordering::Less) => gap = gap.add(term),
                Some(_) => gap = gap.sub(term),
                None => uncertain.push(term),
            }
        }
        fn clear(gap: &Poly, remaining: &[&Poly]) -> bool {
            if let Some((term, rest)) = remaining.split_first() {
                clear(&gap.add(term), rest) && clear(&gap.sub(term), rest)
            } else {
                gap.unit_sign().is_some_and(|s| !s.is_lt())
            }
        }
        clear(&gap, &uncertain)
    }
    fn bound(&self) -> std::cmp::Ordering {
        // All binomial coefficients divide the factorial of the largest
        // degree. Scale every bound together to keep dyadic inputs dyadic.
        let degree = std::iter::once(&self.distance)
            .chain(&self.support)
            .map(Poly::degree)
            .max()
            .unwrap();
        let scale = (1..=degree as i64).product();
        let (min, max) = self.distance.unit_abs_bounds(scale);
        let (lo, hi) = self
            .support
            .iter()
            .fold((Scalar::from(0), Scalar::from(0)), |(a, b), p| {
                let (l, h) = p.unit_abs_bounds(scale);
                (&a + &l, &b + &h)
            });
        if min > hi {
            std::cmp::Ordering::Greater
        } else if max < lo {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    }

    fn gap_sign(&self, time: &Time) -> std::cmp::Ordering {
        if time.is_start() {
            let support = self.support.iter().fold(Scalar::from(0), |sum, term| {
                &sum + &term.constant_term().abs()
            });
            return self.distance.constant_term().abs().cmp(&support);
        }
        if let Some(t) = time.explicit() {
            let support = self
                .support
                .iter()
                .fold(Scalar::from(0), |sum, term| &sum + &term.value(t).abs());
            return self.distance.value(t).abs().cmp(&support);
        }
        let gap = self.gap(|p| time.sign(p));
        time.sign(&gap)
    }

    fn penetration(&self, time: &Time) -> bool {
        self.gap_sign(time).is_lt() || self.axis.iter().all(|p| time.sign(p).is_eq())
    }

    fn enters_at_start(&self, start: &Time) -> bool {
        match self.gap_sign(start) {
            std::cmp::Ordering::Less => true,
            std::cmp::Ordering::Greater => false,
            std::cmp::Ordering::Equal => {
                self.axis.iter().all(Poly::is_zero)
                    || self.gap(Poly::initial_sign).initial_sign().is_lt()
            }
        }
    }

    // Orient the separating axis toward the obstacle. A vanishing edge
    // cross product carries no direction at the instant of contact.
    fn normal(&self, time: &Time, t: &Scalar) -> Option<Vector> {
        if !self.gap_sign(time).is_eq() {
            return None;
        }
        let sign = time.sign(&self.distance);
        if sign.is_eq() {
            return None;
        }
        Some(self.axis.each_ref().map(|p| {
            let component = p.value(t);
            if sign.is_lt() {
                -&component
            } else {
                component
            }
        }))
    }

    fn gap(&self, sign: impl Fn(&Poly) -> std::cmp::Ordering) -> Poly {
        let absolute = |p: &Poly| {
            if sign(p).is_lt() {
                p.scale(&(-1).into())
            } else {
                p.clone()
            }
        };
        self.support
            .iter()
            .fold(absolute(&self.distance), |d, p| d.sub(&absolute(p)))
    }

    fn term_cuts(&self, start: Time) -> Vec<Time> {
        let mut cuts = vec![start.clone(), Time::at(1.into())];
        for term in std::iter::once(&self.distance).chain(&self.support) {
            // A weak sign on the whole interval excludes interior roots
            // unless the term vanishes identically.
            if term.unit_sign().is_none() {
                cuts.extend(Time::roots(term).into_iter().filter(|t| t > &start));
            }
        }
        cuts.sort();
        cuts.dedup();
        cuts
    }

    fn candidates(&self, times: &mut Vec<Time>) {
        // Between consecutive zeros of the projected terms their signs
        // are fixed. Solve the resulting polynomial, including tangencies.
        let cuts = self.term_cuts(Time::at(0.into()));
        for pair in cuts.windows(2) {
            let sample = pair[0].between(&pair[1]);
            let gap = self.gap(|p| p.value(&sample).sign());
            times.extend(
                Time::roots(&gap)
                    .into_iter()
                    .filter(|t| pair[0] < *t && *t < pair[1]),
            );
        }
        times.extend(cuts);
    }

    fn next_touch(&self, after: &Time) -> Option<Time> {
        // Between consecutive term zeros the signed gap is a polynomial.
        // Its first zero is contact, including a tangency or a zero at
        // the interval endpoint. No other roots need to be tested there.
        let cuts = self.term_cuts(after.clone());
        for pair in cuts.windows(2) {
            let sample = pair[0].between(&pair[1]);
            let gap = self.gap(|p| p.value(&sample).sign());
            if let Some(hit) = Time::roots(&gap)
                .into_iter()
                .find(|t| pair[0] < *t && *t <= pair[1])
            {
                return Some(hit);
            }
        }
        None
    }
}

fn projections(a: &Motion, b: &Motion, returning: bool) -> Option<Vec<Projection>> {
    project(a, b, returning, |_| true)
}

fn project(
    a: &Motion,
    b: &Motion,
    returning: bool,
    mut accept: impl FnMut(&Projection) -> bool,
) -> Option<Vec<Projection>> {
    let first = Shape::at_offset(a, &a.offset);
    let second = Shape::at_offset(b, &b.offset);
    let upright = a.upright() && b.upright();
    let mut result = Vec::new();
    let mut consider = |projection: Projection, wall_face: bool| {
        if returning && wall_face && projection.clear_face() {
            return false;
        }
        match projection.bound() {
            std::cmp::Ordering::Greater => return false,
            std::cmp::Ordering::Less => (),
            std::cmp::Ordering::Equal => {
                if !accept(&projection) {
                    return false;
                }
                result.push(projection);
            }
        }
        true
    };
    // A face normal is orthogonal to the other two columns of its own
    // rotation. Project the other box directly in that frame. This cancels
    // the quaternion norm algebraically, without polynomial division.
    let norm = first.denominator.mul(&second.denominator);
    // Both face tests and all nine edge tests use these same nine products.
    let products: [[Poly; 3]; 3] =
        array::from_fn(|i| array::from_fn(|j| dot(&first.axes[i], &second.axes[j])));
    for (shape, motion, other, other_motion, wall_face) in [
        (&second, b, &first, a, true),
        (&first, a, &second, b, false),
    ] {
        let relative = array::from_fn(|i| {
            let pivot = Poly::linear(&motion.start.pivot[i], &motion.end.pivot[i]);
            other.center[i].sub(&pivot.mul(&other.denominator))
        });
        for (i, axis) in shape.axes.iter().enumerate() {
            if upright && !wall_face && i == 1 {
                continue;
            }
            let distance = dot(&relative, axis).sub(&norm.scale(&motion.offset[i]));
            let mut support = vec![norm.scale(&motion.half[i])];
            for (j, half) in other_motion.half.iter().enumerate() {
                let product = if wall_face {
                    &products[j][i]
                } else {
                    &products[i][j]
                };
                let term = product.scale(half);
                if !term.is_zero() {
                    support.push(term);
                }
            }
            let projection = Projection {
                distance: if wall_face {
                    distance.scale(&(-1).into())
                } else {
                    distance
                },
                axis: axis.clone(),
                support,
            };
            if !consider(projection, wall_face) {
                return None;
            }
        }
    }
    // With a shared vertical axis every nonzero edge cross product
    // is parallel to an existing face normal, including at a graze.
    if !upright {
        let delta = array::from_fn(|i| {
            Poly::linear(&b.start.pivot[i], &b.end.pivot[i])
                .sub(&Poly::linear(&a.start.pivot[i], &a.end.pivot[i]))
        });
        for (i, x) in first.axes.iter().enumerate() {
            for (j, y) in second.axes.iter().enumerate() {
                let axis = cross(x, y);
                if axis.iter().all(Poly::is_zero) {
                    continue;
                }
                let mut distance = dot(&delta, &axis);
                let mut support = Vec::with_capacity(4);
                // A rotation's columns have a common scale d. Crossing two
                // consecutive columns gives d times the third. Cancel d in
                // the offset and support projections before isolating roots.
                for (motion, index, product) in [
                    (a, i, [&products[0][j], &products[1][j], &products[2][j]]),
                    (b, j, [&products[i][0], &products[i][1], &products[i][2]]),
                ] {
                    let next = (index + 1) % 3;
                    let last = (index + 2) % 3;
                    let positive = product[last];
                    let negative = product[next];
                    distance = distance
                        .add(&positive.scale(&motion.offset[next]))
                        .sub(&negative.scale(&motion.offset[last]));
                    for (term, extent) in [
                        (positive, &motion.half[next]),
                        (negative, &motion.half[last]),
                    ] {
                        if !term.is_zero() {
                            support.push(term.scale(extent));
                        }
                    }
                }
                if !consider(
                    Projection {
                        distance,
                        axis,
                        support,
                    },
                    false,
                ) {
                    return None;
                }
            }
        }
    }
    Some(result)
}

/// Closed interval of intersection. A grazing contact has equal endpoints.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Contact {
    pub start: Time,
    pub end: Time,
}

fn candidates(axes: &[Projection]) -> Vec<Time> {
    let mut times = vec![Time::at(0.into()), Time::at(1.into())];
    for axis in axes {
        axis.candidates(&mut times);
    }
    times.sort();
    times.dedup();
    times
}

/// Find the first intersection without solving the entire overlap interval.
pub fn first_contact(a: &Motion, b: &Motion) -> Option<Time> {
    first_contact_from(a, b, &Time::at(0.into()))
}

/// Find the first intersection in the closed interval [start, 1] on the
/// original motion timeline. Existing overlap counts as contact at start.
pub fn first_contact_from(a: &Motion, b: &Motion, start: &Time) -> Option<Time> {
    if start < &Time::at(0.into()) || start > &Time::at(1.into()) {
        return None;
    }
    if let Some(origin) = a.origin().into_iter().chain(b.origin()).max() {
        if start <= origin && touches_at_change(a.before(origin), b.before(origin), origin) {
            return Some(origin.clone());
        }
        let a = a.suffix(origin);
        let b = b.suffix(origin);
        let local = start.within_suffix(origin);
        let contact = first_touch(&a, &b, local.clone())?;
        if contact == local {
            return Some(start.max(origin).clone());
        }
        return Some(contact.on_suffix(origin));
    }
    first_touch(a, b, start.clone())
}

fn touches_at_change(a: &Motion, b: &Motion, at: &Time) -> bool {
    let touches = |a: &Motion, b: &Motion, time: &Time| {
        project(a, b, false, |axis| !axis.gap_sign(time).is_gt()).is_some()
    };
    // A previous suffix hit was solved on a common physical segment.
    // Reuse exactly those coefficients and the isolated local root.
    if let Some(origin) = a.origin().into_iter().chain(b.origin()).max() {
        if let Some(local) = at.local_contact(origin) {
            return touches(&a.suffix(origin), &b.suffix(origin), local);
        }
    }
    match (a.origin(), b.origin()) {
        (None, None) => touches(a, b, at),
        (Some(t), Some(u)) if t == u => touches(a, b, &at.within_suffix(t)),
        _ => {
            // Different clocks: hold the later segment at its exact pose
            // while evaluating the other trajectory on its own clock.
            let (moving, fixed) = if a.origin() < b.origin() {
                (a, b)
            } else {
                (b, a)
            };
            let mut fixed = fixed.clone();
            fixed.start = fixed.pose(&at.exact_value());
            fixed.end = fixed.start.clone();
            let time = moving
                .origin()
                .map_or_else(|| at.clone(), |t| at.within_suffix(t));
            touches(moving, &fixed, &time)
        }
    }
}

fn first_touch(a: &Motion, b: &Motion, mut time: Time) -> Option<Time> {
    // A separating axis excludes contact from the current time until its
    // next zero. Only isolate roots for axes that still separate the boxes.
    let mut last = None;
    let mut count = 0;
    let axes = project(a, b, false, |axis| {
        if axis.gap_sign(&time).is_gt() {
            let Some(hit) = axis.next_touch(&time) else {
                return false;
            };
            time = hit;
            last = Some(count);
        }
        count += 1;
        true
    })?;
    // Axes after the last advance were already checked at this time.
    let Some(touching) = last else {
        return Some(time);
    };
    finish_touch(&axes, time, Some(touching))
}

fn finish_touch(axes: &[Projection], mut time: Time, mut touching: Option<usize>) -> Option<Time> {
    let mut limit = touching.unwrap_or(axes.len());
    while let Some(i) =
        (0..limit).find(|i| Some(*i) != touching && axes[*i].gap_sign(&time).is_gt())
    {
        time = axes[i].next_touch(&time)?;
        touching = Some(i);
        limit = axes.len();
    }
    Some(time)
}

/// Return every connected contact interval, including initial overlap and
/// persistent contact. Times are fractions of the common interval [0, 1].
pub fn contacts(a: &Motion, b: &Motion) -> Vec<Contact> {
    let Some(axes) = projections(a, b, false) else {
        return Vec::new();
    };
    let times = candidates(&axes);
    let overlaps = |t: &Time| axes.iter().all(|axis| !axis.gap_sign(t).is_gt());
    let mut result = Vec::new();
    let mut start = None;
    for (i, time) in times.iter().enumerate() {
        if start.is_none() && overlaps(time) {
            start = Some(time.clone());
        }
        if start.is_some()
            && !times
                .get(i + 1)
                .is_some_and(|next| overlaps(&Time::at(time.between(next))))
        {
            result.push(Contact {
                start: start.take().unwrap(),
                end: time.clone(),
            });
        }
    }
    result
}

pub(crate) struct WallHit {
    pub time: Time,
    pub normals: Vec<Vector>,
}

/// Test a return or translation without computing the impact time or normal
/// when the final pose already proves that the path enters the obstacle.
pub fn clear_path(body: &Motion, wall: &Motion) -> bool {
    let Some(axes) = projections(body, wall, true) else {
        return true;
    };
    let end = Time::at(1.into());
    if axes.iter().all(|axis| axis.penetration(&end)) {
        return false;
    }
    matches!(wall_entry(&axes, false), Ok(None))
}

/// A slash stops at first touch, including a graze. During return only
/// entry into the interior blocks movement. Persistent face contact and
/// separation are legal, even if a segment starts on the wall.
pub(crate) fn wall_hit(
    body: &Motion,
    wall: &Motion,
    outward: bool,
) -> Result<Option<WallHit>, &'static str> {
    let Some(axes) = projections(body, wall, !outward) else {
        return Ok(None);
    };
    Ok(wall_entry(&axes, outward)?.map(|time| impact(&axes, time)))
}

fn wall_entry(axes: &[Projection], outward: bool) -> Result<Option<Time>, &'static str> {
    let Some(first) = finish_touch(axes, Time::at(0.into()), None) else {
        return Ok(None);
    };
    let inside = |t: &Time| axes.iter().all(|axis| axis.penetration(t));
    if first.is_start() {
        if inside(&first) {
            return Err("weapon starts inside terrain");
        }
        // A contact can already be blocking at the start of a return.
        // Inspect the signs immediately to the right of zero before
        // isolating every possible contact for the rest of the segment.
        if axes.iter().all(|axis| axis.enters_at_start(&first)) {
            return Ok(Some(first));
        }
        // A separating or tangent face stays clear for the rest of a
        // translation. Only rotation can bring the boxes back together.
        if axes
            .iter()
            .all(|axis| axis.distance.degree() <= 1 && axis.support.iter().all(Poly::is_constant))
        {
            return Ok(None);
        }
    } else if outward {
        // A fresh hit ends the slash even on a graze.
        return Ok(Some(first));
    }
    let times = candidates(axes);
    let touches = |t: &Time| axes.iter().all(|axis| !axis.gap_sign(t).is_gt());
    for (i, time) in times.iter().enumerate() {
        if !touches(time) {
            continue;
        }
        let entering = times
            .get(i + 1)
            .is_some_and(|next| inside(&Time::at(time.between(next))));
        let fresh = outward && i > 0 && !touches(&Time::at(times[i - 1].between(time)));
        if !(entering || fresh) {
            continue;
        }
        return Ok(Some(time.clone()));
    }
    Ok(None)
}

fn impact(axes: &[Projection], time: Time) -> WallHit {
    let t = time.exact_value();
    let normals = axes
        .iter()
        .filter_map(|axis| axis.normal(&time, &t))
        .collect();
    WallHit { time, normals }
}
