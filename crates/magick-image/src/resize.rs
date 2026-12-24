// SPDX-License-Identifier: ImageMagick
// Copyright (c) 1999 ImageMagick Studio LLC

use crate::{EPSILON, Image, Pixel, QUANTUM_SCALE, reciprocal};
use std::f64::consts::{FRAC_PI_2, PI, SQRT_2};

/// How pixels are weighted when an image is resized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Bartlett,
    Blackman,
    Bohman,
    Box,
    Catrom,
    Cosine,
    Cubic,
    Gaussian,
    Hamming,
    Hann,
    Hermite,
    Jinc,
    Kaiser,
    Lagrange,
    Lanczos,
    Lanczos2,
    Lanczos2Sharp,
    LanczosRadius,
    LanczosSharp,
    Mitchell,
    Parzen,
    Point,
    Quadratic,
    Robidoux,
    RobidouxSharp,
    Sinc,
    Spline,
    Triangle,
    Welch,
}

/// A weighting function. Every function is symmetric and gets the distance.
#[derive(Clone, Copy)]
enum Function {
    Blackman,
    Bohman,
    Box,
    Cosine,
    Cubic([f64; 7]),
    Gaussian,
    Hamming,
    Hann,
    Jinc,
    Kaiser,
    Lagrange,
    Quadratic,
    Sinc,
    SincFast,
    Triangle,
    Welch,
}

/// The cubic function with these values of B and C.
fn cubic(b: f64, c: f64) -> Function {
    let two_b = b + b;
    Function::Cubic([
        1.0 - (1.0 / 3.0) * b,
        -3.0 + two_b + c,
        2.0 - 1.5 * b - c,
        (4.0 / 3.0) * b + 4.0 * c,
        -8.0 * c - two_b,
        b + 5.0 * c,
        (-1.0 / 6.0) * b - c,
    ])
}

const LAGRANGE_SUPPORT: f64 = 2.0;
const KAISER_BETA: f64 = 6.5;

impl Function {
    fn at(self, x: f64) -> f64 {
        match self {
            Self::Blackman => {
                let cosine = (PI * x).cos();
                0.34 + cosine * (0.5 + cosine * 0.16)
            }
            Self::Bohman => {
                let cosine = (PI * x).cos();
                let sine = (1.0 - cosine * cosine).sqrt();
                (1.0 - x) * cosine + (1.0 / PI) * sine
            }
            Self::Box => 1.0,
            Self::Cosine => (FRAC_PI_2 * x).cos(),
            Self::Cubic([p0, p2, p3, q0, q1, q2, q3]) => {
                if x < 1.0 {
                    p0 + x * (x * (p2 + x * p3))
                } else if x < 2.0 {
                    q0 + x * (q1 + x * (q2 + x * q3))
                } else {
                    0.0
                }
            }
            // Sigma is half a pixel.
            Self::Gaussian => (-2.0 * x * x).exp(),
            Self::Hamming => 0.54 + 0.46 * (PI * x).cos(),
            Self::Hann => 0.5 + 0.5 * (PI * x).cos(),
            Self::Jinc => {
                if x == 0.0 {
                    0.5 * PI
                } else {
                    bessel_order_one(PI * x) / x
                }
            }
            Self::Kaiser => {
                reciprocal(bessel_i0(KAISER_BETA)) * bessel_i0(KAISER_BETA * (1.0 - x * x).sqrt())
            }
            Self::Lagrange => {
                if x > LAGRANGE_SUPPORT {
                    return 0.0;
                }
                let piece = (LAGRANGE_SUPPORT + x) as i64;
                let factors = (0..(2.0 * LAGRANGE_SUPPORT) as i64).filter(|&i| i != piece);
                factors.fold(1.0, |value, i| {
                    let distance = (piece - i) as f64;
                    value * ((distance - x) / distance)
                })
            }
            Self::Quadratic => {
                if x < 0.5 {
                    0.75 - x * x
                } else if x < 1.5 {
                    0.5 * (x - 1.5) * (x - 1.5)
                } else {
                    0.0
                }
            }
            Self::Sinc => sinc(x),
            Self::SincFast => sinc_fast(x),
            Self::Triangle => (1.0 - x).max(0.0),
            Self::Welch => (1.0 - x * x).max(0.0),
        }
    }
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let alpha = PI * x;
    alpha.sin() / alpha
}

/// A polynomial with the coefficients of the lowest power first.
fn polynomial(x: f64, coefficients: &[f64]) -> f64 {
    let (last, rest) = coefficients.split_last().expect("not empty");
    rest.iter().rev().fold(*last, |sum, c| c + x * sum)
}

