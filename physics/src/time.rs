use crate::polynomial::{Poly, Sturm};
use crate::Scalar;
use std::cmp::Ordering;
use std::sync::{Arc, OnceLock};

/// A fraction of the supplied motion interval. Comparison is exact, even
/// when two different polynomials describe the same contact instant.
#[derive(Clone, Debug)]
pub struct Time {
    lo: Scalar,
    hi: Scalar,
    // If lo < hi, this polynomial has exactly one simple root in
    // (lo, hi), with neither endpoint a root. Otherwise lo is the time.
    root: Option<Arc<Poly>>,
    // A mapped contact has an exact scalar value. Keep its local root
    // and a certified tick bracket to avoid repeated field divisions.
    suffix: Option<Arc<Suffix>>,
    // Display samples never participate in exact comparisons. A pose
    // typically reads the same contact root for all of its coordinates.
    sample: OnceLock<Scalar>,
}

#[derive(Debug)]
struct Suffix {
    origin: Time,
    local: Time,
    lo: Scalar,
    hi: Scalar,
}

fn midpoint(lo: &Scalar, hi: &Scalar) -> Scalar {
    &(lo + hi) / &Scalar::from(2)
}

impl Time {
    pub(crate) fn is_start(&self) -> bool {
        self.root.is_none() && self.lo.is_zero()
    }

    pub fn at(value: Scalar) -> Self {
        Self {
            lo: value.clone(),
            hi: value,
            root: None,
            suffix: None,
            sample: OnceLock::new(),
        }
    }

    pub fn bounds(&self) -> (&Scalar, &Scalar) {
        (&self.lo, &self.hi)
    }

    pub(crate) fn explicit(&self) -> Option<&Scalar> {
        (self.root.is_none() && self.suffix.is_none()).then_some(&self.lo)
    }

    pub fn exact_value(&self) -> Scalar {
        match &self.root {
            Some(_) => Scalar::at_root(Arc::new(self.clone()), Poly::linear(&0.into(), &1.into())),
            None => self.lo.clone(),
        }
    }

    // Keep the change time symbolic when moving between the physical
    // segment's [0, 1] parameter and the original tick clock.
    pub(crate) fn within_suffix(&self, origin: &Self) -> Self {
        if let Some(local) = self.local_contact(origin) {
            return local.clone();
        }
        if self <= origin {
            return Self::at(0.into());
        }
        let start = origin.exact_value();
        Self::at(&(&self.exact_value() - &start) / &(&Scalar::from(1) - &start))
    }

    pub(crate) fn local_contact(&self, origin: &Self) -> Option<&Self> {
        self.suffix
            .as_ref()
            .filter(|suffix| suffix.origin == *origin)
            .map(|suffix| &suffix.local)
    }

    // Keep an explicit fraction such as 1/3 exact. Only a new path
    // involving algebraic contact roots needs a sampled coefficient.
    pub(crate) fn pose_fraction(&self, origin: Option<&Self>) -> Scalar {
        let Some(origin) = origin else {
            if self.suffix.is_none() {
                return self.sample();
            }
            return Scalar::from_sample(self.sample().sample()).expect("finite tick fraction");
        };
        let local = self.within_suffix(origin);
        if self.root.is_none()
            && self.suffix.is_none()
            && origin.root.is_none()
            && origin.suffix.is_none()
        {
            return local.exact_value();
        }
        Scalar::from_sample(local.sample().sample()).expect("finite tick fraction")
    }

    pub(crate) fn on_suffix(&self, origin: &Self) -> Self {
        if self.is_start() {
            return origin.clone();
        }
        let start = origin.exact_value();
        let duration = &Scalar::from(1) - &start;
        let mut result = Self::at(&(&self.exact_value() * &duration) + &start);
        let (a, b) = origin.bracket();
        let (lo, hi) = self.bracket();
        let map = |t: &Scalar, u: &Scalar| t + &(u * &(&Scalar::from(1) - t));
        result.suffix = Some(Arc::new(Suffix {
            origin: origin.clone(),
            local: self.clone(),
            lo: map(a, lo),
            hi: map(b, hi),
        }));
        result
    }

