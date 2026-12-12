//! Small rigid-transform math for bones: 3x3 rotation matrices, uniform scale, and
//! conversions to and from glTF quaternions and column-major 4x4 matrices.
//!
//! Conventions: a [`Mat3`] is row-major and acts on column vectors (`v' = R * v`), which
//! is how NIF files store `NiAVObject` rotations. A [`Transform`] maps a point `p` to
//! `R * (s * p) + t`.

use serde::{Deserialize, Serialize};

pub type Vec3 = [f64; 3];

/// Row-major 3x3 matrix.
pub type Mat3 = [[f64; 3]; 3];

pub const IDENTITY3: Mat3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

#[must_use]
pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[must_use]
pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[must_use]
pub fn scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[must_use]
pub fn length(a: Vec3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

#[must_use]
pub fn distance(a: Vec3, b: Vec3) -> f64 {
    length(sub(a, b))
}

#[must_use]
pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[must_use]
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Unit vector, or `None` for a (near) zero vector.
#[must_use]
pub fn normalize(a: Vec3) -> Option<Vec3> {
    let l = length(a);
    (l > 1e-12).then(|| scale(a, 1.0 / l))
}

/// Shortest rotation that turns direction `from` into direction `to`.
#[must_use]
pub fn rotation_between(from: Vec3, to: Vec3) -> Mat3 {
    let (Some(a), Some(b)) = (normalize(from), normalize(to)) else {
        return IDENTITY3;
    };
    let c = cross(a, b);
    let d = dot(a, b).clamp(-1.0, 1.0);
    if length(c) < 1e-12 {
        if d > 0.0 {
            return IDENTITY3;
        }
        let helper = if a[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        return axis_angle(cross(a, helper), std::f64::consts::PI);
    }
    axis_angle(c, length(c).atan2(d))
}

#[must_use]
pub fn mat_mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
        }
    }
    out
}

