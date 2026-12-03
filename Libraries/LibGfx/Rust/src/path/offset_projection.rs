/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use super::curves::{Curve, Point};

type Polynomial = Vec<f64>;

fn power_basis(points: &[f64]) -> Polynomial {
    match *points {
        [a, b] => vec![a, b - a],
        [a, b, c] => vec![a, 2.0 * (b - a), (c - b) - (b - a)],
        [a, b, c, d] => vec![
            a,
            3.0 * (b - a),
            3.0 * ((c - b) - (b - a)),
            (d - c) - 2.0 * (c - b) + (b - a),
        ],
        _ => unreachable!(),
    }
}

fn derivative(p: &[f64]) -> Polynomial {
    if p.len() == 1 {
        return vec![0.0];
    }
    p.iter()
        .enumerate()
        .skip(1)
        .map(|(i, &value)| i as f64 * value)
        .collect()
}

fn product(a: &[f64], b: &[f64]) -> Polynomial {
    let mut result = vec![0.0; a.len() + b.len() - 1];
    for (i, a) in a.iter().enumerate() {
        for (j, b) in b.iter().enumerate() {
            result[i + j] += a * b;
        }
    }
    result
}

fn difference(mut a: Polynomial, b: &[f64]) -> Polynomial {
    a.resize(a.len().max(b.len()), 0.0);
    for (a, b) in a.iter_mut().zip(b) {
        *a -= b;
    }
    a
}

fn evaluate(p: &[f64], t: f64) -> f64 {
    p.iter()
        .rev()
        .fold(0.0, |acc: f64, &coefficient| acc.mul_add(t, coefficient))
}

// Derivative roots divide the polynomial into monotone intervals. Only roots
// where the sign can change are needed; even roots are not strict extrema.
fn roots(mut p: &[f64], from: f64, to: f64) -> Vec<f64> {
    while p.last() == Some(&0.0) {
        p = &p[..p.len() - 1];
    }
    if p.len() < 2 {
        return Vec::new();
    }
    if p.len() == 2 {
        let t = -p[0] / p[1];
        return if from < t && t < to { vec![t] } else { Vec::new() };
    }
    let mut result = Vec::new();
    let mut low = from;
    let mut low_value = evaluate(p, low);
    for high in roots(&derivative(p), from, to).into_iter().chain([to]) {
        let high_value = evaluate(p, high);
        if low_value.is_sign_positive() != high_value.is_sign_positive() {
            let (mut a, mut b) = (low, high);
            for _ in 0..48 {
                let middle = a.midpoint(b);
                if evaluate(p, middle).is_sign_positive() == low_value.is_sign_positive() {
                    a = middle;
                } else {
                    b = middle;
                }
            }
            result.push(a.midpoint(b));
        } else if high_value == 0.0 && high < to {
            result.push(high);
        }
        low = high;
        low_value = high_value;
    }
    result
}

/// The inline projection of the radius-distance neighborhood of a curve over
/// parameters on one side of a horizontal line, clipped to within radius of it.
pub(super) fn project_offset(curve: &Curve, from: f64, to: f64, line: f64, radius: f64, edges: &mut (f64, f64)) {
    let mut include = |point: Point| {
        let distance = (point.y - line).abs().min(radius);
        let reach = ((radius - distance) * (radius + distance)).sqrt();
        edges.0 = edges.0.min(point.x - reach);
        edges.1 = edges.1.max(point.x + reach);
    };
    include(curve.point_at(from));
    include(curve.point_at(to));
    if from == to {
        return;
    }
    if let Curve::Line([first, last]) = curve {
        let tangent = last.minus(*first);
        if tangent.y != 0.0 {
            let offset = radius * tangent.x / tangent.length();
            for distance in [-offset, offset] {
                let t = (line - first.y + distance) / tangent.y;
                if from < t && t < to {
                    include(curve.point_at(t));
                }
            }
        }
        return;
    }

    let weights: &[f64] = match curve {
        Curve::Conic(_, weight) => &[1.0, *weight, 1.0],
        Curve::Quad(_) => &[1.0; 3],
        Curve::Cubic(_) => &[1.0; 4],
        Curve::Line(_) => unreachable!(),
    };
    let points = curve.control_points();
    let coordinate = |value: fn(Point) -> f64, origin| {
        power_basis(
            &points
                .iter()
                .zip(weights)
                .map(|(&p, w)| (value(p) - origin) * w)
                .collect::<Vec<_>>(),
        )
    };
    let x = coordinate(|p| p.x, points[0].x);
    let dy = coordinate(|p| p.y, line);
    let w = if matches!(curve, Curve::Conic(..)) {
        power_basis(weights)
    } else {
        vec![1.0]
    };
    let dw = derivative(&w);
    let numerator_derivative = |p: &[f64]| difference(product(&derivative(p), &w), &product(p, &dw));
    let tx = numerator_derivative(&x);
    let ty = numerator_derivative(&dy);
    // Extremize x ± sqrt(r² - (y - line)²). Squaring the derivative
    // equation gives tx² (r² w² - dy²) = ty² dy². Extra roots are safe:
    // each evaluated point still belongs to the expanded contour.
    let dy_squared = product(&dy, &dy);
    let mut reach_squared = product(&w, &w);
    reach_squared.iter_mut().for_each(|value| *value *= radius * radius);
    let stationary = difference(
        product(&product(&tx, &tx), &difference(reach_squared, &dy_squared)),
        &product(&product(&ty, &ty), &dy_squared),
    );
    for t in roots(&stationary, from, to) {
        include(curve.point_at(t));
    }
}
