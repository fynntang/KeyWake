//! Nonempty, row-major rational matrices. Exact linear algebra except for eigenvalues.
mod algebra;

use crate::{Error, Num, Res, Val, charge, number, scalar};
use num_traits::{One, Signed, ToPrimitive, Zero};

const MAX_CELLS: usize = 1024;

#[derive(Clone, Debug)]
pub(crate) struct Matrix {
    rows: usize,
    cols: usize,
    cells: Vec<Num>,
}

fn area(rows: usize, cols: usize) -> Res<usize> {
    match rows.checked_mul(cols) {
        Some(0) => Err(Error::Domain),
        Some(size) if size <= MAX_CELLS => Ok(size),
        _ => Err(Error::Overflow),
    }
}

fn dimension(n: &Num) -> Res<usize> {
    if !n.is_integer() || !n.is_positive() {
        return Err(Error::Domain);
    }
    n.to_usize()
        .filter(|&x| x <= MAX_CELLS)
        .ok_or(Error::Overflow)
}

impl Matrix {
    fn generate(
        rows: usize,
        cols: usize,
        budget: &mut u64,
        mut f: impl FnMut(usize, usize, &mut u64) -> Res<Num>,
    ) -> Res<Self> {
        let size = area(rows, cols)?;
        charge(budget, size as u64)?;
        let mut cells = Vec::with_capacity(size);
        for row in 0..rows {
            for col in 0..cols {
                cells.push(f(row, col, budget)?);
            }
        }
        Ok(Self { rows, cols, cells })
    }

    fn at(&self, r: usize, c: usize) -> &Num {
        &self.cells[r * self.cols + c]
    }

    fn vector(&self) -> bool {
        self.rows == 1 || self.cols == 1
    }

    fn transpose(&self, budget: &mut u64) -> Res<Self> {
        Self::generate(self.cols, self.rows, budget, |r, c, _| {
            Ok(self.at(c, r).clone())
        })
    }

    pub(crate) fn cost(&self) -> u64 {
        self.cells
            .iter()
            .map(|x| 1 + x.numer().bits().max(x.denom().bits()) / 64)
            .sum()
    }

    fn finish(self) -> Res<Val> {
        // Keep rendering work bounded also when a single huge value was repeated.
        if self.cost() > 4096 {
            return Err(Error::Overflow);
        }
        Ok(Val::Matrix(self))
    }

    pub(crate) fn display(&self) -> String {
        let column = self.cols == 1 && self.rows > 1;
        let mut out = String::from(if column { "[" } else { "{" });
        for (i, cell) in self.cells.iter().enumerate() {
            if i != 0 {
                out.push(if !column && i % self.cols == 0 {
                    ';'
                } else {
                    ','
                });
            }
            out.push_str(&number::display(cell));
        }
        out.push(if column { ']' } else { '}' });
        out
    }
}

/// Concatenate blocks horizontally within each group, then vertically.
/// Square brackets stack individual scalars or whole row vectors.
pub(crate) fn literal(mut rows: Vec<Vec<Val>>, column: bool, budget: &mut u64) -> Res<Val> {
    if column {
        if rows.len() != 1 {
            return Err(Error::Invalid);
        }
        rows = rows.remove(0).into_iter().map(|v| vec![v]).collect();
    }
    let mut cells = Vec::new();
    let mut cols = 0;
    for row in rows {
        let mut blocks = Vec::with_capacity(row.len());
        for v in row {
            let block = match v {
                Val::Num(n) => Matrix {
                    rows: 1,
                    cols: 1,
                    cells: vec![n],
                },
                Val::Matrix(m) if !column || m.rows == 1 => m,
                _ => return Err(Error::Domain),
            };
            blocks.push(block);
        }
        let height = blocks.first().ok_or(Error::Invalid)?.rows;
        let width = blocks.iter().map(|b| b.cols).sum::<usize>();
        if (cols != 0 && width != cols) || blocks.iter().any(|b| b.rows != height) {
            return Err(Error::Domain);
        }
        cols = width;
        let count = area(height, cols)?;
        if cells.len() + count > MAX_CELLS {
            return Err(Error::Overflow);
        }
        charge(budget, count as u64)?;
        for r in 0..height {
            for b in &blocks {
                cells.extend_from_slice(&b.cells[r * b.cols..(r + 1) * b.cols]);
            }
        }
    }
    if cols == 0 {
        return Err(Error::Invalid);
    }
    Matrix {
        rows: cells.len() / cols,
        cols,
        cells,
    }
    .finish()
}

pub(crate) fn unary(op: &str, matrix: Matrix, budget: &mut u64) -> Res<Val> {
    let mut cells = matrix.cells.into_iter();
    Matrix::generate(matrix.rows, matrix.cols, budget, |_, _, b| {
        scalar::unary(op, cells.next().ok_or(Error::Invalid)?, b)
    })?
    .finish()
}

