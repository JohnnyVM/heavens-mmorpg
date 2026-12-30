use crate::Scalar;
use std::cmp::Ordering;

// Coefficients in ascending degree. The empty vector is the zero polynomial.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Poly(Vec<Scalar>);

impl Poly {
    fn new(mut coefficients: Vec<Scalar>) -> Self {
        while coefficients.last().is_some_and(Scalar::is_zero) {
            coefficients.pop();
        }
        Self(coefficients)
    }

    pub fn constant(value: Scalar) -> Self {
        Self::new(vec![value])
    }

    pub fn linear(start: &Scalar, end: &Scalar) -> Self {
        Self::new(vec![start.clone(), end - start])
    }

    pub fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    pub fn is_constant(&self) -> bool {
        self.0.len() <= 1
    }

    pub fn linear_root(&self) -> Option<Scalar> {
        (self.0.len() == 2).then(|| &(-&self.0[0]) / &self.0[1])
    }

    pub fn value(&self, x: &Scalar) -> Scalar {
        self.0.iter().rev().fold(0.into(), |v, c| &(&v * x) + c)
    }

    // Estimate a display sample inside an already isolated interval.
    // The caller verifies the estimate against the exact polynomial.
    pub fn estimate(&self, mut lo: f64, mut hi: f64) -> f64 {
        let coefficients: Vec<_> = self.0.iter().map(Scalar::sample).collect();
        let value = |x: f64| coefficients.iter().rev().fold(0., |v, c| v * x + c);
        let negative = value(lo).is_sign_negative();
        for _ in 0..54 {
            let mid = (lo + hi) / 2.;
            if value(mid).is_sign_negative() == negative {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (lo + hi) / 2.
    }

    pub fn add(&self, other: &Self) -> Self {
        let mut terms = self.0.clone();
        terms.resize(terms.len().max(other.0.len()), 0.into());
        for (term, addend) in terms.iter_mut().zip(&other.0) {
            *term = &*term + addend;
        }
        Self::new(terms)
    }

    pub fn sub(&self, other: &Self) -> Self {
        let mut terms = self.0.clone();
        terms.resize(terms.len().max(other.0.len()), 0.into());
        for (term, subtrahend) in terms.iter_mut().zip(&other.0) {
            *term = &*term - subtrahend;
        }
        Self::new(terms)
    }

    pub fn scale(&self, factor: &Scalar) -> Self {
        Self::new(self.0.iter().map(|c| c * factor).collect())
    }

    pub fn mul(&self, other: &Self) -> Self {
        if self.is_zero() || other.is_zero() {
            return Self(Vec::new());
        }
        let mut terms = vec![Scalar::from(0); self.0.len() + other.0.len() - 1];
        for (i, a) in self.0.iter().enumerate() {
            for (j, b) in other.0.iter().enumerate() {
                terms[i + j] = &terms[i + j] + &(a * b);
            }
        }
        Self(terms)
    }

    fn derivative(&self) -> Self {
        Self(
            self.0
                .iter()
                .enumerate()
                .skip(1)
                .map(|(i, c)| c * &Scalar::from(i as i64))
                .collect(),
        )
    }

    fn div_rem(&self, divisor: &Self) -> (Self, Self) {
        let mut remainder = self.clone();
        let mut quotient =
            vec![Scalar::from(0); (self.0.len() + 1).saturating_sub(divisor.0.len())];
        let leading = divisor.0.last().unwrap();
        while remainder.0.len() >= divisor.0.len() {
            let shift = remainder.0.len() - divisor.0.len();
            let factor = remainder.0.last().unwrap() / leading;
            for (term, c) in remainder.0[shift..].iter_mut().zip(&divisor.0) {
                *term = &*term - &(c * &factor);
            }
            quotient[shift] = factor;
            remainder = Self::new(remainder.0);
        }
        (Self::new(quotient), remainder)
    }

    pub fn remainder(self, divisor: &Self) -> Self {
        if self.0.len() < divisor.0.len() {
            self
        } else {
            self.div_rem(divisor).1
        }
    }

    pub fn constant_term(&self) -> Scalar {
        self.0.first().cloned().unwrap_or_else(|| 0.into())
    }

    // At 0+ the first nonzero coefficient determines the sign.
    pub fn initial_sign(&self) -> Ordering {
        self.0
            .iter()
            .map(Scalar::sign)
            .find(|s| !s.is_eq())
            .unwrap_or(Ordering::Equal)
    }

    // Invert at a selected root. A square-free isolating polynomial can
    // have other factors on which the denominator vanishes. Remove those
    // factors before applying extended Euclid.
    pub fn inverse_at_root(&self, modulus: &Self) -> Self {
        let common = modulus.gcd(self);
        let mut a = modulus.div_rem(&common).0;
        let mut b = self.clone();
        let mut x = Self::constant(0.into());
        let mut y = Self::constant(1.into());
        while !b.is_zero() {
            let (q, r) = a.div_rem(&b);
            (a, b) = (b, r);
            (x, y) = (y.clone(), x.sub(&q.mul(&y)));
        }
        debug_assert!(a.is_constant());
        x.scale(&(&Scalar::from(1) / &a.constant_term()))
    }

    // Positive rescaling preserves all signs in the Sturm sequence.
    fn normalized(&self) -> Self {
        match self.0.last() {
            Some(leading) => self.scale(&(&Scalar::from(1) / &leading.abs())),
            None => self.clone(),
        }
    }

    pub fn gcd(&self, other: &Self) -> Self {
        let mut a = self.clone();
        let mut b = other.clone();
        while !b.is_zero() {
            let next = a.div_rem(&b).1.normalized();
            a = b;
            b = next;
        }
        a.normalized()
    }

    pub fn square_free(&self) -> Self {
        self.div_rem(&self.gcd(&self.derivative())).0.normalized()
    }

    // A conservative sign bound for x in [lo, hi] with 0 <= lo <= hi.
    // Horner evaluation over intervals avoids a gcd for most sign queries.
    pub fn bounded_sign(&self, lo: &Scalar, hi: &Scalar) -> Option<Ordering> {
        let mut lower = Scalar::from(0);
        let mut upper = Scalar::from(0);
        for c in self.0.iter().rev() {
            lower = &(&lower * if lower.sign().is_lt() { hi } else { lo }) + c;
            upper = &(&upper * if upper.sign().is_gt() { hi } else { lo }) + c;
        }
        if lower.sign() == upper.sign() {
            Some(lower.sign())
        } else {
            None
        }
    }

    // Descartes' rule on p(x/(1+x)) * (1+x)^degree. Positive
    // roots correspond to open-interval roots of p. Keep only the
    // variation count, since the sign test does not require division.
    fn unit_terms(&self) -> Vec<Scalar> {
        let mut terms = self.0.clone();
        for i in 1..terms.len() {
            for j in (1..=i).rev() {
                terms[j] = &terms[j] + &terms[j - 1];
            }
        }
        terms
    }

    pub fn unit_variations(&self) -> usize {
        let mut previous = Ordering::Equal;
        let mut variations = 0;
        for term in self.unit_terms() {
            let sign = term.sign();
            if sign.is_eq() {
                continue;
            }
            if !previous.is_eq() && sign != previous {
                variations += 1;
            }
            previous = sign;
        }
        variations
    }

    /// Reparameterize the two halves onto [0, 1]. The second polynomial
    /// is the first with x replaced by x + 1.
    pub fn halves(&self) -> (Self, Self) {
        let half = Scalar::ratio(1, 2);
        let mut scale = Scalar::from(1);
        let mut left = self.clone();
        for coefficient in &mut left.0 {
            *coefficient = &*coefficient * &scale;
            scale = &scale * &half;
        }
        let mut right = left.clone();
        for i in (0..right.0.len()).rev() {
            for j in i..right.0.len() - 1 {
                right.0[j] = &right.0[j] + &right.0[j + 1];
            }
        }
        (left, right)
    }

    // A single sign in the transformed coefficients certifies the
    // same weak sign throughout the closed interval, including zeros.
    pub fn unit_sign(&self) -> Option<Ordering> {
        let mut sign = Ordering::Equal;
        for term in self.unit_terms() {
            let next = term.sign();
            if next.is_eq() {
                continue;
            }
            if !sign.is_eq() && sign != next {
                return None;
            }
            sign = next;
        }
        Some(sign)
    }

    // The Bernstein control values enclose the entire curve. This filter
    // only discards axes with a strict proof over the whole interval.
    pub fn degree(&self) -> usize {
        self.0.len().saturating_sub(1)
    }

    pub fn unit_abs_bounds(&self, scale: i64) -> (Scalar, Scalar) {
        if self.is_zero() {
            return (0.into(), 0.into());
        }
        let terms = self.unit_terms();
        let degree = terms.len() - 1;
        let mut binomial = 1_i64;
        let mut low = &terms[0] * &Scalar::from(scale);
        let mut high = low.clone();
        for (i, term) in terms.iter().enumerate().skip(1) {
            binomial = binomial * (degree + 1 - i) as i64 / i as i64;
            let value = term * &Scalar::from(scale / binomial);
            low = low.min(value.clone());
            high = high.max(value);
        }
        let minimum = if low.sign() == high.sign() {
            low.abs().min(high.abs())
        } else {
            0.into()
        };
        (minimum, low.abs().max(high.abs()))
    }
}

pub(crate) struct Sturm(Vec<Poly>);

impl Sturm {
    pub fn new(square_free: &Poly) -> Self {
        let mut terms = vec![square_free.clone(), square_free.derivative().normalized()];
        loop {
            let n = terms.len();
            let remainder = terms[n - 2].div_rem(&terms[n - 1]).1;
            if remainder.is_zero() {
                return Self(terms);
            }
            terms.push(remainder.scale(&(-1).into()).normalized());
        }
    }

    fn variations(&self, x: &Scalar) -> usize {
        let mut previous = Ordering::Equal;
        let mut count = 0;
        for term in &self.0 {
            let sign = term.value(x).sign();
            if sign != Ordering::Equal {
                if previous != Ordering::Equal && previous != sign {
                    count += 1;
                }
                previous = sign;
            }
        }
        count
    }

    // For a square-free polynomial, skipping zeros gives the right-hand
    // variation at a root. Exclude a root at the upper endpoint as well.
    pub fn open_count(&self, lo: &Scalar, hi: &Scalar) -> usize {
        self.variations(lo) - self.variations(hi) - usize::from(self.0[0].value(hi).is_zero())
    }
}
