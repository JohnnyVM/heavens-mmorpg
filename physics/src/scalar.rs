use crate::{polynomial::Poly, Time};
use num_rational::BigRational;
use num_traits::{Signed, ToPrimitive, Zero};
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
        if value.is_constant() {
            return value.constant_term();
        }
        let reduced = value.remainder(root.modulus());
        if reduced.is_constant() {
            return reduced.constant_term();
        }
        Self(Value::AtRoot {
            root,
            value: Arc::new(reduced),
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
            Value::AtRoot { root, value } => return value.value(&root.sample()).sample(),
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
            return if a.is_zero() {
                b.cmp(&BigRational::zero())
            } else {
                a.cmp(&BigRational::zero())
            };
        }
        let a_squared = a * a;
        let b_squared = b * b * num_bigint::BigInt::from(3);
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
        Self::ratio(value, 1)
    }
}

impl Ord for Scalar {
    fn cmp(&self, other: &Self) -> Ordering {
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
            return Scalar(Value::Quadratic(a + c, b + d));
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
                return Scalar(Value::Quadratic(a * c, BigRational::zero()));
            }
            if b.is_zero() {
                return Scalar(Value::Quadratic(a * c, a * d));
            }
            if d.is_zero() {
                return Scalar(Value::Quadratic(a * c, b * c));
            }
            return Scalar(Value::Quadratic(
                a * c + b * d * num_bigint::BigInt::from(3),
                a * d + b * c,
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
        if q.is_constant() {
            return Scalar::at_root(root, p.scale(&(&Scalar::from(1) / &q.constant_term())));
        }
        Scalar::at_root(root.clone(), p.mul(&q.inverse_at_root(root.modulus())))
    }
}