#[must_use]
pub fn mat_vec(m: &Mat3, v: Vec3) -> Vec3 {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

#[must_use]
pub fn transpose(m: &Mat3) -> Mat3 {
    [
        [m[0][0], m[1][0], m[2][0]],
        [m[0][1], m[1][1], m[2][1]],
        [m[0][2], m[1][2], m[2][2]],
    ]
}

/// Rotation matrix from a unit quaternion given in glTF order `[x, y, z, w]`.
#[must_use]
pub fn quat_to_mat(q: [f64; 4]) -> Mat3 {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    let (x, y, z, w) = if n > 0.0 {
        (q[0] / n, q[1] / n, q[2] / n, q[3] / n)
    } else {
        (0.0, 0.0, 0.0, 1.0)
    };
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

/// Unit quaternion `[x, y, z, w]` from a (near-)orthonormal rotation matrix.
#[must_use]
pub fn mat_to_quat(m: &Mat3) -> [f64; 4] {
    let tr = m[0][0] + m[1][1] + m[2][2];
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [
            (m[2][1] - m[1][2]) / s,
            (m[0][2] - m[2][0]) / s,
            (m[1][0] - m[0][1]) / s,
            0.25 * s,
        ]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        [
            0.25 * s,
            (m[0][1] + m[1][0]) / s,
            (m[0][2] + m[2][0]) / s,
            (m[2][1] - m[1][2]) / s,
        ]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        [
            (m[0][1] + m[1][0]) / s,
            0.25 * s,
            (m[1][2] + m[2][1]) / s,
            (m[0][2] - m[2][0]) / s,
        ]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        [
            (m[0][2] + m[2][0]) / s,
            (m[1][2] + m[2][1]) / s,
            0.25 * s,
            (m[1][0] - m[0][1]) / s,
        ]
    };
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if n > 0.0 {
        [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// Rotation of `angle_rad` around a unit `axis`.
#[must_use]
pub fn axis_angle(axis: Vec3, angle_rad: f64) -> Mat3 {
    let (s, c) = angle_rad.sin_cos();
    let l = length(axis);
    let [x, y, z] = if l > 0.0 {
        scale(axis, 1.0 / l)
    } else {
        [0.0, 0.0, 1.0]
    };
    let t = 1.0 - c;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ]
}

/// Inverse of a general 3x3 matrix, `None` when it is singular.
#[must_use]
pub fn mat_inverse(m: &Mat3) -> Option<Mat3> {
    let c =
        |r1: usize, c1: usize, r2: usize, c2: usize| m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1];
    let det = m[0][0] * c(1, 1, 2, 2) - m[0][1] * c(1, 0, 2, 2) + m[0][2] * c(1, 0, 2, 1);
    if det.abs() < 1e-12 {
        return None;
    }
    let k = 1.0 / det;
    Some([
        [c(1, 1, 2, 2) * k, -c(0, 1, 2, 2) * k, c(0, 1, 1, 2) * k],
        [-c(1, 0, 2, 2) * k, c(0, 0, 2, 2) * k, -c(0, 0, 1, 2) * k],
        [c(1, 0, 2, 1) * k, -c(0, 0, 2, 1) * k, c(0, 0, 1, 1) * k],
    ])
}

/// Translation, rotation and uniform scale, as stored by NIF nodes and glTF TRS nodes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Mat3,
    pub scale: f64,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Self = Self {
        translation: [0.0; 3],
        rotation: IDENTITY3,
        scale: 1.0,
    };

    #[must_use]
    pub fn from_translation(t: Vec3) -> Self {
        Self {
            translation: t,
            ..Self::IDENTITY
        }
    }

    /// Maps a point: `R * (s * p) + t`.
    #[must_use]
    pub fn apply(&self, p: Vec3) -> Vec3 {
        add(
            mat_vec(&self.rotation, scale(p, self.scale)),
            self.translation,
        )
    }

    /// `self ∘ child`: first `child`, then `self` (parent world ∘ child local = child world).
    #[must_use]
    pub fn compose(&self, child: &Self) -> Self {
        Self {
            translation: self.apply(child.translation),
            rotation: mat_mul(&self.rotation, &child.rotation),
            scale: self.scale * child.scale,
        }
    }

    /// Inverse transform (non-zero scale). Uses the transpose for proper rotations and a
    /// full matrix inverse for mirrored or skewed ones.
    #[must_use]
    pub fn inverse(&self) -> Self {
        let rt = if self.is_proper_rotation() {
            transpose(&self.rotation)
        } else {
            mat_inverse(&self.rotation).unwrap_or_else(|| transpose(&self.rotation))
        };
        let s = if self.scale.abs() > f64::EPSILON {
            1.0 / self.scale
        } else {
            1.0
        };
        let t = scale(mat_vec(&rt, self.translation), -s);
        Self {
            translation: t,
            rotation: rt,
            scale: s,
        }
    }

    /// Column-major 4x4 matrix (glTF layout).
    #[must_use]
    pub fn to_cols(&self) -> [f64; 16] {
        let r = &self.rotation;
        let s = self.scale;
        let t = self.translation;
        [
            r[0][0] * s,
            r[1][0] * s,
            r[2][0] * s,
            0.0,
            r[0][1] * s,
            r[1][1] * s,
            r[2][1] * s,
            0.0,
            r[0][2] * s,
            r[1][2] * s,
            r[2][2] * s,
            0.0,
            t[0],
            t[1],
            t[2],
            1.0,
        ]
    }

    /// Decompose a column-major 4x4 matrix. The uniform scale is the mean column length;
    /// any non-uniform scale, mirroring or skew stays in `rotation`.
    #[must_use]
    pub fn from_cols(m: &[f64; 16]) -> Self {
        let cols = [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]];
        let lens = [length(cols[0]), length(cols[1]), length(cols[2])];
        let mut s = (lens[0] + lens[1] + lens[2]) / 3.0;
        if s <= f64::EPSILON {
            s = 1.0;
        }
        // Divide by the uniform scale only, so `rotation * scale` reproduces the matrix
        // exactly, also for mirrored or skewed matrices.
        let mut r = IDENTITY3;
        for (c, col) in cols.iter().enumerate() {
            for row in 0..3 {
                r[row][c] = col[row] / s;
            }
        }
        Self {
            translation: [m[12], m[13], m[14]],
            rotation: r,
            scale: s,
        }
    }

    /// Whether `rotation` is orthonormal with determinant +1, i.e. representable as a
    /// quaternion.
    #[must_use]
    pub fn is_proper_rotation(&self) -> bool {
        let m = &self.rotation;
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        if (det - 1.0).abs() > 1e-4 {
            return false;
        }
        (0..3).all(|r| {
            (0..3).all(|c| {
                let d: f64 = (0..3).map(|k| m[r][k] * m[c][k]).sum();
                (d - if r == c { 1.0 } else { 0.0 }).abs() <= 1e-4
            })
        })
    }

    /// glTF TRS triple (`translation`, quaternion `[x,y,z,w]`, uniform scale).
    #[must_use]
    pub fn to_trs(&self) -> (Vec3, [f64; 4], f64) {
        (self.translation, mat_to_quat(&self.rotation), self.scale)
    }

    #[must_use]
    pub fn from_trs(t: Vec3, q: [f64; 4], s: [f64; 3]) -> Self {
        Self {
            translation: t,
            rotation: quat_to_mat(q),
            scale: (s[0] + s[1] + s[2]) / 3.0,
        }
    }

    /// Largest absolute difference between the components of two transforms.
    #[must_use]
    pub fn max_abs_diff(&self, other: &Self) -> f64 {
        let mut d = (self.scale - other.scale).abs();
        for i in 0..3 {
            d = d.max((self.translation[i] - other.translation[i]).abs());
            for j in 0..3 {
                d = d.max((self.rotation[i][j] - other.rotation[i][j]).abs());
            }
        }
        d
    }
}
