// SPDX-License-Identifier: GPL-3.0-or-later
//! tools/pack.py, second half (R8b): the CLI, report, verify, AXI permutation, check words and MCU image.
//! The model is in `pack_model.rs`. Output (stdout text, files) is byte-identical to the Python;
//! an uncaught Python exception ends as its message on stderr and exit status 1 (the Err path).

use crate::bitgen::database;
use crate::ojson::{self, Value};
use crate::pack_model::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MCU_PREAMBLE_ZEROS: usize = 1280;
const MCU_SYNC_WORD: u32 = 2854420241;
const MCU_FIXED_HEADER: [u8; 36] = [0, 0, 0, 0, 34, 34, 34, 34, 34, 34, 34, 34, 34, 34, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

pub struct Args {
    pub sdc: PathBuf,
    pub output: PathBuf,
    pub template: Option<PathBuf>,
    pub db: Option<PathBuf>,
    pub route_template: Option<PathBuf>,
    pub verify: Option<PathBuf>,
    pub mcu: Option<PathBuf>,
    pub axi_log: Option<PathBuf>,
    pub verbose: bool,
}

/// str(Path(s)): drops empty and "." components and trailing slashes ('.' for nothing left)
fn path_str(p: &Path) -> String {
    let s = p.to_string_lossy();
    let parts: Vec<&str> = s.split('/').filter(|c| !c.is_empty() && *c != ".").collect();
    let joined = parts.join("/");
    if s.starts_with("//") && !s.starts_with("///") {
        // POSIX keeps exactly two leading slashes
        return format!("//{joined}");
    }
    if s.starts_with('/') {
        format!("/{joined}")
    } else if joined.is_empty() {
        ".".into()
    } else {
        joined
    }
}

fn words_le(data: &[u8]) -> Result<Vec<u32>, String> {
    if data.len() % 4 != 0 {
        return Err(format!("struct.error: unpack requires a buffer of {} bytes", data.len() / 4 * 4));
    }
    Ok(data.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect())
}
fn read(p: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}
fn write(p: &Path, d: &[u8]) -> Result<(), String> {
    std::fs::write(p, d).map_err(|e| format!("{}: {e}", p.display()))
}

// ---- verify ----
pub struct Mismatch {
    pub word_idx: usize,
    pub x: i64,
    pub y: i64,
    pub pos: i64,
    pub packed: u32,
    pub reference: u32,
    pub diff_bits: Vec<u32>,
}
pub fn verify_bitstream(packed: &[u32], reference_path: &Path) -> Result<(usize, usize, Vec<Mismatch>), String> {
    let ref_words = words_le(&read(reference_path)?)?;
    let (mut n_match, mut n_mismatch, mut mismatches) = (0, 0, Vec::new());
    for i in 0..packed.len().min(ref_words.len()) {
        if packed[i] == ref_words[i] {
            n_match += 1;
        } else {
            n_mismatch += 1;
            let (x, y, pos) = word_to_xyp(i as i64);
            let diff = packed[i] ^ ref_words[i];
            mismatches.push(Mismatch { word_idx: i, x, y, pos, packed: packed[i], reference: ref_words[i], diff_bits: (0..32).filter(|b| diff >> b & 1 != 0).collect() });
        }
    }
    Ok((n_match, n_mismatch, mismatches))
}

// ---- AXI order, check words, MCU image ----
pub fn load_axi_perm() -> Result<Vec<i32>, String> {
    let path = database::db_dir().join("axi_perm.bin");
    if !path.exists() {
        return Err(format!("FileNotFoundError: AXI permutation table not found: {}\nRun tools/rebuild_perm.py to generate it.", path.display()));
    }
    let data = read(&path)?;
    if data.get(..4) != Some(b"AXIP") {
        return Err(format!("ValueError: {}: bad magic", path.display()));
    }
    let n = u32::from_le_bytes(data.get(4..8).ok_or("struct.error: unpack_from requires a buffer of at least 8 bytes")?.try_into().unwrap()) as usize;
    let body = data.get(8..8 + 4 * n).ok_or_else(|| format!("struct.error: unpack_from requires a buffer of at least {} bytes", 8 + 4 * n))?;
    let perm: Vec<i32> = body.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect();
    if n != BITSTREAM_WORDS * 32 || perm.iter().any(|&p| p < 0) {
        return Err(format!("ValueError: {}: not a mapping of all {} bits", path.display(), BITSTREAM_WORDS * 32));
    }
    Ok(perm)
}

pub fn raw_to_axi(raw_words: &[u32]) -> Result<Vec<u32>, String> {
    let perm = load_axi_perm()?;
    let mut raw_bits: Vec<u8> = Vec::with_capacity(raw_words.len() * 32);
    for w in raw_words {
        let w_be = w.swap_bytes();
        for b in (0..32).rev() {
            raw_bits.push((w_be >> b & 1) as u8);
        }
    }
    let mut axi = Vec::with_capacity(BITSTREAM_WORDS);
    for word_idx in 0..BITSTREAM_WORDS {
        let mut w: u32 = 0;
        for bit_idx in 0..32 {
            let p = perm[word_idx * 32 + bit_idx] as usize;
            let bit = *raw_bits.get(p).ok_or("IndexError: list index out of range")?;
            w = w << 1 | bit as u32;
        }
        axi.push(w);
    }
    Ok(axi)
}

pub fn crc16(words: &[u32]) -> u32 {
    let mut r: u32 = 0;
    for w in words {
        for b in 0..32 {
            r ^= w >> b & 1;
            r = if r & 1 != 0 { r >> 1 ^ 55109 } else { r >> 1 };
        }
    }
    r
}

pub fn mcu_header(sdc: &SdcData) -> Result<Vec<u8>, String> {
    let re = regex::Regex::new(r"^HEADER_(\d+)$").unwrap();
    let mut header = MCU_FIXED_HEADER.to_vec();
    for path in &sdc.order {
        let value = sdc.map[path];
        if let Some(m) = re.captures(path) {
            let n = m[1].parse::<i64>().unwrap_or(i64::MAX) - 192;
            if !(0 <= n && n < 8 * header.len() as i64) {
                return Err(format!("ValueError: {path}: not a header bit (192..479)"));
            }
            let (i, s) = ((n / 8) as usize, (n % 8) as u32);
            header[i] = header[i] & !(1u8 << s) | ((value as u8) << s);
        }
    }
    Ok(header)
}

pub fn axi_to_mcu(axi_words: &[u32], header: &[u8]) -> Result<Vec<u8>, String> {
    let hw = words_le(header).map_err(|_| "struct.error: unpack requires a buffer of 36 bytes".to_string())?;
    if hw.len() != 9 {
        return Err("struct.error: unpack requires a buffer of 36 bytes".into());
    }
    let mut blocks: Vec<&[u32]> = vec![&hw];
    blocks.extend(axi_words.chunks(11));
    let mut out = vec![0u8; MCU_PREAMBLE_ZEROS];
    out.extend(MCU_SYNC_WORD.to_be_bytes());
    for block in blocks {
        for w in block {
            out.extend(w.to_le_bytes());
        }
        out.extend(crc16(block).to_le_bytes());
    }
    Ok(out)
}

fn py_list(v: &[u32]) -> String {
    format!("[{}]", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "))
}

pub fn run(a: &Args) -> Result<i32, String> {
    let default_template = database::db_dir().join("template.bin");
    let template_arg = a.template.clone().unwrap_or(default_template);
    let template_data = read(&template_arg)?;
    let template_words = words_le(&template_data)?;
    println!("Template: {} ({} bytes, {} words)", template_arg.display(), template_data.len(), template_words.len());
    let db_arg = a.db.clone().unwrap_or_else(database::db_dir);
    let mut db_mappings = Default::default();
    let mut row_formulas = Default::default();
    if db_arg.exists() {
        db_mappings = load_mapping_db(&db_arg)?;
        row_formulas = load_row_formulas(&db_arg);
        println!("Database: {} per-instance mappings, {} row-type formulas from {}", db_mappings.len(), row_formulas.len(), path_str(&db_arg));
    }
    let mut route_template_words: Option<Vec<u32>> = None;
    let mut route_claims: Option<Vec<(i64, i64, i64)>> = None;
    if let Some(rt) = &a.route_template {
        let rt_data = read(rt)?;
        route_template_words = Some(words_le(&rt_data)?);
        println!("Route template: {} ({} bytes)", rt.display(), rt_data.len());
        let claims_path = PathBuf::from(format!("{}.claims.json", rt.display()));
        if claims_path.is_file() {
            let text = std::fs::read_to_string(&claims_path).map_err(|e| format!("{}: {e}", claims_path.display()))?;
            let doc = ojson::parse(&text).map_err(|e| format!("json.JSONDecodeError: {e}"))?;
            let mut claims = Vec::new();
            if let Some(Value::Arr(items)) = doc.get("clock_fanout") {
                for t in items {
                    let v = t.arr().ok_or("TypeError: claim is not a list")?;
                    if v.len() != 3 {
                        return Err("ValueError: not enough values to unpack (expected 3)".into());
                    }
                    let i = |x: &Value| x.int().map(|n| n as i64).ok_or_else(|| "TypeError: claim entry".to_string());
                    claims.push((i(&v[0])?, i(&v[1])?, i(&v[2])?));
                }
            } else if doc.get("clock_fanout").is_some() {
                return Err("TypeError: clock_fanout".into());
            }
            println!("Route claims:  {} ({} entries)", claims_path.file_name().unwrap().to_string_lossy(), claims.len());
            route_claims = Some(claims);
        }
    }
    let sdc_data = parse_sdc(&a.sdc)?;
    println!("SDC: {} ({} signals)", a.sdc.display(), sdc_data.order.len());
    let (packed_words, st) = pack_bitstream(&sdc_data, &template_words, &db_mappings, &row_formulas, route_template_words.as_deref(), route_claims.as_deref())?;
    println!("\nPacking results:");
    println!("  Total SDC signals:    {}", st.total_sdc);
    println!("  Packed (per-inst DB): {}", st.packed_db);
    println!("  Packed (row formula): {}", st.packed_row_formula);
    println!("  Packed (CLB mux):     {}", st.packed_interior_mux);
    println!("  Packed (BC formula):  {}", st.packed_formulaic);
    println!("  Packed (CLK mux):     {}", st.packed_clk);
    println!("  Packed (direct raw):  {}", st.packed_direct_nvm);
    println!("  Packed (edge mux):    {}", st.packed_edge_mux);
    println!("  Packed (RBB CLK_SEL): {}", st.packed_rbb_clk);
    println!("  Packed (WE_SEL):      {}", st.packed_we_sel);
    println!("  Packed (slice mux):   {}", st.packed_slice_mux);
    if st.skipped_slice_mux_uncovered != 0 {
        println!("  Skipped (slice mux):  {}", st.skipped_slice_mux_uncovered);
    }
    println!("  Packed (LUT_IPT):     {}", st.packed_lut_ipt);
    println!("  Skipped (default):    {}", st.packed_default_skip);
    println!("  Skipped complements:  {}", st.skipped_complement);
    println!("  Unmapped:             {}", st.unmapped);
    if st.route_words_copied != 0 {
        println!("  Route words copied:   {}", st.route_words_copied);
    }
    let total_packed = st.packed_formulaic + st.packed_db + st.packed_row_formula + st.packed_interior_mux + st.packed_clk + st.packed_direct_nvm + st.packed_edge_mux + st.packed_rbb_clk + st.packed_we_sel + st.packed_slice_mux + st.skipped_slice_mux_uncovered + st.packed_lut_ipt + st.packed_default_skip;
    let effective = st.total_sdc as i64 - st.skipped_complement as i64;
    if effective > 0 {
        let pct = 100.0 * total_packed as f64 / effective as f64;
        println!("  Coverage:             {total_packed}/{effective} ({pct:.1}%)");
    }
    if a.verbose && !st.unmapped_signals.is_empty() {
        println!("\n  Unmapped signals ({}):", st.unmapped);
        let mut cats: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
        for sig in &st.unmapped_signals {
            let c = if sig.contains("/BC[") {
                "BC"
            } else if sig.contains("MUX_") {
                "MUX"
            } else if sig.contains("CLK_") {
                "CLK"
            } else if sig.contains("inst_SM") {
                "switch_matrix"
            } else {
                "other"
            };
            cats.entry(c).or_default().push(sig);
        }
        for (cat, sigs) in &cats {
            println!("    {cat}: {}", sigs.len());
            for s in sigs.iter().take(5) {
                println!("      {s}");
            }
            if sigs.len() > 5 {
                println!("      ... and {} more", sigs.len() - 5);
            }
        }
    }
    let mut out_data = Vec::with_capacity(packed_words.len() * 4);
    for w in &packed_words {
        out_data.extend(w.to_le_bytes());
    }
    write(&a.output, &out_data)?;
    println!("\nOutput: {} ({} bytes)", a.output.display(), out_data.len());
    if a.mcu.is_some() || a.axi_log.is_some() {
        let axi_words = raw_to_axi(&packed_words)?;
        if let Some(log) = &a.axi_log {
            let mut text = String::new();
            for (i, w) in axi_words.iter().enumerate() {
                text.push_str(&format!("{w:08x}\n"));
                if i % 11 == 10 {
                    text.push('\n');
                }
            }
            write(log, text.as_bytes())?;
            println!("AXI log:    {} ({} words)", log.display(), axi_words.len());
        }
        if let Some(mcu) = &a.mcu {
            let header = mcu_header(&parse_sdc(&a.sdc)?)?;
            let mcu_data = axi_to_mcu(&axi_words, &header)?;
            write(mcu, &mcu_data)?;
            println!("MCU format: {} ({} bytes)", mcu.display(), mcu_data.len());
        }
    }
    if let Some(vf) = &a.verify {
        println!("\nVerifying against: {}", vf.display());
        let (n_match, n_mismatch, mismatches) = verify_bitstream(&packed_words, vf)?;
        println!("  Words matching:     {n_match}/{}", n_match + n_mismatch);
        println!("  Words mismatching:  {n_mismatch}");
        if !mismatches.is_empty() {
            let total_diff_bits: usize = mismatches.iter().map(|m| m.diff_bits.len()).sum();
            println!("  Total differing bits: {total_diff_bits}");
            if a.verbose {
                println!("\n  First {} mismatches:", mismatches.len().min(20));
                for m in mismatches.iter().take(20) {
                    println!("    word {:5} (X={:2}, Y={:2}, pos={:2}): packed=0x{:08X} ref=0x{:08X} diff_bits={}", m.word_idx, m.x, m.y, m.pos, m.packed, m.reference, py_list(&m.diff_bits));
                }
            }
            if n_mismatch == 0 {
                println!("  PERFECT MATCH!");
                return Ok(0);
            }
            println!("  MISMATCH: {n_mismatch} words differ");
            return Ok(1);
        }
        println!("  PERFECT MATCH!");
        return Ok(0);
    }
    Ok(0)
}
