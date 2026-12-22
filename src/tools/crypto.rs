//! SM4 / AES 加解密核心：支持 CBC/ECB/CFB/OFB/CTR/GCM 与多种填充方式，
//! 与界面层解耦，便于单元测试。

use aes::{Aes128, Aes192, Aes256};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use ghash::universal_hash::{KeyInit as GHashKeyInit, UniversalHash};
use ghash::GHash;
use rand::RngCore;
use sm4::Sm4;

use crate::i18n::{t, tf};

pub const BLOCK_SIZE: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algo {
    Sm4,
    Aes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Hex,
    Base64,
}

impl Encoding {
    pub fn from_label(label: &str) -> Self {
        match label {
            "Tools.Enc.Hex" => Self::Hex,
            "Tools.Enc.Base64" => Self::Base64,
            _ => Self::Utf8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CipherMode {
    Cbc,
    Ecb,
    Cfb,
    Ofb,
    Ctr,
    Gcm,
}

impl CipherMode {
    pub fn from_label(label: &str) -> Result<Self, String> {
        match label {
            "Tools.Enc.CBC" => Ok(Self::Cbc),
            "Tools.Enc.ECB" => Ok(Self::Ecb),
            "Tools.Enc.CFB" => Ok(Self::Cfb),
            "Tools.Enc.OFB" => Ok(Self::Ofb),
            "Tools.Enc.CTR" => Ok(Self::Ctr),
            "Tools.Enc.GCM" => Ok(Self::Gcm),
            other => Err(format!("{}：{other}", t("Tools.Enc.ErrMode"))),
        }
    }

    pub fn uses_padding(self) -> bool {
        matches!(self, Self::Cbc | Self::Ecb)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Padding {
    Pkcs5,
    Pkcs7,
    Zeros,
    Iso10126,
    AnsiX923,
    Iso7816,
    None,
}

impl Padding {
    pub fn from_label(label: &str) -> Self {
        match label {
            "Tools.Enc.Pkcs5" => Self::Pkcs5,
            "Tools.Enc.Zeros" => Self::Zeros,
            "Tools.Enc.Iso10126" => Self::Iso10126,
            "Tools.Enc.AnsiX923" => Self::AnsiX923,
            "Tools.Enc.Iso7816" => Self::Iso7816,
            "Tools.Enc.NoPadding" => Self::None,
            _ => Self::Pkcs7,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputEncoding {
    Hex,
    Base64,
}

impl OutputEncoding {
    pub fn from_label(label: &str) -> Self {
        match label {
            "Tools.Enc.Base64" => Self::Base64,
            _ => Self::Hex,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CryptoRequest {
    pub algo: Algo,
    pub mode: CipherMode,
    pub padding: Padding,
    pub text_format: Encoding,
    pub key_format: Encoding,
    pub iv_format: Encoding,
    pub output_format: OutputEncoding,
    pub input_text: String,
    pub key_text: String,
    pub iv_text: String,
    pub upper: bool,
    pub encrypt: bool,
}

/// 按编码格式解码文本。
pub fn decode_encoding(text: &str, encoding: Encoding) -> Result<Vec<u8>, String> {
    match encoding {
        Encoding::Utf8 => Ok(text.as_bytes().to_vec()),
        Encoding::Hex => decode_hex(text),
        Encoding::Base64 => {
            let cleaned: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            B64.decode(cleaned.as_bytes())
                .map_err(|_| t("Tools.Enc.ErrBase64"))
        }
    }
}

pub fn encode_encoding(bytes: &[u8], encoding: OutputEncoding, upper: bool) -> String {
    match encoding {
        OutputEncoding::Hex => {
            let mut s = hex_encode(bytes);
            if upper {
                s = s.to_uppercase();
            }
            s
        }
        OutputEncoding::Base64 => {
            let mut s = B64.encode(bytes);
            if upper {
                s = s.to_uppercase();
            }
            s
        }
    }
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub fn encode_text_output(bytes: &[u8], encoding: Encoding, upper: bool) -> String {
    match encoding {
        Encoding::Utf8 => String::from_utf8_lossy(bytes).to_string(),
        Encoding::Hex => {
            let mut s = hex_encode(bytes);
            if upper {
                s = s.to_uppercase();
            }
            s
        }
        Encoding::Base64 => {
            let mut s = B64.encode(bytes);
            if upper {
                s = s.to_uppercase();
            }
            s
        }
    }
}

pub fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':')
        .collect();
    if cleaned.len() % 2 != 0 {
        return Err(t("Tools.Enc.ErrHexLength"));
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    let bytes = cleaned.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hi = hex_val(bytes[i]).ok_or_else(|| t("Tools.Enc.ErrHex"))?;
        let lo = hex_val(bytes[i + 1]).ok_or_else(|| t("Tools.Enc.ErrHex"))?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Ok(out)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

enum AnyCipher {
    Sm4(Sm4),
    Aes128(Aes128),
    Aes192(Aes192),
    Aes256(Aes256),
}

impl AnyCipher {
    fn new(algo: Algo, key: &[u8]) -> Result<Self, String> {
        match algo {
            Algo::Sm4 => {
                if key.len() != 16 {
                    return Err(tf(
                        "Tools.Enc.ErrKeyLengthSm4",
                        &[&key.len().to_string()],
                    ));
                }
                Ok(Self::Sm4(
                    Sm4::new_from_slice(key).map_err(|_| t("Tools.Enc.ErrKeyInvalid"))?,
                ))
            }
            Algo::Aes => match key.len() {
                16 => Ok(Self::Aes128(
                    Aes128::new_from_slice(key).map_err(|_| t("Tools.Enc.ErrKeyInvalid"))?,
                )),
                24 => Ok(Self::Aes192(
                    Aes192::new_from_slice(key).map_err(|_| t("Tools.Enc.ErrKeyInvalid"))?,
                )),
                32 => Ok(Self::Aes256(
                    Aes256::new_from_slice(key).map_err(|_| t("Tools.Enc.ErrKeyInvalid"))?,
                )),
                n => Err(tf(
                    "Tools.Enc.ErrKeyLengthAes",
                    &[&n.to_string()],
                )),
            },
        }
    }

    fn encrypt_block(&self, block: &mut [u8; BLOCK_SIZE]) {
        match self {
            Self::Sm4(c) => {
                let mut b = cipher::Block::<Sm4>::default();
                b.copy_from_slice(block);
                c.encrypt_block(&mut b);
                block.copy_from_slice(&b);
            }
            Self::Aes128(c) => {
                let mut b = cipher::Block::<Aes128>::default();
                b.copy_from_slice(block);
                c.encrypt_block(&mut b);
                block.copy_from_slice(&b);
            }
            Self::Aes192(c) => {
                let mut b = cipher::Block::<Aes192>::default();
                b.copy_from_slice(block);
                c.encrypt_block(&mut b);
                block.copy_from_slice(&b);
            }
            Self::Aes256(c) => {
                let mut b = cipher::Block::<Aes256>::default();
                b.copy_from_slice(block);
                c.encrypt_block(&mut b);
                block.copy_from_slice(&b);
            }
        }
    }

    fn decrypt_block(&self, block: &mut [u8; BLOCK_SIZE]) {
        match self {
            Self::Sm4(c) => {
                let mut b = cipher::Block::<Sm4>::default();
                b.copy_from_slice(block);
                c.decrypt_block(&mut b);
                block.copy_from_slice(&b);
            }
            Self::Aes128(c) => {
                let mut b = cipher::Block::<Aes128>::default();
                b.copy_from_slice(block);
                c.decrypt_block(&mut b);
                block.copy_from_slice(&b);
            }
            Self::Aes192(c) => {
                let mut b = cipher::Block::<Aes192>::default();
                b.copy_from_slice(block);
                c.decrypt_block(&mut b);
                block.copy_from_slice(&b);
            }
            Self::Aes256(c) => {
                let mut b = cipher::Block::<Aes256>::default();
                b.copy_from_slice(block);
                c.decrypt_block(&mut b);
                block.copy_from_slice(&b);
            }
        }
    }
}

fn validate_iv(mode: CipherMode, iv: &[u8]) -> Result<(), String> {
    if mode == CipherMode::Gcm {
        // GCM 允许任意长度 IV；空 IV 由调用方替换为 12 字节全零。
        Ok(())
    } else if iv.len() != BLOCK_SIZE {
        return Err(t("Tools.Enc.ErrIvLength"));
    } else {
        Ok(())
    }
}

/// 增加填充（仅 CBC/ECB 使用）。
pub fn pad(data: &[u8], padding: Padding) -> Result<Vec<u8>, String> {
    let pad_len = BLOCK_SIZE - (data.len() % BLOCK_SIZE);
    let mut out = data.to_vec();
    match padding {
        Padding::None => {
            if data.len() % BLOCK_SIZE != 0 {
                return Err(t("Tools.Enc.ErrNoPaddingSize"));
            }
            return Ok(out);
        }
        Padding::Pkcs5 | Padding::Pkcs7 => {
            out.extend(std::iter::repeat_n(pad_len as u8, pad_len));
        }
        Padding::Zeros => {
            out.extend(std::iter::repeat_n(0u8, pad_len));
        }
        Padding::Iso10126 => {
            if pad_len > 1 {
                let mut rnd = vec![0u8; pad_len - 1];
                rand::thread_rng().fill_bytes(&mut rnd);
                out.extend_from_slice(&rnd);
            }
            out.push(pad_len as u8);
        }
        Padding::AnsiX923 => {
            out.extend(std::iter::repeat_n(0u8, pad_len - 1));
            out.push(pad_len as u8);
        }
        Padding::Iso7816 => {
            out.push(0x80);
            out.extend(std::iter::repeat_n(0u8, pad_len - 1));
        }
    }
    Ok(out)
}

/// 去除填充。
pub fn unpad(data: &[u8], padding: Padding) -> Result<Vec<u8>, String> {
    if data.is_empty() || data.len() % BLOCK_SIZE != 0 {
        return Err(t("Tools.Enc.ErrCipherLength"));
    }
    match padding {
        Padding::None => Ok(data.to_vec()),
        Padding::Pkcs5 | Padding::Pkcs7 => {
            let n = *data.last().unwrap() as usize;
            if n == 0 || n > BLOCK_SIZE || n > data.len() {
                return Err(t("Tools.Enc.ErrPadding"));
            }
            if !data[data.len() - n..].iter().all(|&b| b as usize == n) {
                return Err(t("Tools.Enc.ErrPadding"));
            }
            Ok(data[..data.len() - n].to_vec())
        }
        Padding::Zeros => {
            let mut end = data.len();
            while end > 0 && data[end - 1] == 0 {
                end -= 1;
            }
            Ok(data[..end].to_vec())
        }
        Padding::Iso10126 | Padding::AnsiX923 => {
            let n = *data.last().unwrap() as usize;
            if n == 0 || n > BLOCK_SIZE || n > data.len() {
                return Err(t("Tools.Enc.ErrPadding"));
            }
            Ok(data[..data.len() - n].to_vec())
        }
        Padding::Iso7816 => {
            let mut i = data.len();
            while i > 0 && data[i - 1] == 0 {
                i -= 1;
            }
            if i == 0 || data[i - 1] != 0x80 {
                return Err(t("Tools.Enc.ErrPadding"));
            }
            Ok(data[..i - 1].to_vec())
        }
    }
}

fn xor_block(dst: &mut [u8; BLOCK_SIZE], src: &[u8; BLOCK_SIZE]) {
    for i in 0..BLOCK_SIZE {
        dst[i] ^= src[i];
    }
}

fn ecb_encrypt(cipher: &AnyCipher, data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    for chunk in out.chunks_exact_mut(BLOCK_SIZE) {
        let mut block = [0u8; BLOCK_SIZE];
        block.copy_from_slice(chunk);
        cipher.encrypt_block(&mut block);
        chunk.copy_from_slice(&block);
    }
    out
}

fn ecb_decrypt(cipher: &AnyCipher, data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    for chunk in out.chunks_exact_mut(BLOCK_SIZE) {
        let mut block = [0u8; BLOCK_SIZE];
        block.copy_from_slice(chunk);
        cipher.decrypt_block(&mut block);
        chunk.copy_from_slice(&block);
    }
    out
}

fn cbc_encrypt(cipher: &AnyCipher, data: &[u8], iv: &[u8]) -> Vec<u8> {
    let mut prev = [0u8; BLOCK_SIZE];
    prev.copy_from_slice(iv);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact(BLOCK_SIZE) {
        let mut block = [0u8; BLOCK_SIZE];
        block.copy_from_slice(chunk);
        xor_block(&mut block, &prev);
        cipher.encrypt_block(&mut block);
        out.extend_from_slice(&block);
        prev = block;
    }
    out
}

fn cbc_decrypt(cipher: &AnyCipher, data: &[u8], iv: &[u8]) -> Vec<u8> {
    let mut prev = [0u8; BLOCK_SIZE];
    prev.copy_from_slice(iv);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact(BLOCK_SIZE) {
        let mut block = [0u8; BLOCK_SIZE];
        block.copy_from_slice(chunk);
        let mut plain = block;
        cipher.decrypt_block(&mut plain);
        xor_block(&mut plain, &prev);
        out.extend_from_slice(&plain);
        prev = block;
    }
    out
}

fn cfb_encrypt(cipher: &AnyCipher, data: &[u8], iv: &[u8]) -> Vec<u8> {
    // BouncyCastle CfbBlockCipher(engine, 16) 实际为 16 位（2 字节）反馈段。
    let mut shift = [0u8; BLOCK_SIZE];
    shift.copy_from_slice(iv);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(2) {
        let mut keystream = shift;
        cipher.encrypt_block(&mut keystream);
        let mut cipher_chunk = vec![0u8; chunk.len()];
        for (i, &b) in chunk.iter().enumerate() {
            cipher_chunk[i] = b ^ keystream[i];
        }
        out.extend_from_slice(&cipher_chunk);
        // 左移 2 字节并在尾部补上密文段
        let mut next = [0u8; BLOCK_SIZE];
        next[..BLOCK_SIZE - 2].copy_from_slice(&shift[2..]);
        for i in 0..chunk.len() {
            next[BLOCK_SIZE - 2 + i] = cipher_chunk[i];
        }
        shift = next;
    }
    out
}

fn cfb_decrypt(cipher: &AnyCipher, data: &[u8], iv: &[u8]) -> Vec<u8> {
    let mut shift = [0u8; BLOCK_SIZE];
    shift.copy_from_slice(iv);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(2) {
        let mut keystream = shift;
        cipher.encrypt_block(&mut keystream);
        let mut plain = vec![0u8; chunk.len()];
        for (i, &b) in chunk.iter().enumerate() {
            plain[i] = b ^ keystream[i];
        }
        out.extend_from_slice(&plain);
        let mut next = [0u8; BLOCK_SIZE];
        next[..BLOCK_SIZE - 2].copy_from_slice(&shift[2..]);
        for i in 0..chunk.len() {
            next[BLOCK_SIZE - 2 + i] = chunk[i];
        }
        shift = next;
    }
    out
}

fn ofb_stream(cipher: &AnyCipher, data: &[u8], iv: &[u8]) -> Vec<u8> {
    // BouncyCastle OfbBlockCipher(engine, 16) 实际为 16 位（2 字节）输出块。
    let mut state = [0u8; BLOCK_SIZE];
    state.copy_from_slice(iv);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(2) {
        cipher.encrypt_block(&mut state);
        for (i, &b) in chunk.iter().enumerate() {
            out.push(b ^ state[i]);
        }
    }
    out
}

fn ctr_stream(cipher: &AnyCipher, data: &[u8], iv: &[u8], gcm_inc32: bool) -> Vec<u8> {
    let mut counter = [0u8; BLOCK_SIZE];
    counter.copy_from_slice(iv);
    let mut out = Vec::with_capacity(data.len());
    let mut pos = 0usize;
    let mut keystream = [0u8; BLOCK_SIZE];
    for &b in data {
        if pos == 0 {
            keystream = counter;
            cipher.encrypt_block(&mut keystream);
            if gcm_inc32 {
                let v = u32::from_be_bytes([
                    counter[12],
                    counter[13],
                    counter[14],
                    counter[15],
                ])
                .wrapping_add(1);
                counter[12..16].copy_from_slice(&v.to_be_bytes());
            } else {
                let v = u128::from_be_bytes(counter).wrapping_add(1);
                counter = v.to_be_bytes();
            }
        }
        out.push(b ^ keystream[pos]);
        pos = (pos + 1) % BLOCK_SIZE;
    }
    out
}

fn ghash_block(h: &[u8; BLOCK_SIZE], data: &[u8]) -> [u8; BLOCK_SIZE] {
    let mut hash = GHash::new(&(*h).into());
    for chunk in data.chunks(BLOCK_SIZE) {
        if chunk.len() == BLOCK_SIZE {
            let mut block = [0u8; BLOCK_SIZE];
            block.copy_from_slice(chunk);
            hash.update(&[block.into()]);
        }
    }
    let result = hash.finalize();
    let mut out = [0u8; BLOCK_SIZE];
    out.copy_from_slice(result.as_slice());
    out
}

fn ghash_padded(h: &[u8; BLOCK_SIZE], data: &[u8]) -> [u8; BLOCK_SIZE] {
    let mut padded = data.to_vec();
    while padded.len() % BLOCK_SIZE != 0 {
        padded.push(0);
    }
    ghash_block(h, &padded)
}

fn gcm_j0(cipher: &AnyCipher, h: &[u8; BLOCK_SIZE], iv: &[u8]) -> [u8; BLOCK_SIZE] {
    if iv.len() == 12 {
        let mut j0 = [0u8; BLOCK_SIZE];
        j0[..12].copy_from_slice(iv);
        j0[15] = 1;
        return j0;
    }
    let mut input = iv.to_vec();
    while input.len() % BLOCK_SIZE != 0 {
        input.push(0);
    }
    input.extend_from_slice(&[0u8; 8]);
    input.extend_from_slice(&((iv.len() as u64) * 8).to_be_bytes());
    let mut j0 = ghash_block(h, &input);
    // 理论上 j0 = GHASH(...); 确保 cipher 参数被使用
    let _ = cipher;
    j0
}

fn gcm_tag(
    cipher: &AnyCipher,
    h: &[u8; BLOCK_SIZE],
    j0: &[u8; BLOCK_SIZE],
    ciphertext: &[u8],
) -> [u8; BLOCK_SIZE] {
    let mut auth = ciphertext.to_vec();
    while auth.len() % BLOCK_SIZE != 0 {
        auth.push(0);
    }
    auth.extend_from_slice(&[0u8; 8]);
    auth.extend_from_slice(&((ciphertext.len() as u64) * 8).to_be_bytes());
    let s = ghash_block(h, &auth);
    let mut e = *j0;
    cipher.encrypt_block(&mut e);
    let mut tag = [0u8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        tag[i] = s[i] ^ e[i];
    }
    tag
}

fn gcm_encrypt(cipher: &AnyCipher, data: &[u8], iv: &[u8]) -> Vec<u8> {
    let mut zero = [0u8; BLOCK_SIZE];
    cipher.encrypt_block(&mut zero);
    let h = zero;
    let j0 = gcm_j0(cipher, &h, iv);
    let mut counter = j0;
    let v = u32::from_be_bytes([counter[12], counter[13], counter[14], counter[15]])
        .wrapping_add(1);
    counter[12..16].copy_from_slice(&v.to_be_bytes());
    let ciphertext = ctr_stream(cipher, data, &counter, true);
    let tag = gcm_tag(cipher, &h, &j0, &ciphertext);
    let mut out = ciphertext;
    out.extend_from_slice(&tag);
    out
}

fn gcm_decrypt(cipher: &AnyCipher, data: &[u8], iv: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < BLOCK_SIZE {
        return Err(t("Tools.Enc.ErrGcmShort"));
    }
    let (ciphertext, tag) = data.split_at(data.len() - BLOCK_SIZE);
    let mut zero = [0u8; BLOCK_SIZE];
    cipher.encrypt_block(&mut zero);
    let h = zero;
    let j0 = gcm_j0(cipher, &h, iv);
    let expected = gcm_tag(cipher, &h, &j0, ciphertext);
    let mut diff = 0u8;
    for i in 0..BLOCK_SIZE {
        diff |= expected[i] ^ tag[i];
    }
    if diff != 0 {
        return Err(t("Tools.Enc.ErrGcmTag"));
    }
    let mut counter = j0;
    let v = u32::from_be_bytes([counter[12], counter[13], counter[14], counter[15]])
        .wrapping_add(1);
    counter[12..16].copy_from_slice(&v.to_be_bytes());
    Ok(ctr_stream(cipher, ciphertext, &counter, true))
}

/// 按输出格式解码密文（Hex 会忽略空格、冒号与换行）。
fn decode_cipher_text(text: &str, format: OutputEncoding) -> Result<Vec<u8>, String> {
    match format {
        OutputEncoding::Hex => {
            let cleaned: String = text
                .trim()
                .chars()
                .filter(|c| !matches!(c, ' ' | ':' | '\n' | '\r' | '\t'))
                .collect();
            decode_hex(&cleaned).map_err(|_| t("Tools.Enc.ErrCipherFormat"))
        }
        OutputEncoding::Base64 => {
            let cleaned: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            B64.decode(cleaned.as_bytes())
                .map_err(|_| t("Tools.Enc.ErrCipherFormat"))
        }
    }
}

/// 加密 / 解密单段文本。
pub fn transform(req: &CryptoRequest) -> Result<String, String> {
    let key = decode_encoding(req.key_text.trim(), req.key_format)?;
    if key.is_empty() {
        return Err(t("Tools.Enc.ErrKeyEmpty"));
    }
    let cipher = AnyCipher::new(req.algo, &key)?;
    let needs_iv = req.mode != CipherMode::Ecb;
    let mut iv = if needs_iv {
        let iv = decode_encoding(req.iv_text.trim(), req.iv_format)?;
        validate_iv(req.mode, &iv)?;
        iv
    } else {
        Vec::new()
    };
    if req.mode == CipherMode::Gcm && iv.is_empty() {
        iv = vec![0u8; 12];
    }

    if req.encrypt {
        let plain = decode_encoding(&req.input_text, req.text_format)?;
        let encrypted = match req.mode {
            CipherMode::Ecb => {
                let padded = pad(&plain, req.padding)?;
                ecb_encrypt(&cipher, &padded)
            }
            CipherMode::Cbc => {
                let padded = pad(&plain, req.padding)?;
                cbc_encrypt(&cipher, &padded, &iv)
            }
            CipherMode::Cfb => cfb_encrypt(&cipher, &plain, &iv),
            CipherMode::Ofb => ofb_stream(&cipher, &plain, &iv),
            CipherMode::Ctr => ctr_stream(&cipher, &plain, &iv, false),
            CipherMode::Gcm => gcm_encrypt(&cipher, &plain, &iv),
        };
        Ok(encode_encoding(&encrypted, req.output_format, req.upper))
    } else {
        let ciphertext = decode_cipher_text(&req.input_text, req.output_format)?;
        let plain = match req.mode {
            CipherMode::Ecb => {
                let raw = ecb_decrypt(&cipher, &ciphertext);
                unpad(&raw, req.padding)?
            }
            CipherMode::Cbc => {
                let raw = cbc_decrypt(&cipher, &ciphertext, &iv);
                unpad(&raw, req.padding)?
            }
            CipherMode::Cfb => cfb_decrypt(&cipher, &ciphertext, &iv),
            CipherMode::Ofb => ofb_stream(&cipher, &ciphertext, &iv),
            CipherMode::Ctr => ctr_stream(&cipher, &ciphertext, &iv, false),
            CipherMode::Gcm => gcm_decrypt(&cipher, &ciphertext, &iv)?,
        };
        Ok(encode_text_output(&plain, req.text_format, req.upper))
    }
}

/// MD5 输出格式。
pub fn md5_text(input: &str, mode: u32) -> String {
    use md5::Digest as _;
    let mut hasher = md5::Md5::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let hex = hex_encode(&digest);
    match mode {
        1 => hex[8..24].to_uppercase(),
        2 => hex[8..24].to_string(),
        3 => hex.to_uppercase(),
        _ => hex,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> CryptoRequest {
        CryptoRequest {
            algo: Algo::Sm4,
            mode: CipherMode::Ecb,
            padding: Padding::None,
            text_format: Encoding::Hex,
            key_format: Encoding::Hex,
            iv_format: Encoding::Utf8,
            output_format: OutputEncoding::Hex,
            input_text: "0123456789abcdeffedcba9876543210".into(),
            key_text: "0123456789abcdeffedcba9876543210".into(),
            iv_text: String::new(),
            upper: false,
            encrypt: true,
        }
    }

    #[test]
    fn sm4_ecb_known_vector() {
        let out = transform(&req()).unwrap();
        assert_eq!(out, "681edf34d206965e86b3e94f536e4246");
    }

    #[test]
    fn aes_gcm_roundtrip() {
        let mut r = req();
        r.algo = Algo::Aes;
        r.mode = CipherMode::Gcm;
        r.key_text = "00112233445566778899aabbccddeeff".into();
        r.iv_text = "aabbccddeeff001122334455".into();
        r.text_format = Encoding::Utf8;
        r.input_text = "hello daen".into();
        let encrypted = transform(&r).unwrap();
        r.input_text = encrypted;
        r.encrypt = false;
        r.text_format = Encoding::Utf8;
        assert_eq!(transform(&r).unwrap(), "hello daen");
    }

    #[test]
    fn cfb_and_ofb_roundtrip() {
        for mode in [CipherMode::Cfb, CipherMode::Ofb, CipherMode::Ctr] {
            let mut r = req();
            r.mode = mode;
            r.padding = Padding::Pkcs7;
            r.text_format = Encoding::Utf8;
            r.input_text = "daen launcher 123".into();
            r.iv_text = "00112233445566778899aabbccddeeff".into();
            r.iv_format = Encoding::Hex;
            let enc = transform(&r).unwrap();
            r.input_text = enc;
            r.encrypt = false;
            assert_eq!(transform(&r).unwrap(), "daen launcher 123");
        }
    }
}
