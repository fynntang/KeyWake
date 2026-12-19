use super::Matrix;
use crate::{
    Error, Num, Res, Val, charge,
    number::{display, limited},
    scalar::approx,
};
use nalgebra::{DMatrix, linalg::Schur};
use num_traits::{One, ToPrimitive, Zero};

fn dot<'a>(terms: impl Iterator<Item = (&'a Num, &'a Num)>, budget: &mut u64) -> Res<Num> {
    let mut sum = Num::zero();
    for (a, b) in terms {
        if a.is_zero() || b.is_zero() {
            charge(budget, 1)?;
        } else {
            sum = limited(sum + limited(a * b, budget)?, budget)?;
        }
    }
    Ok(sum)
}

impl Matrix {
    pub(super) fn identity(n: usize, budget: &mut u64) -> Res<Self> {
        Self::generate(n, n, budget, |r, c, _| {
            Ok(if r == c { Num::one() } else { Num::zero() })
        })
    }

    pub(super) fn product(&self, rhs: &Self, budget: &mut u64) -> Res<Self> {
        if self.cols != rhs.rows {
            return Err(Error::Domain);
        }
        Self::generate(self.rows, rhs.cols, budget, |r, c, b| {
            dot((0..self.cols).map(|k| (self.at(r, k), rhs.at(k, c))), b)
        })
    }

    fn swap_rows(&mut self, i: usize, j: usize) {
        for c in 0..self.cols {
            self.cells.swap(i * self.cols + c, j * self.cols + c);
        }
    }

    fn subtract_row(&mut self, r: usize, pivot: usize, factor: &Num, budget: &mut u64) -> Res<()> {
        for c in 0..self.cols {
            if !self.at(pivot, c).is_zero() {
                let term = limited(factor * self.at(pivot, c), budget)?;
                self.cells[r * self.cols + c] = limited(self.at(r, c) - term, budget)?;
            }
        }
        Ok(())
    }

    /// Apply the same elimination steps to any supplied right-hand sides.
    /// The flag records the sign change for a determinant. No pivot means singular.
    fn triangularize(
        &self,
        mut rhs: Option<&mut Self>,
        budget: &mut u64,
    ) -> Res<Option<(Self, bool)>> {
        if self.rows != self.cols || rhs.as_ref().is_some_and(|b| b.rows != self.rows) {
            return Err(Error::Domain);
        }
        charge(budget, self.cost())?;
        let mut a = self.clone();
        let mut negative = false;
        for col in 0..self.cols {
            let Some(pivot) = (col..self.rows).find(|&r| !a.at(r, col).is_zero()) else {
                return Ok(None);
            };
            if pivot != col {
                a.swap_rows(pivot, col);
                if let Some(b) = &mut rhs {
                    b.swap_rows(pivot, col);
                }
                negative = !negative;
            }
            for r in col + 1..self.rows {
                if !a.at(r, col).is_zero() {
                    let factor = limited(a.at(r, col) / a.at(col, col), budget)?;
                    a.subtract_row(r, col, &factor, budget)?;
                    if let Some(b) = &mut rhs {
                        b.subtract_row(r, col, &factor, budget)?;
                    }
                }
            }
        }
        Ok(Some((a, negative)))
    }

    pub(super) fn det(&self, budget: &mut u64) -> Res<Num> {
        let Some((a, negative)) = self.triangularize(None, budget)? else {
            return Ok(Num::zero());
        };
        let sign = if negative { -Num::one() } else { Num::one() };
        (0..self.rows).try_fold(sign, |d, i| limited(d * a.at(i, i), budget))
    }

    pub(super) fn solve(&self, rhs: &Self, budget: &mut u64) -> Res<Self> {
        let mut x = rhs.clone();
        let (a, _) = self
            .triangularize(Some(&mut x), budget)?
            .ok_or(Error::Domain)?;
        for r in (0..self.rows).rev() {
            for c in 0..x.cols {
                let sum = dot((r + 1..self.cols).map(|k| (a.at(r, k), x.at(k, c))), budget)?;
                x.cells[r * x.cols + c] = limited((x.at(r, c) - sum) / a.at(r, r), budget)?;
            }
        }
        Ok(x)
    }

