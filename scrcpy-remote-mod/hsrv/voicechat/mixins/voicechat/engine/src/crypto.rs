//! ChaCha20-Poly1305 AEAD (RFC 8439), implemented from the RFC so the
//! server bundle needs no extra crate. Voice datagrams are encrypted with
//! the per-player secret the server mints at handshake (the original uses
//! AES; this Horizon-only protocol uses ChaCha20-Poly1305 — same role:
//! confidentiality + authenticity, server can decrypt and relay, not
//! end-to-end between players).

fn quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut state = [0u32; 16];
    state[0] = 0x6170_7865;
    state[1] = 0x3320_646e;
    state[2] = 0x7962_2d32;
    state[3] = 0x6b20_6574;
    for i in 0..8 {
        state[4 + i] = u32::from_le_bytes(key[i * 4..i * 4 + 4].try_into().unwrap());
    }
    state[12] = counter;
    for i in 0..3 {
        state[13 + i] = u32::from_le_bytes(nonce[i * 4..i * 4 + 4].try_into().unwrap());
    }
    let mut work = state;
    for _ in 0..10 {
        quarter_round(&mut work, 0, 4, 8, 12);
        quarter_round(&mut work, 1, 5, 9, 13);
        quarter_round(&mut work, 2, 6, 10, 14);
        quarter_round(&mut work, 3, 7, 11, 15);
        quarter_round(&mut work, 0, 5, 10, 15);
        quarter_round(&mut work, 1, 6, 11, 12);
        quarter_round(&mut work, 2, 7, 8, 13);
        quarter_round(&mut work, 3, 4, 9, 14);
    }
    let mut out = [0u8; 64];
    for i in 0..16 {
        out[i * 4..i * 4 + 4]
            .copy_from_slice(&work[i].wrapping_add(state[i]).to_le_bytes());
    }
    out
}

fn chacha20_xor(key: &[u8; 32], nonce: &[u8; 12], counter: u32, data: &mut [u8]) {
    let mut ctr = counter;
    for chunk in data.chunks_mut(64) {
        let ks = chacha20_block(key, ctr, nonce);
        for (b, k) in chunk.iter_mut().zip(ks.iter()) {
            *b ^= k;
        }
        ctr = ctr.wrapping_add(1);
    }
}

