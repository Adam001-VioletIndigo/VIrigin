use std::env;
use std::io::{BufRead, BufReader, Cursor, Read};

fn u32at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Byte for byte the walk skyward-install/src/image.rs:119 does.
fn find_holds(packed: impl Read, wanted: &[&str]) -> anyhow::Result<bool> {
    let mut packed = BufReader::new(packed);
    let start = packed.fill_buf()?;
    let mut rest: Box<dyn Read + '_> = if start.starts_with(&[0x02, 0x21, 0x4c, 0x18]) || start.starts_with(&[0x04, 0x22, 0x4d, 0x18]) {
        Box::new(lz4_flex::frame::FrameDecoder::new(packed))
    } else if start.starts_with(&[0x1f, 0x8b]) {
        Box::new(flate2::bufread::MultiGzDecoder::new(packed))
    } else if start.starts_with(b"070701") {
        Box::new(packed)
    } else {
        anyhow::bail!("unknown packing");
    };
    loop {
        let mut entry = cpio::NewcReader::new(rest)?;
        if entry.entry().is_trailer() {
            return Ok(false);
        }
        if wanted.iter().any(|w| entry.entry().name().trim_start_matches("./") == *w) {
            return Ok(true);
        }
        rest = entry.finish()?;
    }
}

fn main() -> anyhow::Result<()> {
    let path = env::args().nth(1).expect("usage: <image>");
    let src = std::fs::read(&path)?;
    let kernel = u32at(&src, 8) as usize;
    let rsize = u32at(&src, 12) as usize;
    let hsize = u32at(&src, 0x14) as usize;
    let mut pos = hsize.div_ceil(4096) * 4096;
    pos += kernel.div_ceil(4096) * 4096;
    let frame = &src[pos..pos + rsize];
    println!("frame {} magic {:02x?}", frame.len(), &frame[..4]);
    let mut off = 4usize;
    let mut decoded: Vec<u8> = Vec::new();
    let mut table = Vec::new();
    while off < frame.len() {
        let n = u32at(frame, off) as usize;
        off += 4;
        let end = (off + n).min(frame.len());
        let mut out = vec![0u8; 8 << 20];
        match lz4_flex::block::decompress_into(&frame[off..end], &mut out) {
            Ok(m) => decoded.extend_from_slice(&out[..m]),
            Err(e) => {
                println!("block at {off} len {n} fails: {e:?}");
                return Ok(());
            }
        }
        table.push(n);
        off = end;
    }
    println!("decoded {} table {:?}", decoded.len(), table);
    println!("first header {}", String::from_utf8_lossy(&decoded[..182]));
    println!("next four words {:?}", (0..4).map(|i| u32at(&decoded, 6 + i * 8)).collect::<Vec<_>>());
    println!("entry0 name {:?}", std::str::from_utf8(&decoded[116..182]));
    println!("holds recovery = {:?}", find_holds(Cursor::new(frame), &["system/bin/recovery"]));
    println!("holds skyward = {:?}", find_holds(Cursor::new(frame), &["system/etc/init/skyward-mtp.rc"]));
    Ok(())
}