    pub(super) fn inverse(&self, budget: &mut u64) -> Res<Self> {
        if self.rows == self.cols {
            match self.solve(&Self::identity(self.rows, budget)?, budget) {
                Err(Error::Domain) => (), // singular; use the Moore-Penrose inverse
                other => return other,
            }
        }
        if self.rows < self.cols {
            self.transpose(budget)?.greville(budget)?.transpose(budget)
        } else {
            self.greville(budget)
        }
    }

    /// Append columns one at a time. If the new column is dependent, the
    /// correction comes from its coordinates d instead of the zero residual.
    /// Exact rational arithmetic makes the rank decision unambiguous.
    fn greville(&self, budget: &mut u64) -> Res<Self> {
        let m = self.rows;
        let mut inv = Vec::<Num>::with_capacity(self.cells.len());
        for k in 0..self.cols {
            let mut d = Vec::with_capacity(k);
            for row in inv.chunks_exact(m) {
                d.push(dot(
                    row.iter().enumerate().map(|(i, x)| (x, self.at(i, k))),
                    budget,
                )?);
            }
            let mut correction = Vec::with_capacity(m);
            for r in 0..m {
                let projection = dot(
                    d.iter().enumerate().map(|(j, x)| (x, self.at(r, j))),
                    budget,
                )?;
                correction.push(limited(self.at(r, k) - projection, budget)?);
            }
            let norm = if correction.iter().all(Zero::is_zero) {
                for (i, entry) in correction.iter_mut().enumerate() {
                    *entry = dot(
                        d.iter().enumerate().map(|(j, x)| (x, &inv[j * m + i])),
                        budget,
                    )?;
                }
                limited(Num::one() + dot(d.iter().zip(&d), budget)?, budget)?
            } else {
                dot(correction.iter().zip(&correction), budget)?
            };
            for entry in &mut correction {
                *entry = limited(&*entry / &norm, budget)?;
            }
            for (row, x) in inv.chunks_exact_mut(m).zip(d) {
                for (entry, b) in row.iter_mut().zip(&correction) {
                    *entry = limited(&*entry - limited(&x * b, budget)?, budget)?;
                }
            }
            inv.extend(correction);
        }
        Ok(Self {
            rows: self.cols,
            cols: m,
            cells: inv,
        })
    }

    pub(super) fn eigenvalues(&self, budget: &mut u64) -> Res<Val> {
        let n = self.rows;
        if n != self.cols {
            return Err(Error::Domain);
        }
        charge(budget, n.pow(3) as u64)?;
        // This also avoids normalizing an all-zero matrix.
        if (0..n).all(|i| (0..i).all(|j| self.at(i, j).is_zero()))
            || (0..n).all(|i| (0..i).all(|j| self.at(j, i).is_zero()))
        {
            return Self::generate(n, 1, budget, |i, _, _| Ok(self.at(i, i).clone()))?.finish();
        }
        let mut values = Vec::with_capacity(self.cells.len());
        let mut scale = 0.0_f64;
        for cell in &self.cells {
            let x = cell
                .to_f64()
                .filter(|x| x.is_finite())
                .ok_or(Error::Overflow)?;
            scale = scale.max(x.abs());
            values.push(x);
        }
        for (value, original) in values.iter_mut().zip(&self.cells) {
            *value /= scale;
            if !value.is_normal() && !original.is_zero() {
                return Err(Error::Overflow);
            }
        }
        let a = DMatrix::from_row_slice(n, n, &values);
        let schur = Schur::try_new(a, f64::EPSILON, 64 * n).ok_or(Error::Domain)?;
        let roots = schur.complex_eigenvalues();
        if roots.iter().all(|z| z.im == 0.0) {
            return Self::generate(n, 1, budget, |i, _, b| approx(roots[i].re * scale, b))?
                .finish();
        }
        // The sheet has no complex scalar type. Keep the full spectrum visible
        // without allowing a subsequent operation to discard imaginary parts.
        let mut parts = Vec::with_capacity(n);
        for z in &roots {
            let mut text = display(&approx(z.re * scale, budget)?);
            if z.im != 0.0 {
                if z.im > 0.0 {
                    text.push('+');
                }
                text.push_str(&display(&approx(z.im * scale, budget)?));
                text.push('i');
            }
            parts.push(text);
        }
        Val::text(format!("[{}]", parts.join(",")), budget)
    }
}
