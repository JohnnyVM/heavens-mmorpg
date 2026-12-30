use crate::{polynomial::Poly, Time};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::cmp::Ordering;
use std::ops::{Add, Div, Mul, Neg, Sub};
use std::sync::Arc;

/// The ordinary coefficients are a + b√3. A return can additionally
/// contain polynomials evaluated at the exact contact root.
#[derive(Clone, Debug)]
pub struct Scalar(Value);

#[derive(Clone, Debug)]
enum Value {
    Quadratic(BigRational, BigRational),
    AtRoot { root: Arc<Time>, value: Arc<Poly> },
}

// Most coefficients come from binary floats. Their denominators are powers
// of two, so reduction needs shifts rather than a full integer GCD.
fn binary_exponent(q: &BigRational) -> Option<usize> {
    let denominator = q.denom();
    let exponent = denominator.bits() - 1;
    (denominator.trailing_zeros() == Some(exponent)).then_some(exponent as usize)
}

fn binary_fraction(numerator: BigInt, exponent: usize) -> BigRational {
    let Some(zeros) = numerator.trailing_zeros() else {
        return BigRational::zero();
    };
    let shift = exponent.min(zeros as usize);
    BigRational::new_raw(numerator >> shift, BigInt::from(1) << (exponent - shift))
}

fn sum(a: &BigRational, b: &BigRational) -> BigRational {
    if let (Some(x), Some(y)) = (binary_exponent(a), binary_exponent(b)) {
        let exponent = x.max(y);
        let numerator = (a.numer() << (exponent - x)) + (b.numer() << (exponent - y));
        binary_fraction(numerator, exponent)
    } else {
        a + b
    }
}

fn product(a: &BigRational, b: &BigRational) -> BigRational {
    if a.is_zero() || b.is_zero() {
        return BigRational::zero();
    }
    if a.is_one() {
        return b.clone();
    }
    if b.is_one() {
        return a.clone();
    }
    if let (Some(x), Some(y)) = (binary_exponent(a), binary_exponent(b)) {
        binary_fraction(a.numer() * b.numer(), x + y)
    } else {
        a * b
    }
}

impl Scalar {
    pub fn ratio(numerator: i64, denominator: i64) -> Self {
        Self(Value::Quadratic(
            BigRational::new(numerator.into(), denominator.into()),
            BigRational::zero(),
        ))
    }

    pub fn sqrt3() -> Self {
        Self(Value::Quadratic(
            BigRational::zero(),
            BigRational::from_integer(1.into()),
        ))
    }

    pub(crate) fn at_root(root: Arc<Time>, value: Poly) -> Self {
        // Against a static wall the pivot is linear in the contact root
        // and the rotation terms are quadratic. Keep their cubic products
        // dyadic until a sign query needs polynomial division.
        let value = if value.degree() <= 3 {
            value
        } else {
            value.remainder(root.modulus())
        };
        if value.is_constant() {
            return value.constant_term();
        }
        Self(Value::AtRoot {
            root,
            value: Arc::new(value),
        })
    }

    // Lift both operands into the same polynomial basis. In a single return
    // all extended coefficients share one root, including the pivot and q.
    fn operands(&self, rhs: &Self) -> (Arc<Time>, Poly, Poly) {
        match (&self.0, &rhs.0) {
            (Value::AtRoot { root: a, value: p }, Value::AtRoot { root: b, value: q })
                if Arc::ptr_eq(a, b) || a == b =>
            {
                (a.clone(), (**p).clone(), (**q).clone())
            }
            (Value::AtRoot { root, value }, _) => {
                (root.clone(), (**value).clone(), Poly::constant(rhs.clone()))
            }
            (_, Value::AtRoot { root, value }) => (
                root.clone(),
                Poly::constant(self.clone()),
                (**value).clone(),
            ),
            _ => unreachable!("ordinary numbers use direct arithmetic"),
        }
    }

    pub fn from_sample(value: f64) -> Option<Self> {
        Some(Self(Value::Quadratic(
            BigRational::from_float(value)?,
            BigRational::zero(),
        )))
    }

    pub fn sample(&self) -> f64 {
        let (a, b) = match &self.0 {
            Value::Quadratic(a, b) => (a, b),
            Value::AtRoot { root, value } => {
                // Evaluate the reduced representative at the display sample.
                // Only at the exact root are both representatives identical.
                if value.degree() >= root.modulus().degree() {
                    let reduced = (**value).clone().remainder(root.modulus());
                    return reduced.value(&root.sample()).sample();
                }
                return value.value(&root.sample()).sample();
            }
        };
        let x = a.to_f64().unwrap();
        let y = b.to_f64().unwrap() * 3.0_f64.sqrt();
        // Use the conjugate when cancellation would lose significant digits.
        if x * y < 0.0 {
            let norm = a * a - b * b * num_bigint::BigInt::from(3);
            norm.to_f64().unwrap() / (x - y)
        } else {
            x + y
        }
    }

    pub(crate) fn is_zero(&self) -> bool {
        match &self.0 {
            Value::Quadratic(a, b) => a.is_zero() && b.is_zero(),
            Value::AtRoot { root, value } => root.sign(value).is_eq(),
        }
    }