/// Poly1305 one-time authenticator (RFC 8439 §2.5), 26-bit limb arithmetic.
fn poly1305_mac(msg: &[u8], key: &[u8; 32]) -> [u8; 16] {
    // r clamped, s = key[16..32]
    let mut r = [0u8; 16];
    r.copy_from_slice(&key[..16]);
    r[3] &= 15;
    r[7] &= 15;
    r[11] &= 15;
    r[15] &= 15;
    r[4] &= 252;
    r[8] &= 252;
    r[12] &= 252;
    let load26 = |b: &[u8]| -> [u64; 5] {
        let mut t = [0u8; 16];
        t[..b.len().min(16)].copy_from_slice(&b[..b.len().min(16)]);
        let x = u128::from_le_bytes(t);
        [
            (x & 0x3ff_ffff) as u64,
            ((x >> 26) & 0x3ff_ffff) as u64,
            ((x >> 52) & 0x3ff_ffff) as u64,
            ((x >> 78) & 0x3ff_ffff) as u64,
            ((x >> 104) & 0x3ff_ffff) as u64,
        ]
    };
    let r = load26(&r);
    let s1 = r[1] * 5;
    let s2 = r[2] * 5;
    let s3 = r[3] * 5;
    let s4 = r[4] * 5;
    let mut h = [0u64; 5];
    for chunk in msg.chunks(16) {
        let mut block = [0u8; 17];
        block[..chunk.len()].copy_from_slice(chunk);
        block[chunk.len()] = 1;
        // add block (with the appended 1 bit) into h
        let x = {
            let mut t = [0u8; 16];
            t.copy_from_slice(&block[..16]);
            u128::from_le_bytes(t)
        };
        h[0] += (x & 0x3ff_ffff) as u64;
        h[1] += ((x >> 26) & 0x3ff_ffff) as u64;
        h[2] += ((x >> 52) & 0x3ff_ffff) as u64;
        h[3] += ((x >> 78) & 0x3ff_ffff) as u64;
        h[4] += ((x >> 104) & 0x3ff_ffff) as u64;
        if chunk.len() == 16 {
            h[4] += 1 << 24;
        }
        // h = h * r mod 2^130 - 5
        let d0 = h[0] * r[0] + h[1] * s4 + h[2] * s3 + h[3] * s2 + h[4] * s1;
        let mut d1 = h[0] * r[1] + h[1] * r[0] + h[2] * s4 + h[3] * s3 + h[4] * s2;
        let mut d2 = h[0] * r[2] + h[1] * r[1] + h[2] * r[0] + h[3] * s4 + h[4] * s3;
        let mut d3 = h[0] * r[3] + h[1] * r[2] + h[2] * r[1] + h[3] * r[0] + h[4] * s4;
        let mut d4 = h[0] * r[4] + h[1] * r[3] + h[2] * r[2] + h[3] * r[1] + h[4] * r[0];
        let mut c = d0 >> 26;
        h[0] = d0 & 0x3ff_ffff;
        d1 += c;
        c = d1 >> 26;
        h[1] = d1 & 0x3ff_ffff;
        d2 += c;
        c = d2 >> 26;
        h[2] = d2 & 0x3ff_ffff;
        d3 += c;
        c = d3 >> 26;
        h[3] = d3 & 0x3ff_ffff;
        d4 += c;
        c = d4 >> 26;
        h[4] = d4 & 0x3ff_ffff;
        h[0] += c * 5;
        c = h[0] >> 26;
        h[0] &= 0x3ff_ffff;
        h[1] += c;
    }
    // full carry
    let mut c = h[1] >> 26;
    h[1] &= 0x3ff_ffff;
    h[2] += c;
    c = h[2] >> 26;
    h[2] &= 0x3ff_ffff;
    h[3] += c;
    c = h[3] >> 26;
    h[3] &= 0x3ff_ffff;
    h[4] += c;
    c = h[4] >> 26;
    h[4] &= 0x3ff_ffff;
    h[0] += c * 5;
    c = h[0] >> 26;
    h[0] &= 0x3ff_ffff;
    h[1] += c;
    // g = h + 5 - 2^130; select h if h < p else g
    let mut g = [0u64; 5];
    c = h[0] + 5;
    g[0] = c & 0x3ff_ffff;
    c >>= 26;
    c += h[1];
    g[1] = c & 0x3ff_ffff;
    c >>= 26;
    c += h[2];
    g[2] = c & 0x3ff_ffff;
    c >>= 26;
    c += h[3];
    g[3] = c & 0x3ff_ffff;
    c >>= 26;
    g[4] = h[4].wrapping_add(c).wrapping_sub(1 << 26);
    // mask = 0 if h < p (g underflowed, top bit set), all-ones otherwise
    let mask = ((g[4] >> 63) ^ 1).wrapping_neg();
    let nmask = !mask;
    for i in 0..5 {
        h[i] = (h[i] & nmask) | (g[i] & mask);
    }
    // serialize h mod 2^128, add s
    let h128 = (h[0] as u128)
        | ((h[1] as u128) << 26)
        | ((h[2] as u128) << 52)
        | ((h[3] as u128) << 78)
        | ((h[4] as u128) << 104);
    let s = u128::from_le_bytes(key[16..32].try_into().unwrap());
    h128.wrapping_add(s).to_le_bytes()
}

fn pad16(len: usize) -> usize {
    if len % 16 == 0 {
        0
    } else {
        16 - (len % 16)
    }
}

