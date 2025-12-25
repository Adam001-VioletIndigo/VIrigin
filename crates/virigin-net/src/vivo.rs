//! vivo's update server: which system is the newest for the one installed,
//! and where its full package is.
//!
//! The stock updater does not ask in the clear. It puts its question in a
//! small packet and seals it with a key only vivo's own security library
//! holds, then posts the packet as `jvq_param`; the answer comes back sealed
//! the same way. This module carries what is known of that exchange without
//! the sealing itself: the addresses, the question, the packet around a
//! sealed question, and the reading of an opened answer. Whoever holds a
//! way to seal and open bytes hands them in.
//!
//! The packet, as the stock updater builds it (`buildProtocolPackage` in
//! `com.bbk.updater`, read from a decompiled copy of the updater's own
//! client):
//!
//! ```text
//!   short  len(MAGIC) + 16        // 0x2c for the word below, which is 28 long
//!   long   CRC-32 of the head     // big endian, as DataOutputStream writes
//!   short  1                      // VERSION
//!   byte   len(MAGIC)
//!   bytes  MAGIC
//!   short  2                      // KIND
//!   byte   5                      // CIPHER
//!   bytes  the sealed question
//! ```
//!
//! Everything but the sealed question is fixed for a question of this kind,
//! so it is built here and checked by a test against the lengths the stock
//! client writes.

use anyhow::{Context, Result};
use base64::Engine;
use serde::Deserialize;

/// Where the Chinese systems are asked, and where those sold elsewhere are.
const HOST: &str = "sysupgrade.vivo.com.cn";
const HOST_GLOBAL: &str = "asia-sysupgrade-api.vivoglobal.com";

/// The path every question is posted under.
const API: &str = "/api";

/// Where a full package is downloaded from, with the package's own name
/// after it.
const FILES: &str = "https://sysupdxdl.vivo.com.cn/upgrade/oem/files/";

/// The word the packet carries, which names the program the sealing is done
/// for: the stock updater, `com.bbk.updater`.
const MAGIC: &str = "jnisgmain_v2@com.bbk.updater";

/// The packet's own version and kind, and how the question inside is
/// sealed.
const VERSION: u16 = 1;
const KIND: u16 = 2;
const CIPHER: u8 = 5;

/// The form field the sealed packet goes in.
const FIELD: &str = "jvq_param";

/// Which server a phone asks: the one for the systems sold in China, or the
/// one for those sold elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Domain {
    Cn,
    Global,
}

impl Domain {
    fn host(self) -> &'static str {
        match self {
            Domain::Cn => HOST,
            Domain::Global => HOST_GLOBAL,
        }
    }

    /// Where a question of this kind is posted.
    pub fn query(self) -> String {
        format!("https://{}{}/beta/query", self.host(), API)
    }
}

/// The installed system, as the server is told of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// ro.product.model: the phone, such as PD2141.
    pub model: String,
    /// ro.build.version.incremental or the name the system gives itself,
    /// such as PD2141_A_9.10.2.
    pub rom_version: String,
    /// The software version the phone was sold with.
    pub sw_version: String,
    /// The hardware version the phone was built as.
    pub hw_version: String,
    /// The phone's IMEI. The stock updater sends a made-up one when it
    /// cannot read the real one, and the server answers all the same.
    pub imei: String,
    /// Which batch of the build the phone came from.
    pub snp: String,
    /// Which version of vivo's own package the phone holds.
    pub vgc: String,
}

impl Installed {
    /// The question, as the stock updater puts it: the same names in the
    /// same order, since the server checks the string it is given rather
    /// than reading it as a form.
    pub fn question(&self) -> String {
        format!(
            "model={}&cy=CN&cu=CN-ZH&dType=N&vgcCu={}&imei={}&snp={}&romVer={}",
            self.model, self.vgc, self.imei, self.snp, self.rom_version
        )
    }
}

/// The packet around `sealed`, the question already sealed.
pub fn package(sealed: &[u8]) -> Vec<u8> {
    let mut head = Vec::with_capacity(2 + 1 + MAGIC.len() + 2 + 1);
    head.extend_from_slice(&VERSION.to_be_bytes());
    head.push(MAGIC.len() as u8);
    head.extend_from_slice(MAGIC.as_bytes());
    head.extend_from_slice(&KIND.to_be_bytes());
    head.push(CIPHER);

    let mut packet = Vec::with_capacity(2 + 8 + head.len() + sealed.len());
    packet.extend_from_slice(&((MAGIC.len() + 16) as u16).to_be_bytes());
    packet.extend_from_slice(&(crc32(&head) as u64).to_be_bytes());
    packet.extend_from_slice(&head);
    packet.extend_from_slice(sealed);
    packet
}

/// What goes in the form: the packet, in the alphabet a form can carry and
/// with no padding, since the server reads it back as it is written.
pub fn param(sealed: &[u8]) -> String {
    let mut field = String::from(FIELD);
    field.push('=');
    field.push_str(&base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(package(sealed)));
    field
}

/// CRC-32 as `java.util.zip.CRC32` makes it.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = match crc & 1 {
                1 => (crc >> 1) ^ 0xEDB8_8320,
                _ => crc >> 1,
            };
        }
    }
    !crc
}

/// The newest system, and where its full package is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The system's version, such as PD2141_A_9.10.4.
    pub version: String,
    /// The package's own name, such as PD2141_A_9.10.4-update.zip.
    pub name: String,
    /// Where it is downloaded from.
    pub url: String,
    /// Its MD5, in hex, as the server gives it.
    pub md5: String,
    /// How many bytes it is, where the server says.
    pub size: Option<u64>,
    /// The security patch it brings, where it says.
    pub patch: Option<String>,
}

