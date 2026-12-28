use crate::polynomial::{Poly, Sturm};
use crate::Scalar;
use std::cell::OnceCell;
use std::cmp::Ordering;
use std::rc::Rc;

/// A fraction of the supplied motion interval. Comparison is exact, even
/// when two different polynomials describe the same contact instant.
#[derive(Clone, Debug)]
pub struct Time {
    lo: Scalar,
    hi: Scalar,
    // If lo < hi, this polynomial has exactly one simple root in
    // (lo, hi), with neither endpoint a root. Otherwise lo is the time.
    root: Option<Rc<Poly>>,
    // Display samples never participate in exact comparisons. A pose
    // typically reads the same contact root for all of its coordinates.
    sample: OnceCell<Scalar>,
}

fn midpoint(lo: &Scalar, hi: &Scalar) -> Scalar {
    &(lo + hi) / &Scalar::from(2)
}

impl Time {
    pub fn at(value: Scalar) -> Self {
        Self {
            lo: value.clone(),
            hi: value,
            root: None,
            sample: OnceCell::new(),
        }
    }

    pub fn bounds(&self) -> (&Scalar, &Scalar) {
        (&self.lo, &self.hi)
    }

    pub fn exact_value(&self) -> Scalar {
        match &self.root {
            Some(_) => Scalar::at_root(Rc::new(self.clone()), Poly::linear(&0.into(), &1.into())),
            None => self.lo.clone(),
        }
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
                    return Self::isolate(poly);
                }
                let mut root = Self {
                    lo: zero,
                    hi: one,
                    root: Some(Rc::new(poly.clone())),
                    sample: OnceCell::new(),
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
        Self::isolate(poly)
    }

    fn isolate(poly: &Poly) -> Vec<Self> {
        let zero = Scalar::from(0);
        let one = Scalar::from(1);
        let poly = Rc::new(poly.square_free());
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
                    root: Some(poly.clone()),
                    sample: OnceCell::new(),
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
        if self.root.as_deref() == Some(poly) {
            return Ordering::Equal;
        }
        if let Some(sign) = poly.bounded_sign(&self.lo, &self.hi) {
            return sign;
        }
        let mut time = self.clone();
        for _ in 0..3 {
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
        if self.root.is_none() && other.root.is_none() {
            return self.lo.cmp(&other.lo);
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
                (Some(p), Some(q)) if !checked_common && refinements >= 3 => {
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