    pub(crate) fn sign(&self) -> Ordering {
        let (a, b) = match &self.0 {
            Value::Quadratic(a, b) => (a, b),
            Value::AtRoot { root, value } => return root.sign(value),
        };
        if b.is_zero() || a.is_zero() || a.is_positive() == b.is_positive() {
            let numerator = if a.is_zero() { b.numer() } else { a.numer() };
            return numerator.sign().cmp(&num_bigint::Sign::NoSign);
        }
        // Only the ordering of a² and 3b² matters. Squaring the cross
        // products avoids reducing two large rational numbers.
        let x = a.numer() * b.denom();
        let y = b.numer() * a.denom();
        let a_squared = &x * &x;
        let b_squared = &y * &y * 3;
        if a.is_positive() {
            a_squared.cmp(&b_squared)
        } else {
            b_squared.cmp(&a_squared)
        }
    }

    pub(crate) fn abs(&self) -> Self {
        if self.sign().is_lt() {
            -self
        } else {
            self.clone()
        }
    }
}

impl From<i64> for Scalar {
    fn from(value: i64) -> Self {
        Self(Value::Quadratic(
            BigRational::from_integer(value.into()),
            BigRational::zero(),
        ))
    }
}

impl Ord for Scalar {
    fn cmp(&self, other: &Self) -> Ordering {
        // Most projection bounds are ordinary rationals. Compare their
        // numerators directly when possible, without reducing a difference.
        if let (Value::Quadratic(a, b), Value::Quadratic(c, d)) = (&self.0, &other.0) {
            if b.is_zero() && d.is_zero() {
                if a.denom() == c.denom() {
                    return a.numer().cmp(c.numer());
                }
                return (a.numer() * c.denom()).cmp(&(c.numer() * a.denom()));
            }
        }
        (self - other).sign()
    }
}

impl PartialOrd for Scalar {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Scalar {
    fn eq(&self, other: &Self) -> bool {
        if let (Value::Quadratic(a, b), Value::Quadratic(c, d)) = (&self.0, &other.0) {
            return a == c && b == d;
        }
        self.cmp(other).is_eq()
    }
}
impl Eq for Scalar {}

impl Neg for &Scalar {
    type Output = Scalar;
    fn neg(self) -> Scalar {
        match &self.0 {
            Value::Quadratic(a, b) => Scalar(Value::Quadratic(-a, -b)),
            Value::AtRoot { root, value } => {
                Scalar::at_root(root.clone(), value.scale(&(-1).into()))
            }
        }
    }
}

impl Add for &Scalar {
    type Output = Scalar;
    fn add(self, rhs: Self) -> Scalar {
        if let (Value::Quadratic(a, b), Value::Quadratic(c, d)) = (&self.0, &rhs.0) {
            if a.is_zero() && b.is_zero() {
                return rhs.clone();
            }
            if c.is_zero() && d.is_zero() {
                return self.clone();
            }
            return Scalar(Value::Quadratic(sum(a, c), sum(b, d)));
        }
        let (root, p, q) = self.operands(rhs);
        Scalar::at_root(root, p.add(&q))
    }
}

impl Sub for &Scalar {
    type Output = Scalar;
    fn sub(self, rhs: Self) -> Scalar {
        self + &(-rhs)
    }
}

impl Mul for &Scalar {
    type Output = Scalar;
    fn mul(self, rhs: Self) -> Scalar {
        if let (Value::Quadratic(a, b), Value::Quadratic(c, d)) = (&self.0, &rhs.0) {
            if b.is_zero() && d.is_zero() {
                return Scalar(Value::Quadratic(product(a, c), BigRational::zero()));
            }
            if b.is_zero() {
                return Scalar(Value::Quadratic(product(a, c), product(a, d)));
            }
            if d.is_zero() {
                return Scalar(Value::Quadratic(product(a, c), product(b, c)));
            }
            return Scalar(Value::Quadratic(
                sum(&product(a, c), &(product(b, d) * BigInt::from(3))),
                sum(&product(a, d), &product(b, c)),
            ));
        }
        let (root, p, q) = self.operands(rhs);
        Scalar::at_root(root, p.mul(&q))
    }
}

impl Div for &Scalar {
    type Output = Scalar;
    fn div(self, rhs: Self) -> Scalar {
        if let (Value::Quadratic(a, b), Value::Quadratic(c, d)) = (&self.0, &rhs.0) {
            if d.is_zero() {
                return Scalar(Value::Quadratic(a / c, b / c));
            }
            let norm = c * c - d * d * num_bigint::BigInt::from(3);
            return Scalar(Value::Quadratic(
                (a * c - b * d * num_bigint::BigInt::from(3)) / &norm,
                (b * c - a * d) / norm,
            ));
        }
        let (root, p, q) = self.operands(rhs);
        let q = q.remainder(root.modulus());
        if q.is_constant() {
            return Scalar::at_root(root, p.scale(&(&Scalar::from(1) / &q.constant_term())));
        }
        let inverse = q.inverse_at_root(root.modulus());
        let quotient = p.mul(&inverse).remainder(root.modulus());
        Scalar::at_root(root, quotient)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_arithmetic_matches_rational_reduction() {
        let values = [
            BigRational::zero(),
            BigRational::from_float(f64::from_bits(1)).unwrap(),
            BigRational::from_float(-0.1).unwrap(),
            BigRational::from_float(0.1).unwrap(),
            BigRational::from_float(1.0 / 3.0).unwrap(),
            BigRational::new(1.into(), 3.into()),
            BigRational::from_integer((-8).into()),
            BigRational::from_float(0.125).unwrap(),
        ];
        for a in &values {
            for b in &values {
                for (fast, reference) in [(sum(a, b), a + b), (product(a, b), a * b)] {
                    assert_eq!(fast.numer(), reference.numer());
                    assert_eq!(fast.denom(), reference.denom());
                }
            }
        }
    }
}