/// What the answer holds, as far as it is read here. The names are the ones
/// the stock client reads; more than one name is used for the same thing
/// across server versions, so each is tried in turn.
#[derive(Debug, Deserialize)]
struct Answer {
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    pk_name: Option<String>,
    #[serde(default)]
    pk_md5: Option<String>,
    #[serde(default)]
    md5: Option<String>,
    #[serde(default)]
    pk_len: Option<String>,
    #[serde(default)]
    security_patch: Option<String>,
}

/// The answer, opened, read: the newest system, or none where the server
/// says the installed one is the newest.
pub fn release(answer: &str) -> Result<Option<Release>> {
    let text = answer.trim();
    if text.is_empty() || text == "null" {
        return Ok(None);
    }
    let value: serde_json::Value = serde_json::from_str(text).context("the update server's answer is not JSON")?;
    // A package is offered under one of these; an answer that has neither
    // holds no system to install.
    let Some(body) = pick(&value, &["LatestRom", "latestRom", "rom"]) else {
        return Ok(None);
    };
    let answer: Answer = serde_json::from_value(body.clone()).context("the update server's answer holds no package")?;
    let (Some(version), Some(name)) = (answer.version, answer.pk_name) else {
        return Ok(None);
    };
    let md5 = answer.pk_md5.or(answer.md5).unwrap_or_default().to_lowercase();
    Ok(Some(Release {
        version,
        url: format!("{FILES}{name}"),
        name,
        md5,
        size: answer.pk_len.and_then(|len| len.trim().parse().ok()),
        patch: answer.security_patch,
    }))
}

/// The first of `names` the answer holds as an object.
fn pick<'a>(value: &'a serde_json::Value, names: &[&str]) -> Option<&'a serde_json::Value> {
    names.iter().find_map(|name| value.get(*name)).filter(|v| v.is_object())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed() -> Installed {
        Installed {
            model: "PD2141".into(),
            rom_version: "PD2141_A_9.10.2".into(),
            sw_version: "1.0".into(),
            hw_version: "1.0".into(),
            imei: "860000000000000".into(),
            snp: "0".into(),
            vgc: "0".into(),
        }
    }

    #[test]
    fn the_question_names_what_the_server_expects_in_the_order_it_reads() {
        assert_eq!(
            installed().question(),
            "model=PD2141&cy=CN&cu=CN-ZH&dType=N&vgcCu=0&imei=860000000000000&snp=0&romVer=PD2141_A_9.10.2"
        );
    }

    #[test]
    fn the_packet_is_the_one_the_stock_updater_builds() {
        let packet = package(&[0xAA, 0xBB]);
        // short len(MAGIC) + 16, then the CRC as a long, then the head.
        assert_eq!(packet[0..2], ((MAGIC.len() + 16) as u16).to_be_bytes());
        let head = &packet[10..packet.len() - 2];
        assert_eq!(&packet[2..10], &(crc32(head) as u64).to_be_bytes());
        assert_eq!(head[0..2], VERSION.to_be_bytes());
        assert_eq!(head[2] as usize, MAGIC.len());
        assert_eq!(&head[3..3 + MAGIC.len()], MAGIC.as_bytes());
        assert_eq!(head[3 + MAGIC.len()..5 + MAGIC.len()], KIND.to_be_bytes());
        assert_eq!(head[5 + MAGIC.len()], CIPHER);
        assert_eq!(&packet[packet.len() - 2..], &[0xAA, 0xBB]);
    }

    #[test]
    fn crc32_is_the_one_java_makes() {
        // The check value every CRC-32 implementation is held to.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn the_form_carries_the_packet_without_padding() {
        let field = param(&[1, 2, 3]);
        let (name, value) = field.split_once('=').expect("the field names itself");
        assert_eq!(name, FIELD);
        assert!(!value.contains('='), "no padding, as the server reads it back");
        assert_eq!(
            base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(value).expect("it is base64"),
            package(&[1, 2, 3])
        );
    }

    #[test]
    fn an_answer_names_the_package_and_where_it_is() {
        let answer = r#"{"LatestRom":{"version":"PD2141_A_9.10.4","pkName":"PD2141_A_9.10.4-update.zip","pkMd5":"E3D01BE14A3CF95D8E1171A1A2A28EB9","pkLen":"5368709120","security_patch":"2026-11-01"}}"#;
        let release = release(answer).expect("it is an answer").expect("it offers a system");
        assert_eq!(release.version, "PD2141_A_9.10.4");
        assert_eq!(release.name, "PD2141_A_9.10.4-update.zip");
        assert_eq!(release.url, format!("{FILES}PD2141_A_9.10.4-update.zip"));
        assert_eq!(release.md5, "e3d01be14a3cf95d8e1171a1a2a28eb9");
        assert_eq!(release.size, Some(5_368_709_120));
        assert_eq!(release.patch.as_deref(), Some("2026-11-01"));
    }

    #[test]
    fn an_answer_with_no_package_is_no_new_system() {
        assert_eq!(release(r#"{"LatestRom":null}"#).expect("it is an answer"), None);
        assert_eq!(release("{}").expect("it is an answer"), None);
        assert_eq!(release("").expect("an empty answer is no answer"), None);
    }

    #[test]
    fn a_question_goes_to_the_server_that_knows_the_phone() {
        assert_eq!(Domain::Cn.query(), "https://sysupgrade.vivo.com.cn/api/beta/query");
        assert_eq!(Domain::Global.query(), "https://asia-sysupgrade-api.vivoglobal.com/api/beta/query");
    }
}