    fn bracket(&self) -> (&Scalar, &Scalar) {
        self.suffix
            .as_ref()
            .map_or_else(|| self.bounds(), |suffix| (&suffix.lo, &suffix.hi))
    }

    pub(crate) fn modulus(&self) -> &Poly {
        self.root
            .as_deref()
            .expect("only isolated roots have a modulus")
    }

    // Narrow an isolated root using an estimate only when the exact
    // polynomial certifies opposite signs at the two new endpoints.
    fn narrow(&mut self) -> bool {
        let Some(poly) = &self.root else { return false };
        let estimate = poly.estimate(self.lo.sample(), self.hi.sample());
        let tolerance = 8. * f64::EPSILON;
        let (Some(lo), Some(hi)) = (
            Scalar::from_sample(estimate - tolerance),
            Scalar::from_sample(estimate + tolerance),
        ) else {
            return false;
        };
        let lo = lo.max(self.lo.clone());
        let hi = hi.min(self.hi.clone());
        if lo >= hi || poly.value(&lo).sign() == poly.value(&hi).sign() {
            return false;
        }
        self.lo = lo;
        self.hi = hi;
        true
    }

    /// Approximation for pose sampling only. Collision queries retain the root.
    pub(crate) fn sample(&self) -> Scalar {
        if self.root.is_none() {
            return self.lo.clone();
        }
        self.sample
            .get_or_init(|| {
                let mut time = self.clone();
                // A verified bracket is at most 2^-48 wide.
                let refinements = if time.narrow() { 16 } else { 64 };
                for _ in 0..refinements {
                    if time.root.is_none() {
                        break;
                    }
                    time.refine();
                }
                midpoint(&time.lo, &time.hi)
            })
            .clone()
    }

    pub fn refine(&mut self) {
        let Some(poly) = &self.root else { return };
        let mid = midpoint(&self.lo, &self.hi);
        let sign = poly.value(&mid).sign();
        if sign.is_eq() {
            *self = Self::at(mid);
        } else if sign == poly.value(&self.lo).sign() {
            self.lo = mid;
        } else {
            self.hi = mid;
        }
    }

    pub(crate) fn roots(poly: &Poly) -> Vec<Self> {
        let zero = Scalar::from(0);
        let one = Scalar::from(1);
        if poly.is_constant() || poly.bounded_sign(&zero, &one).is_some() {
            return Vec::new();
        }
        if let Some(t) = poly.linear_root() {
            return if zero <= t && t <= one {
                vec![Self::at(t)]
            } else {
                Vec::new()
            };
        }
        let variations = poly.unit_variations();
        if variations <= 1 {
            let mut roots = Vec::new();
            let at_zero = poly.value(&zero).is_zero();
            let at_one = poly.value(&one).is_zero();
            if at_zero {
                roots.push(Self::at(zero.clone()));
            }
            if variations == 1 {
                if at_zero || at_one {
                    return Self::split_roots(poly);
                }
                let mut root = Self {
                    lo: zero,
                    hi: one,
                    suffix: None,
                    root: Some(Arc::new(poly.clone())),
                    sample: OnceLock::new(),
                };
                root.narrow();
                roots.push(root);
                return roots;
            }
            if at_one {
                roots.push(Self::at(one));
            }
            return roots;
        }
        Self::split_roots(poly)
    }

