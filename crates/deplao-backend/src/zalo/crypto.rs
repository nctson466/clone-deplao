use std::collections::BTreeMap;
use std::io::Read;

use aes::{Aes128, Aes256};
use aes_gcm::AesGcm;
use aes_gcm::aead::{Aead, KeyInit as GcmKeyInit, Payload, consts::U16};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use cbc::{Decryptor, Encryptor};
use cipher::block_padding::Pkcs7;
use cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use flate2::read::ZlibDecoder;
use md5::{Digest, Md5};
use thiserror::Error;
use uuid::Uuid;

pub const DEFAULT_API_TYPE: u32 = 30;
pub const DEFAULT_API_VERSION: u32 = 699;
pub const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0";
const ZCID_FIXED_KEY: &[u8; 32] = b"3FC4F0D2AB50057BCE0D90D9187A22B1";

type Aes128CbcEnc = Encryptor<Aes128>;
type Aes128CbcDec = Decryptor<Aes128>;
type Aes256CbcEnc = Encryptor<Aes256>;
type Aes256CbcDec = Decryptor<Aes256>;

/// Zalo WebSocket sử dụng AES-GCM với Nonce/IV dài 16 byte (`U16`), không phải 12 byte mặc định.
type Aes128Gcm16 = AesGcm<Aes128, U16>;
type Aes256Gcm16 = AesGcm<Aes256, U16>;

#[derive(Debug, Error)]
pub enum ZaloCryptoError {
    #[error("Độ dài khóa AES không hợp lệ: {0} byte (chỉ hỗ trợ 16 hoặc 32 byte)")]
    InvalidKeyLength(usize),
    #[error("Lỗi giải mã Base64: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("Lỗi giải mã khối AES-CBC PKCS#7")]
    CbcUnpad,
    #[error("Lỗi xác thực/giải mã AES-GCM trên frame WebSocket")]
    GcmDecrypt,
    #[error("Gói sự kiện WebSocket quá ngắn ({0} byte)")]
    FrameTooShort(usize),
    #[error("Lỗi giải nén Zlib: {0}")]
    Zlib(#[from] std::io::Error),
    #[error("Chuỗi giải mã không phải UTF-8 hợp lệ: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error("Lỗi phân tích cú pháp JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// Tạo định danh `imei` chuẩn Zalo Web: `<uuid_v4>-<md5_hex(user_agent)>`.
pub fn generate_zalo_imei(user_agent: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(user_agent.as_bytes());
    let digest = hasher.finalize();
    format!("{}-{}", Uuid::new_v4(), to_lower_hex(digest.as_slice()))
}

/// Tính chữ ký `signkey` chuẩn của Zalo Web:
/// `md5_hex("zsecure" + type_str + các giá trị tham số sắp xếp theo thứ tự bảng chữ cái của khóa)`.
pub fn get_sign_key(type_str: &str, sorted_params: &BTreeMap<String, String>) -> String {
    let mut raw = String::from("zsecure");
    raw.push_str(type_str);
    for val in sorted_params.values() {
        raw.push_str(val);
    }
    let mut hasher = Md5::new();
    hasher.update(raw.as_bytes());
    let digest = hasher.finalize();
    to_lower_hex(digest.as_slice())
}

/// Giải mã `%XX` (tương đương `decodeURIComponent` trong JS: giữ nguyên dấu `+` gốc, không biến thành khoảng trắng).
pub fn percent_decode_uri_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn to_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0F) as usize] as char);
    }
    s
}

fn to_upper_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0F) as usize] as char);
    }
    s
}