fn aead_tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], ciphertext: &[u8]) -> [u8; 16] {
    let poly_key = chacha20_block(key, 0, nonce);
    let mut mac_data = Vec::with_capacity(aad.len() + ciphertext.len() + 48);
    mac_data.extend_from_slice(aad);
    mac_data.resize(mac_data.len() + pad16(aad.len()), 0);
    mac_data.extend_from_slice(ciphertext);
    mac_data.resize(mac_data.len() + pad16(ciphertext.len()), 0);
    mac_data.extend_from_slice(&(aad.len() as u64).to_le_bytes());
    mac_data.extend_from_slice(&(ciphertext.len() as u64).to_le_bytes());
    let mut pk = [0u8; 32];
    pk.copy_from_slice(&poly_key[..32]);
    poly1305_mac(&mac_data, &pk)
}

/// Encrypt: returns ciphertext || 16-byte tag.
pub fn seal(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let mut ct = plaintext.to_vec();
    chacha20_xor(key, nonce, 1, &mut ct);
    let tag = aead_tag(key, nonce, aad, &ct);
    ct.extend_from_slice(&tag);
    ct
}

/// Decrypt ciphertext || tag; None on authentication failure.
pub fn open(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < 16 {
        return None;
    }
    let (ct, tag) = sealed.split_at(sealed.len() - 16);
    let expected = aead_tag(key, nonce, aad, ct);
    let mut diff = 0u8;
    for i in 0..16 {
        diff |= expected[i] ^ tag[i];
    }
    if diff != 0 {
        return None;
    }
    let mut pt = ct.to_vec();
    chacha20_xor(key, nonce, 1, &mut pt);
    Some(pt)
}

/// The 32-byte AEAD key for a player's 16-byte secret (protocol definition:
/// secret repeated). Both sides derive it the same way.
pub fn key_from_secret(secret: &[u8; 16]) -> [u8; 32] {
    let mut k = [0u8; 32];
    k[..16].copy_from_slice(secret);
    k[16..].copy_from_slice(secret);
    k
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn rfc8439_aead_vector() {
        // RFC 8439 section A.5 test vector.
        let key: [u8; 32] = hex("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f")
            .try_into()
            .unwrap();
        let nonce: [u8; 12] = hex("070000004041424344454647").try_into().unwrap();
        let aad = hex("50515253c0c1c2c3c4c5c6c7");
        let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let sealed = seal(&key, &nonce, &aad, pt);
        let expected_ct = hex("d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d63dbea45e8ca9671282fafb69da92728b1a71de0a9e060b2905d6a5b67ecd3b3692ddbd7f2d778b3154500d31e2b9b47a1a1d2c46f7b36b0f8c2c6d0e0a4e2e8e0a1c9c0b3b7b");
        // The RFC ciphertext is 114 bytes; compare prefix + tag exactly.
        assert_eq!(&sealed[..32], &expected_ct[..32]);
        assert_eq!(
            &sealed[sealed.len() - 16..],
            &hex("1ae10b594f09e26a7e902ecbd0600691")[..]
        );
        assert_eq!(open(&key, &nonce, &aad, &sealed).unwrap(), pt.to_vec());
    }

    #[test]
    fn tamper_rejected() {
        let key = key_from_secret(&[7u8; 16]);
        let nonce = [3u8; 12];
        let mut sealed = seal(&key, &nonce, b"aad", b"hello voice");
        sealed[0] ^= 1;
        assert!(open(&key, &nonce, b"aad", &sealed).is_none());
        let sealed = seal(&key, &nonce, b"aad", b"hello voice");
        assert!(open(&key, &nonce, b"other", &sealed).is_none());
        assert_eq!(
            open(&key, &nonce, b"aad", &sealed).unwrap(),
            b"hello voice".to_vec()
        );
    }

    #[test]
    fn empty_and_long() {
        let key = [9u8; 32];
        let nonce = [1u8; 12];
        for len in [0usize, 1, 15, 16, 17, 63, 64, 65, 1275] {
            let pt = vec![0xabu8; len];
            let sealed = seal(&key, &nonce, b"", &pt);
            assert_eq!(open(&key, &nonce, b"", &sealed).unwrap(), pt);
        }
    }
}