/// Elementwise calls accept scalars on either side, never mismatched matrices.
fn elementwise(
    args: &[Val],
    budget: &mut u64,
    mut f: impl FnMut(&[Num], &mut u64) -> Res<Num>,
) -> Res<Val> {
    let mut shape = None;
    for v in args {
        match v {
            Val::Matrix(m) => {
                let dims = (m.rows, m.cols);
                if shape.replace(dims).is_some_and(|prev| prev != dims) {
                    return Err(Error::Domain);
                }
            }
            Val::Num(_) => (),
            _ => return Err(Error::Domain),
        }
    }
    let (rows, cols) = shape.ok_or(Error::Invalid)?;
    let mut values = Vec::with_capacity(args.len());
    Matrix::generate(rows, cols, budget, |r, c, b| {
        charge(b, args.len() as u64)?;
        values.clear();
        for v in args {
            values.push(match v {
                Val::Num(n) => n.clone(),
                Val::Matrix(m) => m.at(r, c).clone(),
                _ => return Err(Error::Domain),
            });
        }
        f(&values, b)
    })?
    .finish()
}

pub(crate) fn binary(lhs: Val, op: &str, rhs: Val, budget: &mut u64) -> Res<Val> {
    if op == "@" {
        return match (lhs, rhs) {
            (Val::Matrix(a), Val::Matrix(b)) => a.product(&b, budget)?.finish(),
            _ => Err(Error::Domain),
        };
    }
    elementwise(&[lhs, rhs], budget, |v, b| {
        scalar::binary(v[0].clone(), op, v[1].clone(), b)
    })
}

fn range(start: &Num, end: &Num, step: &Num, budget: &mut u64) -> Res<Val> {
    if step.is_zero() {
        return Err(Error::Domain);
    }
    let steps = number::limited((end - start) / step, budget)?;
    let count = dimension(&(steps.floor() + Num::one()))?;
    Matrix::generate(count, 1, budget, |r, _, b| {
        number::limited(start + step * Num::from_integer(r.into()), b)
    })?
    .finish()
}

/// The overloads of random, min and max are selected by the caller's arguments.
pub(crate) fn is_function(name: &str) -> bool {
    matches!(
        name,
        "eye"
            | "zeros"
            | "ones"
            | "diag"
            | "range"
            | "reshape"
            | "repeat"
            | "T"
            | "transpose"
            | "det"
            | "inv"
            | "solve"
            | "eigenvalues"
            | "sum"
            | "mean"
            | "sort"
    )
}

pub(crate) fn call(name: &str, args: Vec<Val>, budget: &mut u64) -> Res<Val> {
    use Val::{Matrix as M, Num as N};
    let out = match (name, args.as_slice()) {
        ("eye", [N(n)]) => Matrix::identity(dimension(n)?, budget)?,
        ("zeros" | "ones" | "random", [N(m), N(n)]) => {
            Matrix::generate(dimension(m)?, dimension(n)?, budget, |_, _, b| match name {
                "zeros" => Ok(Num::zero()),
                "ones" => Ok(Num::one()),
                _ => scalar::call("random", &[], b),
            })?
        }
        ("random", [N(n)]) => Matrix::generate(dimension(n)?, 1, budget, |_, _, b| {
            scalar::call("random", &[], b)
        })?,
        ("diag", [M(v)]) if v.vector() => {
            let n = v.cells.len();
            Matrix::generate(n, n, budget, |r, c, _| {
                Ok(if r == c {
                    v.cells[r].clone()
                } else {
                    Num::zero()
                })
            })?
        }
        ("range", [N(start), N(end)]) => return range(start, end, &Num::one(), budget),
        ("range", [N(start), N(end), N(step)]) => return range(start, end, step, budget),
        ("reshape", [M(a), N(m), N(n)]) => {
            let (rows, cols) = (dimension(m)?, dimension(n)?);
            if area(rows, cols)? != a.cells.len() {
                return Err(Error::Domain);
            }
            charge(budget, a.cost())?;
            Matrix {
                rows,
                cols,
                cells: a.cells.clone(),
            }
        }
        ("repeat", [M(v), N(n)]) if v.vector() => {
            let size = area(v.cells.len(), dimension(n)?)?;
            let (rows, cols) = if v.cols == 1 { (size, 1) } else { (1, size) };
            Matrix::generate(rows, cols, budget, |r, c, b| {
                number::limited(v.cells[(r + c) % v.cells.len()].clone(), b)
            })?
        }
        ("T" | "transpose", [M(a)]) => a.transpose(budget)?,
        ("det", [M(a)]) => return a.det(budget).map(N),
        ("inv", [M(a)]) => a.inverse(budget)?,
        ("solve", [M(a), M(rhs)]) => a.solve(rhs, budget)?,
        ("eigenvalues", [M(a)]) => return a.eigenvalues(budget),
        ("max" | "min", [M(a)]) => return scalar::call(name, &a.cells, budget).map(N),
        ("sum" | "mean", [M(a)]) => {
            let sum = a
                .cells
                .iter()
                .try_fold(Num::zero(), |s, x| number::limited(s + x, budget))?;
            return if name == "mean" {
                number::limited(sum / Num::from_integer(a.cells.len().into()), budget).map(N)
            } else {
                Ok(N(sum))
            };
        }
        ("sort", [M(a)]) => {
            charge(budget, a.cost() * (1 + u64::from(a.cells.len().ilog2())))?;
            let mut sorted = a.clone();
            sorted.cells.sort_unstable_by(scalar::compare);
            sorted
        }
        _ if is_function(name) || name == "random" => return Err(Error::Domain),
        _ => return elementwise(&args, budget, |v, b| scalar::call(name, v, b)),
    };
    out.finish()
}