/// Mã hóa AES-CBC (khóa 16 hoặc 32 byte, `IV = [0u8; 16]`, PKCS#7) trả về byte thô.
pub fn aes_cbc_encrypt_raw(key: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, ZaloCryptoError> {
    let iv = [0u8; 16];
    match key.len() {
        16 => Ok(Aes128CbcEnc::new_from_slices(key, &iv)
            .map_err(|_| ZaloCryptoError::InvalidKeyLength(key.len()))?
            .encrypt_padded_vec::<Pkcs7>(plaintext)),
        32 => Ok(Aes256CbcEnc::new_from_slices(key, &iv)
            .map_err(|_| ZaloCryptoError::InvalidKeyLength(key.len()))?
            .encrypt_padded_vec::<Pkcs7>(plaintext)),
        other => Err(ZaloCryptoError::InvalidKeyLength(other)),
    }
}

/// Giải mã AES-CBC (khóa 16 hoặc 32 byte, `IV = [0u8; 16]`, PKCS#7).
pub fn aes_cbc_decrypt_raw(key: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, ZaloCryptoError> {
    let iv = [0u8; 16];
    match key.len() {
        16 => Aes128CbcDec::new_from_slices(key, &iv)
            .map_err(|_| ZaloCryptoError::InvalidKeyLength(key.len()))?
            .decrypt_padded_vec::<Pkcs7>(ciphertext)
            .map_err(|_| ZaloCryptoError::CbcUnpad),
        32 => Aes256CbcDec::new_from_slices(key, &iv)
            .map_err(|_| ZaloCryptoError::InvalidKeyLength(key.len()))?
            .decrypt_padded_vec::<Pkcs7>(ciphertext)
            .map_err(|_| ZaloCryptoError::CbcUnpad),
        other => Err(ZaloCryptoError::InvalidKeyLength(other)),
    }
}

/// Mã hóa tham số API sau khi đăng nhập bằng khóa `zpw_enk` (chuỗi Base64).
pub fn encode_zalo_aes(secret_key_b64: &str, plaintext: &str) -> Result<String, ZaloCryptoError> {
    let key_bytes = BASE64_STANDARD.decode(secret_key_b64.trim())?;
    let encrypted = aes_cbc_encrypt_raw(&key_bytes, plaintext.as_bytes())?;
    Ok(BASE64_STANDARD.encode(encrypted))
}

/// Giải mã phản hồi API sau khi đăng nhập bằng khóa `zpw_enk` (chuỗi Base64).
pub fn decode_zalo_aes(secret_key_b64: &str, data_str: &str) -> Result<String, ZaloCryptoError> {
    let key_bytes = BASE64_STANDARD.decode(secret_key_b64.trim())?;
    let unescaped = percent_decode_uri_component(data_str.trim());
    let ciphertext = BASE64_STANDARD.decode(unescaped)?;
    let plain_bytes = aes_cbc_decrypt_raw(&key_bytes, &ciphertext)?;
    Ok(String::from_utf8(plain_bytes)?)
}

/// Bộ sinh khóa tạm `zcid` / `zcid_ext` / `enk` dùng riêng cho bước `getLoginInfo` đầu phiên.
#[derive(Debug, Clone)]
pub struct ParamsEncryptor {
    pub zcid: String,
    pub zcid_ext: String,
    pub enc_ver: &'static str,
    pub enk: String,
}

impl ParamsEncryptor {
    pub fn new(api_type: u32, imei: &str, first_launch_ms: u64) -> Result<Self, ZaloCryptoError> {
        let random_uuid = Uuid::new_v4().simple().to_string();
        let zcid_ext = random_uuid[..12].to_string();
        Self::with_ext(api_type, imei, first_launch_ms, zcid_ext)
    }

    pub fn with_ext(
        api_type: u32,
        imei: &str,
        first_launch_ms: u64,
        zcid_ext: String,
    ) -> Result<Self, ZaloCryptoError> {
        let zcid_plain = format!("{api_type},{imei},{first_launch_ms}");
        let zcid_cipher = aes_cbc_encrypt_raw(ZCID_FIXED_KEY, zcid_plain.as_bytes())?;
        let zcid = to_upper_hex(&zcid_cipher);

        let mut md5_hasher = Md5::new();
        md5_hasher.update(zcid_ext.as_bytes());
        let md5_digest = md5_hasher.finalize();
        let md5_upper = to_upper_hex(md5_digest.as_slice());

        let (n_even, _) = split_even_odd_chars(&md5_upper);
        let (z_even, mut z_odd) = split_even_odd_chars(&zcid);
        z_odd.reverse();

        let mut enk = String::with_capacity(32);
        enk.extend(n_even.into_iter().take(8));
        enk.extend(z_even.into_iter().take(12));
        enk.extend(z_odd.into_iter().take(12));

        Ok(Self {
            zcid,
            zcid_ext,
            enc_ver: "v2",
            enk,
        })
    }

    pub fn encrypt_login_params(&self, json_str: &str) -> Result<String, ZaloCryptoError> {
        let cipher = aes_cbc_encrypt_raw(self.enk.as_bytes(), json_str.as_bytes())?;
        Ok(BASE64_STANDARD.encode(cipher))
    }

    pub fn decrypt_login_response(&self, data_str: &str) -> Result<String, ZaloCryptoError> {
        let unescaped = percent_decode_uri_component(data_str.trim());
        let cipher = BASE64_STANDARD.decode(unescaped)?;
        let plain = aes_cbc_decrypt_raw(self.enk.as_bytes(), &cipher)?;
        Ok(String::from_utf8(plain)?)
    }
}

fn split_even_odd_chars(s: &str) -> (Vec<char>, Vec<char>) {
    let mut even = Vec::new();
    let mut odd = Vec::new();
    for (idx, ch) in s.chars().enumerate() {
        if idx % 2 == 0 {
            even.push(ch);
        } else {
            odd.push(ch);
        }
    }
    (even, odd)
}

/// Giải mã payload sự kiện từ WebSocket Zalo (`encrypt = 0 | 1 | 2 | 3`).
pub fn decode_ws_event_payload(
    encrypt_mode: u8,
    data_str: &str,
    cipher_key_b64: Option<&str>,
) -> Result<serde_json::Value, ZaloCryptoError> {
    match encrypt_mode {
        0 => Ok(serde_json::from_str(data_str)?),
        1 => {
            let compressed = BASE64_STANDARD.decode(data_str.trim())?;
            let json_text = zlib_decompress_to_string(&compressed)?;
            Ok(serde_json::from_str(&json_text)?)
        }
        2 | 3 => {
            let key_b64 = cipher_key_b64.ok_or(ZaloCryptoError::InvalidKeyLength(0))?;
            let key_bytes = BASE64_STANDARD.decode(key_b64.trim())?;

            let unescaped = percent_decode_uri_component(data_str.trim());
            let raw = BASE64_STANDARD.decode(unescaped)?;
            if raw.len() < 48 {
                return Err(ZaloCryptoError::FrameTooShort(raw.len()));
            }

            let nonce_arr: &[u8; 16] = raw[0..16]
                .try_into()
                .map_err(|_| ZaloCryptoError::FrameTooShort(raw.len()))?;
            let aad = &raw[16..32];
            let ciphertext_and_tag = &raw[32..];

            let payload = Payload {
                msg: ciphertext_and_tag,
                aad,
            };

            let decrypted = match key_bytes.len() {
                16 => {
                    let cipher = Aes128Gcm16::new_from_slice(&key_bytes)
                        .map_err(|_| ZaloCryptoError::InvalidKeyLength(16))?;
                    cipher
                        .decrypt(nonce_arr.into(), payload)
                        .map_err(|_| ZaloCryptoError::GcmDecrypt)?
                }
                32 => {
                    let cipher = Aes256Gcm16::new_from_slice(&key_bytes)
                        .map_err(|_| ZaloCryptoError::InvalidKeyLength(32))?;
                    cipher
                        .decrypt(nonce_arr.into(), payload)
                        .map_err(|_| ZaloCryptoError::GcmDecrypt)?
                }
                other => return Err(ZaloCryptoError::InvalidKeyLength(other)),
            };

            let json_text = if encrypt_mode == 2 {
                zlib_decompress_to_string(&decrypted)?
            } else {
                String::from_utf8(decrypted)?
            };

            Ok(serde_json::from_str(&json_text)?)
        }
        _ => Ok(serde_json::from_str(data_str)?),
    }
}

fn zlib_decompress_to_string(compressed: &[u8]) -> Result<String, ZaloCryptoError> {
    let mut decoder = ZlibDecoder::new(compressed);
    let mut out = String::new();
    decoder.read_to_string(&mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::io::Write;

    #[test]
    fn params_encryptor_generates_32_byte_enk_and_roundtrips() {
        let imei = generate_zalo_imei(DEFAULT_USER_AGENT);
        let enc = ParamsEncryptor::new(DEFAULT_API_TYPE, &imei, 1_764_830_000_000).unwrap();
        assert_eq!(enc.enk.len(), 32);

        let sample = r#"{"computer_name":"Web","language":"vi"}"#;
        let encrypted = enc.encrypt_login_params(sample).unwrap();
        let decrypted = enc.decrypt_login_response(&encrypted).unwrap();
        assert_eq!(decrypted, sample);
    }

    #[test]
    fn post_login_aes_roundtrips_with_percent_encoded_base64() {
        let key_b64 = BASE64_STANDARD.encode([0x42u8; 32]);
        let plain = r#"{"toid":"12345","message":"Xin chào tiếng Việt ệ ử ẫ"}"#;
        let cipher_b64 = encode_zalo_aes(&key_b64, plain).unwrap();
        let url_encoded = cipher_b64.replace('+', "%2B").replace('=', "%3D");
        let decoded = decode_zalo_aes(&key_b64, &url_encoded).unwrap();
        assert_eq!(decoded, plain);
    }

    #[test]
    fn ws_aes_gcm_16_byte_nonce_and_zlib_roundtrip() {
        let raw_key = [0x11u8; 32];
        let key_b64 = BASE64_STANDARD.encode(raw_key);
        let nonce = [0x22u8; 16];
        let aad = [0x33u8; 16];
        let event_json = r#"{"data":{"msgs":[{"msgId":"99","content":"Chào từ WebSocket!"}]}}"#;

        let mut z_enc = ZlibEncoder::new(Vec::new(), Compression::default());
        z_enc.write_all(event_json.as_bytes()).unwrap();
        let compressed = z_enc.finish().unwrap();

        let cipher = Aes256Gcm16::new_from_slice(&raw_key).unwrap();
        let ct = cipher
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: &compressed,
                    aad: &aad,
                },
            )
            .unwrap();

        let mut packet = Vec::new();
        packet.extend_from_slice(&nonce);
        packet.extend_from_slice(&aad);
        packet.extend_from_slice(&ct);

        let b64_packet = BASE64_STANDARD.encode(packet);
        let val = decode_ws_event_payload(2, &b64_packet, Some(&key_b64)).unwrap();
        assert_eq!(val["data"]["msgs"][0]["content"], "Chào từ WebSocket!");
    }
}
