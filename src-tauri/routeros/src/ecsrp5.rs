//! Phía client của EC-SRP5 mà RouterOS (từ 6.45) dùng khi đăng nhập MAC-Telnet.
//!
//! Đường cong là Curve25519 viết ở dạng Weierstrass; khóa công khai truyền đi là
//! tọa độ x dạng Montgomery kèm tính chẵn lẻ của y. Cách dựng theo mô tả công khai
//! của Margin Research (MarginResearch/mikrotik_authentication, Apache-2.0).
//!
//! Phép tính không chạy trong thời gian hằng: chỉ dùng cho công cụ client nối cáp
//! trực tiếp, không dùng để làm phía máy chủ.

use num_bigint::BigUint;
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

const MONTGOMERY_A: u32 = 486662;

type Point = Option<(BigUint, BigUint)>;

struct Curve {
    p: BigUint,
    order: BigUint,
    /// Hệ số a của dạng Weierstrass.
    a: BigUint,
    /// A/3 mod p: độ lệch giữa x Montgomery và x Weierstrass.
    shift: BigUint,
}

impl Curve {
    fn new() -> Self {
        let one = BigUint::from(1u32);
        let p = (&one << 255) - BigUint::from(19u32);
        let order = (&one << 252)
            + BigUint::parse_bytes(b"14def9dea2f79cd65812631a5cf5d3ed", 16).expect("hằng số");
        let third = BigUint::from(3u32).modpow(&(&p - 2u32), &p);
        let big_a = BigUint::from(MONTGOMERY_A);
        let shift = &big_a * &third % &p;
        let a = (BigUint::from(3u32) + &p * &big_a * &big_a - &big_a * &big_a) * &third % &p;
        Self { p, order, a, shift }
    }

    fn invert(&self, value: &BigUint) -> BigUint {
        value.modpow(&(&self.p - 2u32), &self.p)
    }

    fn sub(&self, left: &BigUint, right: &BigUint) -> BigUint {
        (left + &self.p - (right % &self.p)) % &self.p
    }

    /// Căn bậc hai modulo p = 2^255 - 19 (p ≡ 5 mod 8).
    fn sqrt(&self, value: &BigUint) -> Option<BigUint> {
        let root = value.modpow(&((&self.p + 3u32) >> 3), &self.p);
        if &(&root * &root % &self.p) == value {
            return Some(root);
        }
        let i = BigUint::from(2u32).modpow(&((&self.p - 1u32) >> 2), &self.p);
        let root = root * i % &self.p;
        (&(&root * &root % &self.p) == value).then_some(root)
    }

    /// Từ x Montgomery và tính chẵn lẻ của y, dựng điểm trên dạng Weierstrass.
    fn lift_x(&self, x: &BigUint, odd: bool) -> Point {
        let x = x % &self.p;
        let y_squared = (&x * &x * &x + BigUint::from(MONTGOMERY_A) * &x * &x + &x) % &self.p;
        let mut y = self.sqrt(&y_squared)?;
        if y.bit(0) != odd && y != BigUint::ZERO {
            y = &self.p - y;
        }
        Some(((x + &self.shift) % &self.p, y))
    }

    fn montgomery_x(&self, point: &Point) -> [u8; 32] {
        match point {
            Some((x, _)) => to_32(&self.sub(x, &self.shift)),
            None => [0; 32],
        }
    }

    fn add(&self, left: &Point, right: &Point) -> Point {
        let Some((x1, y1)) = left else {
            return right.clone();
        };
        let Some((x2, y2)) = right else {
            return left.clone();
        };
        let slope = if x1 == x2 {
            if (y1 + y2) % &self.p == BigUint::ZERO {
                return None;
            }
            (BigUint::from(3u32) * x1 * x1 + &self.a) * self.invert(&(y1 * 2u32 % &self.p))
                % &self.p
        } else {
            self.sub(y2, y1) * self.invert(&self.sub(x2, x1)) % &self.p
        };
        let x3 = self.sub(&self.sub(&(&slope * &slope % &self.p), x1), x2);
        let y3 = self.sub(&(&slope * self.sub(x1, &x3) % &self.p), y1);
        Some((x3, y3))
    }

    fn multiply(&self, scalar: &BigUint, point: &Point) -> Point {
        let mut result = None;
        for bit in (0..scalar.bits()).rev() {
            result = self.add(&result, &result);
            if scalar.bit(bit) {
                result = self.add(&result, point);
            }
        }
        result
    }

    fn base(&self) -> Point {
        self.lift_x(&BigUint::from(9u32), false)
    }

    /// Băm x rồi tăng dần cho tới khi gặp một điểm hợp lệ trên đường cong.
    fn hash_to_point(&self, x: &[u8; 32], odd: bool) -> Point {
        let mut seed = BigUint::from_bytes_be(&sha256(&[x]));
        loop {
            let candidate = BigUint::from_bytes_be(&sha256(&[&to_32(&seed)]));
            if let Some(point) = self.lift_x(&candidate, odd) {
                return Some(point);
            }
            seed += 1u32;
        }
    }