    // Descartes' rule usually separates crossing roots after a few splits.
    // Keep the original polynomial in each bracket for exact comparisons.
    // Repeated or very close roots fall back to square-free Sturm isolation.
    fn split_roots(poly: &Poly) -> Vec<Self> {
        let zero = Scalar::from(0);
        let one = Scalar::from(1);
        let mut roots = Vec::new();
        for end in [&zero, &one] {
            if poly.value(end).is_zero() {
                roots.push(Self::at(end.clone()));
            }
        }
        let polynomial = Arc::new(poly.clone());
        let mut pending = vec![(zero, one, poly.clone(), 0)];
        while let Some((lo, hi, segment, depth)) = pending.pop() {
            let variations = segment.unit_variations();
            if variations == 0 {
                continue;
            }
            if variations == 1
                && !segment.value(&0.into()).is_zero()
                && !segment.value(&1.into()).is_zero()
            {
                let mut root = Self {
                    lo,
                    hi,
                    suffix: None,
                    root: Some(polynomial.clone()),
                    sample: OnceLock::new(),
                };
                root.narrow();
                roots.push(root);
                continue;
            }
            if depth == 12 {
                return Self::isolate(poly);
            }
            let mid = midpoint(&lo, &hi);
            let (left, right) = segment.halves();
            if right.constant_term().is_zero() {
                roots.push(Self::at(mid.clone()));
            }
            pending.push((mid.clone(), hi, right, depth + 1));
            pending.push((lo, mid, left, depth + 1));
        }
        roots.sort();
        roots
    }

    fn isolate(poly: &Poly) -> Vec<Self> {
        let zero = Scalar::from(0);
        let one = Scalar::from(1);
        let poly = Arc::new(poly.square_free());
        let sturm = Sturm::new(&poly);
        let mut roots = Vec::new();
        for end in [&zero, &one] {
            if poly.value(end).is_zero() {
                roots.push(Self::at(end.clone()));
            }
        }
        let mut pending = vec![(zero, one)];
        while let Some((lo, hi)) = pending.pop() {
            let count = sturm.open_count(&lo, &hi);
            if count == 0 {
                continue;
            }
            if count == 1 && !poly.value(&lo).is_zero() && !poly.value(&hi).is_zero() {
                roots.push(Self {
                    lo,
                    hi,
                    suffix: None,
                    root: Some(poly.clone()),
                    sample: OnceLock::new(),
                });
                continue;
            }
            let mid = midpoint(&lo, &hi);
            if poly.value(&mid).is_zero() {
                roots.push(Self::at(mid.clone()));
            }
            pending.push((lo, mid.clone()));
            pending.push((mid, hi));
        }
        roots.sort();
        roots
    }

    // True only when the isolated root also belongs to q. A shared
    // factor elsewhere in the interval does not establish equality.
    fn shares_root(&self, q: &Poly) -> bool {
        let Some(p) = &self.root else {
            return q.value(&self.lo).is_zero();
        };
        let common = p.gcd(q);
        !common.is_constant() && common.value(&self.lo).sign() != common.value(&self.hi).sign()
    }

    pub(crate) fn sign(&self, poly: &Poly) -> Ordering {
        if let Some(suffix) = &self.suffix {
            if let Some(sign) = poly.bounded_sign(&suffix.lo, &suffix.hi) {
                return sign;
            }
        }
        let Some(modulus) = &self.root else {
            return poly.value(&self.lo).sign();
        };
        if modulus.as_ref() == poly {
            return Ordering::Equal;
        }
        if let Some(sign) = poly.bounded_sign(&self.lo, &self.hi) {
            return sign;
        }
        // Only an inconclusive bracket needs reduction. The remainder
        // agrees at this root and can expose exact cancellation at contact.
        let reduced;
        let poly = if poly.degree() >= modulus.degree() {
            reduced = poly.clone().remainder(modulus);
            if reduced.is_constant() {
                return reduced.constant_term().sign();
            }
            if let Some(sign) = reduced.bounded_sign(&self.lo, &self.hi) {
                return sign;
            }
            &reduced
        } else {
            poly
        };
        let mut time = self.clone();
        // Adjacent joints often produce distinct contacts closer than a
        // display sample. Refine the exact bracket before computing a GCD.
        for _ in 0..32 {
            time.refine();
            if let Some(sign) = poly.bounded_sign(&time.lo, &time.hi) {
                return sign;
            }
        }
        if time.shares_root(poly) {
            return Ordering::Equal;
        }
        loop {
            time.refine();
            if let Some(sign) = poly.bounded_sign(&time.lo, &time.hi) {
                return sign;
            }
        }
    }