/// The sinc function with the small error that the 16-bit version of
/// ImageMagick allows.
fn sinc_fast(x: f64) -> f64 {
    const C: [f64; 10] = [
        0.0017361110735732023,
        -0.0003842409211149466,
        3.942011823593181e-05,
        -2.509633016091172e-06,
        1.1190203281809579e-07,
        -3.728951014087796e-09,
        9.576941966775726e-11,
        -1.872085777765907e-12,
        2.5352432142686477e-14,
        -1.770848050107011e-16,
    ];

    if x > 4.0 {
        return sinc(x);
    }
    let xx = x * x;
    (xx - 1.0) * (xx - 4.0) * (xx - 9.0) * (xx - 16.0) * polynomial(xx, &C)
}

/// The Bessel function of the first kind and order one.
fn bessel_order_one(x: f64) -> f64 {
    const J1: [[f64; 9]; 2] = [
        [
            5.811993540016061e20,
            -6.672106568924916e19,
            2.3164335806340024e18,
            -3.588817569910106e16,
            290879526383477.56,
            -1322983480332.1265,
            3413234182.3017006,
            -4695753.530642996,
            2701.1227108923235,
        ],
        [
            1.1623987080032122e21,
            1.185770712190321e19,
            6.092061398917522e16,
            208166122130760.75,
            524371026216.76495,
            1013863514.358674,
            1501793.5949985855,
            1606.9315734814877,
            1.0,
        ],
    ];
    const P1: [[f64; 6]; 2] = [
        [
            35224.66491336798,
            62758.84524716128,
            31353.963110915956,
            4985.4832060594335,
            211.15291828539623,
            1.2571716929145342,
        ],
        [
            35224.66491336798,
            62694.34695935605,
            31240.406381904104,
            4930.396490181089,
            203.07751891347593,
            1.0,
        ],
    ];
    const Q1: [[f64; 6]; 2] = [
        [
            351.17519143035526,
            721.0391804904475,
            425.98730116544425,
            83.18989576738508,
            4.568171629551227,
            0.03532840052740124,
        ],
        [
            7491.737417180912,
            15414.177339265098,
            9152.231701516992,
            1811.1867005523513,
            103.81875854621337,
            1.0,
        ],
    ];
    // `y` is multiplied twice instead of squared, which rounds differently.
    fn quotient<const N: usize>(y: f64, [p, q]: &[[f64; N]; 2]) -> f64 {
        let sum = |c: &[f64; N]| {
            c[..N - 1]
                .iter()
                .rev()
                .fold(c[N - 1], |sum, c| sum * y * y + c)
        };
        sum(p) / sum(q)
    }

    if x == 0.0 {
        return 0.0;
    }
    if x < 8.0 {
        return x * quotient(x, &J1);
    }
    let y = 8.0 / x;
    let (sin, cos) = (x.sin(), x.cos());
    (2.0 / (PI * x)).sqrt()
        * (quotient(y, &P1) * (1.0 / SQRT_2 * (sin - cos))
            - y * quotient(y, &Q1) * (-1.0 / SQRT_2 * (sin + cos)))
}

/// The modified Bessel function of the first kind and order zero.
fn bessel_i0(x: f64) -> f64 {
    let y = x * x / 4.0;
    let (mut sum, mut term, mut i) = (1.0, y, 2.0);
    while term > EPSILON {
        sum += term;
        term *= y / (i * i);
        i += 1.0;
    }
    sum
}

/// A filter with its window function and size.
struct Weights {
    function: Function,
    window: Function,
    /// Maps the support to the first zero of the window function.
    scale: f64,
    support: f64,
    blur: f64,
}

impl Weights {
    fn new(filter: Filter) -> Self {
        let plain = |function, support| Self {
            function,
            window: Function::Box,
            scale: 0.5 * reciprocal(support),
            support,
            blur: 1.0,
        };
        let windowed = |window, scale: f64, support, blur| Self {
            function: Function::SincFast,
            window,
            scale: scale * reciprocal(support),
            support,
            blur,
        };
        match filter {
            Filter::Bartlett => windowed(Function::Triangle, 1.0, 4.0, 1.0),
            Filter::Blackman => windowed(Function::Blackman, 1.0, 4.0, 1.0),
            Filter::Bohman => windowed(Function::Bohman, 1.0, 4.0, 1.0),
            Filter::Hamming => windowed(Function::Hamming, 1.0, 4.0, 1.0),
            Filter::Hann => windowed(Function::Hann, 1.0, 4.0, 1.0),
            Filter::Kaiser => windowed(Function::Kaiser, 1.0, 4.0, 1.0),
            Filter::Parzen => windowed(cubic(1.0, 0.0), 2.0, 4.0, 1.0),
            Filter::Cosine => windowed(Function::Cosine, 1.0, 3.0, 1.0),
            Filter::Welch => windowed(Function::Welch, 1.0, 3.0, 1.0),
            Filter::Lanczos | Filter::LanczosRadius => windowed(Function::SincFast, 1.0, 3.0, 1.0),
            Filter::LanczosSharp => windowed(Function::SincFast, 1.0, 3.0, 0.9812505644269356),
            Filter::Lanczos2 => windowed(Function::SincFast, 1.0, 2.0, 1.0),
            Filter::Lanczos2Sharp => windowed(Function::SincFast, 1.0, 2.0, 0.9549963639785485),
            Filter::Box => plain(Function::Box, 0.5),
            Filter::Point => plain(Function::Box, 0.0),
            Filter::Triangle => plain(Function::Triangle, 1.0),
            Filter::Hermite => plain(cubic(0.0, 0.0), 1.0),
            Filter::Gaussian => plain(Function::Gaussian, 2.0),
            Filter::Quadratic => plain(Function::Quadratic, 1.5),
            Filter::Cubic | Filter::Spline => plain(cubic(1.0, 0.0), 2.0),
            Filter::Catrom => plain(cubic(0.0, 0.5), 2.0),
            Filter::Mitchell => plain(cubic(1.0 / 3.0, 1.0 / 3.0), 2.0),
            Filter::Robidoux => plain(cubic(0.3782157550939987, 0.3108921224530007), 2.0),
            Filter::RobidouxSharp => plain(cubic(0.2620145123990142, 0.3689927438004929), 2.0),
            Filter::Lagrange => plain(Function::Lagrange, LAGRANGE_SUPPORT),
            Filter::Sinc => plain(Function::Sinc, 4.0),
            // The third zero of the function.
            Filter::Jinc => plain(Function::Jinc, 3.238315484166236),
        }
    }