    fn public_key(&self, scalar: &[u8; 32]) -> ([u8; 32], bool) {
        let point = self.multiply(&BigUint::from_bytes_be(scalar), &self.base());
        let odd = point.as_ref().is_some_and(|(_, y)| y.bit(0));
        (self.montgomery_x(&point), odd)
    }
}

fn to_32(value: &BigUint) -> [u8; 32] {
    let bytes = value.to_bytes_be();
    let mut out = [0; 32];
    out[32 - bytes.len()..].copy_from_slice(&bytes);
    out
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part);
    }
    hash.finalize().into()
}

fn password_validator(username: &str, password: &str, salt: &[u8]) -> [u8; 32] {
    let mut identity = sha256(&[username.as_bytes(), b":", password.as_bytes()]);
    let validator = sha256(&[salt, &identity]);
    identity.zeroize();
    validator
}

/// Cặp khóa tạm của một phiên đăng nhập.
pub struct ClientKey {
    private: [u8; 32],
    pub public: [u8; 32],
    pub parity: bool,
}

impl ClientKey {
    pub fn generate() -> Result<Self, String> {
        let mut private = [0; 32];
        getrandom::fill(&mut private).map_err(|_| "Không tạo được số ngẫu nhiên.".to_string())?;
        Ok(Self::from_private(private))
    }

    fn from_private(private: [u8; 32]) -> Self {
        let (public, parity) = Curve::new().public_key(&private);
        Self {
            private,
            public,
            parity,
        }
    }

    /// Mã xác nhận 32 byte gửi cho router để chứng minh biết mật khẩu.
    pub fn proof(
        &self,
        username: &str,
        password: &str,
        salt: &[u8],
        server_public: &[u8; 32],
        server_parity: bool,
    ) -> Result<[u8; 32], String> {
        let curve = Curve::new();
        let mut validator = password_validator(username, password, salt);
        let (gamma_x, _) = curve.public_key(&validator);
        let gamma = curve.hash_to_point(&gamma_x, true);
        let server = curve
            .lift_x(&BigUint::from_bytes_be(server_public), server_parity)
            .ok_or("Router gửi khóa công khai không hợp lệ.")?;
        let shared_base = curve.add(&Some(server), &gamma);
        let j = sha256(&[&self.public, server_public]);
        let scalar = (BigUint::from_bytes_be(&validator) * BigUint::from_bytes_be(&j)
            + BigUint::from_bytes_be(&self.private))
            % &curve.order;
        validator.zeroize();
        let z = curve.montgomery_x(&curve.multiply(&scalar, &shared_base));
        Ok(sha256(&[&j, &z]))
    }
}

impl Drop for ClientKey {
    fn drop(&mut self) {
        self.private.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_constants_and_base_point_are_consistent() {
        let curve = Curve::new();
        assert_eq!(
            curve.a,
            BigUint::parse_bytes(
                b"2aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa984914a144",
                16
            )
            .unwrap()
        );
        assert!(curve.base().is_some());
        // Nhân điểm gốc với bậc của nhóm phải ra điểm vô cực.
        assert!(curve.multiply(&curve.order, &curve.base()).is_none());
    }

    /// Dựng phía router trong test để hai bên phải ra cùng một mã xác nhận.
    /// Việc đối chiếu với RouterOS thật do tests/chr/mactelnet.py đảm nhiệm.
    #[test]
    fn client_and_server_derive_the_same_proof() {
        let curve = Curve::new();
        for (index, password) in ["", "StudioLab-62159", "Mật khẩu có dấu #2"]
            .iter()
            .enumerate()
        {
            let salt = [index as u8 + 1; 16];
            let client = ClientKey::from_private(sha256(&[b"client", &salt]));
            let server_private = BigUint::from_bytes_be(&sha256(&[b"server", &salt]));

            let validator = password_validator("admin", password, &salt);
            let (gamma_x, gamma_odd) = curve.public_key(&validator);
            let server_point = curve.add(
                &curve.multiply(&server_private, &curve.base()),
                &curve.hash_to_point(&gamma_x, false),
            );
            let server_public = curve.montgomery_x(&server_point);
            let server_odd = server_point.unwrap().1.bit(0);

            let proof = client
                .proof("admin", password, &salt, &server_public, server_odd)
                .unwrap();

            let j = sha256(&[&client.public, &server_public]);
            let client_point = curve.lift_x(&BigUint::from_bytes_be(&client.public), client.parity);
            let verifier = curve.lift_x(&BigUint::from_bytes_be(&gamma_x), gamma_odd);
            let shared = curve.multiply(
                &server_private,
                &curve.add(
                    &client_point,
                    &curve.multiply(&BigUint::from_bytes_be(&j), &verifier),
                ),
            );
            assert_eq!(proof, sha256(&[&j, &curve.montgomery_x(&shared)]));

            let wrong = client
                .proof("admin", "sai", &salt, &server_public, server_odd)
                .unwrap();
            assert_ne!(proof, wrong);
        }
    }
}