    pub(crate) fn between(&self, other: &Self) -> Scalar {
        debug_assert!(self < other);
        let mut a = self.clone();
        let mut b = other.clone();
        while a.hi >= b.lo {
            a.refine();
            b.refine();
        }
        midpoint(&a.hi, &b.lo)
    }
}

impl Ord for Time {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.suffix.is_some() || other.suffix.is_some() {
            let (lo, hi) = self.bracket();
            let (other_lo, other_hi) = other.bracket();
            if hi < other_lo {
                return Ordering::Less;
            }
            if lo > other_hi {
                return Ordering::Greater;
            }
            if let (Some(a), Some(b)) = (&self.suffix, &other.suffix) {
                if a.origin == b.origin {
                    return a.local.cmp(&b.local);
                }
            }
        }
        if self.root.is_none() && other.root.is_none() {
            return self.lo.cmp(&other.lo);
        }
        if let (Some(a), Some(b)) = (&self.root, &other.root) {
            if Arc::ptr_eq(a, b) && self.lo == other.lo && self.hi == other.hi {
                return Ordering::Equal;
            }
        }
        let mut a = self.clone();
        let mut b = other.clone();
        let mut checked_common = false;
        let mut refinements = 0;
        loop {
            if a.root.is_none() && b.root.is_none() {
                return a.lo.cmp(&b.lo);
            }
            if a.hi <= b.lo {
                return Ordering::Less;
            }
            if b.hi <= a.lo {
                return Ordering::Greater;
            }
            match (&a.root, &b.root) {
                (Some(p), Some(q)) if !checked_common && refinements >= 32 => {
                    let common = p.gcd(q);
                    let lo = std::cmp::max(&a.lo, &b.lo);
                    let hi = std::cmp::min(&a.hi, &b.hi);
                    if !common.is_constant() && common.value(lo).sign() != common.value(hi).sign() {
                        return Ordering::Equal;
                    }
                    checked_common = true;
                }
                (Some(p), None) if p.value(&b.lo).is_zero() => return Ordering::Equal,
                (None, Some(q)) if q.value(&a.lo).is_zero() => return Ordering::Equal,
                _ => {}
            }
            a.refine();
            b.refine();
            refinements += 1;
        }
    }
}

impl PartialOrd for Time {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Time {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Time {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_roots_preserve_endpoints_and_close_tangencies() {
        let half = Scalar::ratio(1, 2);
        let nearby = &half + &Scalar::ratio(1, 1 << 20);
        let tangent = Scalar::ratio(1, 3);
        let factor = |x: &Scalar| Poly::linear(&-x, &(&Scalar::from(1) - x));
        let poly = factor(&0.into())
            .mul(&factor(&1.into()))
            .mul(&factor(&half))
            .mul(&factor(&nearby))
            .mul(&factor(&tangent))
            .mul(&factor(&tangent));
        assert_eq!(
            Time::roots(&poly),
            [0.into(), tangent, half, nearby, 1.into()].map(Time::at)
        );
    }

    #[test]
    fn split_roots_isolate_distinct_crossings_once() {
        let roots = [
            Scalar::ratio(1, 5),
            Scalar::ratio(1, 2),
            Scalar::ratio(3, 4),
        ];
        let poly = roots.iter().fold(Poly::constant(1.into()), |p, x| {
            p.mul(&Poly::linear(&-x, &(&Scalar::from(1) - x)))
        });
        assert_eq!(Time::roots(&poly), roots.map(Time::at));
    }
}