    fn at(&self, x: f64) -> f64 {
        let x = x.abs() * reciprocal(self.blur);
        let window = match self.window {
            Function::Box => 1.0,
            window => window.at(x * self.scale),
        };
        window * self.function.at(x)
    }

    /// The source pixels of every target pixel: the first one and the weights.
    fn spread(&self, from: usize, to: usize) -> Vec<(usize, Vec<f64>)> {
        let factor = to as f64 / from as f64;
        let mut scale = (1.0 / factor + EPSILON).max(1.0);
        let mut support = scale * (self.support * self.blur);
        if support < 0.5 {
            (support, scale) = (0.5, 1.0);
        }
        let scale = reciprocal(scale);
        let spread = |target: usize| {
            let center = (target as f64 + 0.5) / factor + EPSILON;
            let start = (center - support + 0.5).max(0.0) as usize;
            let stop = (center + support + 0.5).min(from as f64) as usize;
            let mut weights: Vec<f64> = (start..stop)
                .map(|source| self.at(scale * (source as f64 - center + 0.5)))
                .collect();
            let density = weights.iter().fold(0.0, |sum, weight| sum + weight);
            if density != 0.0 && density != 1.0 {
                let density = reciprocal(density);
                weights.iter_mut().for_each(|weight| *weight *= density);
            }
            (start, weights)
        };
        (0..to).map(spread).collect()
    }
}

/// Adds up the pixels. Colors count as much as their alpha.
fn blend<'a>(weights: &[f64], pixels: impl Iterator<Item = &'a Pixel>) -> Pixel {
    let (mut sum, mut gamma) = ([0.0; 4], 0.0);
    for (weight, pixel) in weights.iter().zip(pixels) {
        let alpha = weight * QUANTUM_SCALE * f64::from(pixel[3]);
        for channel in 0..3 {
            sum[channel] += alpha * f64::from(pixel[channel]);
        }
        sum[3] += weight * f64::from(pixel[3]);
        gamma += alpha;
    }
    let gamma = reciprocal(gamma);
    [
        (gamma * sum[0]) as f32,
        (gamma * sum[1]) as f32,
        (gamma * sum[2]) as f32,
        sum[3] as f32,
    ]
}

impl Image {
    /// Scales the image. Filters with negative weights can give values below 0
    /// and above [`QUANTUM_RANGE`](crate::QUANTUM_RANGE).
    pub fn resize(&self, width: usize, height: usize, filter: Filter) -> Self {
        let weights = Weights::new(filter);
        if width as f64 / self.width as f64 > height as f64 / self.height as f64 {
            self.resize_columns(width, &weights)
                .resize_rows(height, &weights)
        } else {
            self.resize_rows(height, &weights)
                .resize_columns(width, &weights)
        }
    }

    fn resize_rows(&self, height: usize, weights: &Weights) -> Self {
        let spread = weights.spread(self.height, height);
        let columns = |(start, weights): (usize, Vec<f64>)| {
            (0..self.width).map(move |x| {
                let column = self.pixels[start * self.width + x..]
                    .iter()
                    .step_by(self.width);
                blend(&weights, column)
            })
        };
        let pixels = spread.into_iter().flat_map(columns).collect();
        Self::from_pixels(self.width, height, pixels)
    }

    fn resize_columns(&self, width: usize, weights: &Weights) -> Self {
        let spread = weights.spread(self.width, width);
        let pixels = self.rows().flat_map(|row| {
            spread
                .iter()
                .map(move |(start, weights)| blend(weights, row[*start..].iter()))
        });
        Self::from_pixels(width, self.height, pixels.collect())
    }
}
