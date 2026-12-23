//! Kitty graphics: ribbons go to the terminal as images with a virtual placement (U=1), and
//! the text carries Unicode placeholder cells (U+10EEEE, foreground = image id, diacritics =
//! image row and column). Placeholders are plain text, so they scroll with `less`, lazygit
//! and the alternate screen.
use super::ribbon::{curve_lines, image_color, rasterize, srgb_to_display_p3, Ribbon, Shape, Stroke};
use crate::config::{Colorspace, Config, Connector, Rgb};
use crate::theme::{Kind, Palette};
use std::collections::hash_map::DefaultHasher;
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// kitty's gen/rowcolumn-diacritics.txt: index i encodes image row/column i.
const DIACRITICS: [u32; 297] = [
    0x0305, 0x030D, 0x030E, 0x0310, 0x0312, 0x033D, 0x033E, 0x033F, 0x0346, 0x034A, 0x034B, 0x034C,
    0x0350, 0x0351, 0x0352, 0x0357, 0x035B, 0x0363, 0x0364, 0x0365, 0x0366, 0x0367, 0x0368, 0x0369,
    0x036A, 0x036B, 0x036C, 0x036D, 0x036E, 0x036F, 0x0483, 0x0484, 0x0485, 0x0486, 0x0487, 0x0592,
    0x0593, 0x0594, 0x0595, 0x0597, 0x0598, 0x0599, 0x059C, 0x059D, 0x059E, 0x059F, 0x05A0, 0x05A1,
    0x05A8, 0x05A9, 0x05AB, 0x05AC, 0x05AF, 0x05C4, 0x0610, 0x0611, 0x0612, 0x0613, 0x0614, 0x0615,
    0x0616, 0x0617, 0x0657, 0x0658, 0x0659, 0x065A, 0x065B, 0x065D, 0x065E, 0x06D6, 0x06D7, 0x06D8,
    0x06D9, 0x06DA, 0x06DB, 0x06DC, 0x06DF, 0x06E0, 0x06E1, 0x06E2, 0x06E4, 0x06E7, 0x06E8, 0x06EB,
    0x06EC, 0x0730, 0x0732, 0x0733, 0x0735, 0x0736, 0x073A, 0x073D, 0x073F, 0x0740, 0x0741, 0x0743,
    0x0745, 0x0747, 0x0749, 0x074A, 0x07EB, 0x07EC, 0x07ED, 0x07EE, 0x07EF, 0x07F0, 0x07F1, 0x07F3,
    0x0816, 0x0817, 0x0818, 0x0819, 0x081B, 0x081C, 0x081D, 0x081E, 0x081F, 0x0820, 0x0821, 0x0822,
    0x0823, 0x0825, 0x0826, 0x0827, 0x0829, 0x082A, 0x082B, 0x082C, 0x082D, 0x0951, 0x0953, 0x0954,
    0x0F82, 0x0F83, 0x0F86, 0x0F87, 0x135D, 0x135E, 0x135F, 0x17DD, 0x193A, 0x1A17, 0x1A75, 0x1A76,
    0x1A77, 0x1A78, 0x1A79, 0x1A7A, 0x1A7B, 0x1A7C, 0x1B6B, 0x1B6D, 0x1B6E, 0x1B6F, 0x1B70, 0x1B71,
    0x1B72, 0x1B73, 0x1CD0, 0x1CD1, 0x1CD2, 0x1CDA, 0x1CDB, 0x1CE0, 0x1DC0, 0x1DC1, 0x1DC3, 0x1DC4,
    0x1DC5, 0x1DC6, 0x1DC7, 0x1DC8, 0x1DC9, 0x1DCB, 0x1DCC, 0x1DD1, 0x1DD2, 0x1DD3, 0x1DD4, 0x1DD5,
    0x1DD6, 0x1DD7, 0x1DD8, 0x1DD9, 0x1DDA, 0x1DDB, 0x1DDC, 0x1DDD, 0x1DDE, 0x1DDF, 0x1DE0, 0x1DE1,
    0x1DE2, 0x1DE3, 0x1DE4, 0x1DE5, 0x1DE6, 0x1DFE, 0x20D0, 0x20D1, 0x20D4, 0x20D5, 0x20D6, 0x20D7,
    0x20DB, 0x20DC, 0x20E1, 0x20E7, 0x20E9, 0x20F0, 0x2CEF, 0x2CF0, 0x2CF1, 0x2DE0, 0x2DE1, 0x2DE2,
    0x2DE3, 0x2DE4, 0x2DE5, 0x2DE6, 0x2DE7, 0x2DE8, 0x2DE9, 0x2DEA, 0x2DEB, 0x2DEC, 0x2DED, 0x2DEE,
    0x2DEF, 0x2DF0, 0x2DF1, 0x2DF2, 0x2DF3, 0x2DF4, 0x2DF5, 0x2DF6, 0x2DF7, 0x2DF8, 0x2DF9, 0x2DFA,
    0x2DFB, 0x2DFC, 0x2DFD, 0x2DFE, 0x2DFF, 0xA66F, 0xA67C, 0xA67D, 0xA6F0, 0xA6F1, 0xA8E0, 0xA8E1,
    0xA8E2, 0xA8E3, 0xA8E4, 0xA8E5, 0xA8E6, 0xA8E7, 0xA8E8, 0xA8E9, 0xA8EA, 0xA8EB, 0xA8EC, 0xA8ED,
    0xA8EE, 0xA8EF, 0xA8F0, 0xA8F1, 0xAAB0, 0xAAB2, 0xAAB3, 0xAAB7, 0xAAB8, 0xAABE, 0xAABF, 0xAAC1,
    0xFE20, 0xFE21, 0xFE22, 0xFE23, 0xFE24, 0xFE25, 0xFE26, 0x10A0F, 0x10A38, 0x1D185, 0x1D186, 0x1D187,
    0x1D188, 0x1D189, 0x1D1AA, 0x1D1AB, 0x1D1AC, 0x1D1AD, 0x1D242, 0x1D243, 0x1D244,
];

/// Rows per image: long hunks are split into tiles, which join without a seam.
pub const TILE_ROWS: usize = 100;

pub struct Kitty {
    tty: File,
    /// Pixels per cell in the images.
    cell: (usize, usize),
    pub shape: Shape,
    /// Least and greatest curve width in line heights.
    widths: (f64, f64),
    pub line: Stroke,
    p3: bool,
    tmux: bool,
    /// Written to lazygit's terminal.
    lazygit: bool,
}

impl Kitty {
    /// The terminal's image support, or None when it has none or the config turns it off.
    pub fn detect(cfg: &Config, lazygit: Option<&str>) -> Option<Kitty> {
        let forced = cfg.ribbon.renderer == Connector::Kitty;
        let tmux = std::env::var_os("TMUX").is_some();
        // shortcut: no probing through tmux, which cannot relay the reply; there images need
        // renderer = "kitty" and tmux's allow-passthrough
        if cfg.ribbon.renderer == Connector::Cells || (tmux && !forced) {
            return None;
        }
        let (tty, cell) = if let Some(path) = lazygit {
            // lazygit shows our placeholder cells unchanged, so only the images must bypass
            // it: write them to the terminal lazygit runs in. Its input belongs to lazygit,
            // so replies would arrive as keypresses: trust the terminal's name instead.
            if !forced && !known_terminal() {
                return None;
            }
            let tty = File::options().write(true).open(path).ok()?;
            let cell = cell_size_ioctl(&tty);
            (tty, cell)
        } else {
            let mut tty = File::options().read(true).write(true).open("/dev/tty").ok()?;
            let reply = if tmux { None } else { probe_raw(&mut tty) }.unwrap_or_default();
            if !forced && !reply.contains("i=31;OK") {
                return None;
            }
            let cell = parse_cell_size(&reply).or_else(|| cell_size_ioctl(&tty));
            (tty, cell)
        };
        let cell = cfg.ribbon.cell_px.filter(|c| c.0 > 0 && c.1 > 0).or(cell).unwrap_or((10, 20));
        let shape = Shape::for_cell(cell, cfg.ribbon.divider_width);
        // Terminals on high-density screens may report half their real pixels, and the image
        // would be scaled up and blur: draw small cells at twice the size.
        let scale = if cell.1 < 28 { 2 } else { 1 };
        let ghostty = std::env::var_os("GHOSTTY_RESOURCES_DIR").is_some() && std::env::var_os("REX_BLOCK").is_none();
        Some(Kitty {
            tty,
            cell: (cell.0 * scale, cell.1 * scale),
            shape,
            widths: (cfg.ribbon.divider_width, cfg.ribbon.max_divider_width),
            line: Stroke { thickness: cfg.ribbon.line_thickness, offset: cfg.ribbon.line_offset },
            p3: match cfg.ribbon.image_colorspace {
                Colorspace::Auto => ghostty && cfg!(target_os = "macos") && std::env::var_os("SSH_CONNECTION").is_none(),
                Colorspace::Srgb => false,
                Colorspace::DisplayP3 => true,
            },
            tmux,
            lazygit: lazygit.is_some(),
        })
    }

    /// Choose the curve width for ribbons that climb up to `climb` rows.
    pub fn fit(&mut self, climb: f64) {
        self.shape = Shape::for_cell(self.cell, curve_lines(climb, self.widths));
    }

    /// Send the image of `rows` rows of ribbons and return its id. The id comes from the
    /// content, so showing the same diff again replaces the image instead of adding one.
    pub fn send(&mut self, ribbons: &[Ribbon], rows: usize, palette: &Palette) -> std::io::Result<u32> {
        let mut h = DefaultHasher::new();
        (rows, self.cell, self.shape.cols, self.shape.w.to_bits(), self.line.offset.to_bits(), self.p3).hash(&mut h);
        for r in ribbons {
            [r.lt, r.lb, r.rt, r.rb].map(f64::to_bits).hash(&mut h);
            palette.band(r.kind).hash(&mut h);
        }
        let id = (h.finish() as u32 & 0xFF_FFFF).max(1);
        let (px, w, height) = rasterize(ribbons, self.shape, rows, self.cell, self.line, |k| image_color(palette, k, self.p3));
        self.transmit(&format!("i={id},s={w},v={height},c={},r={rows},", self.shape.cols), &px)?;
        Ok(id)
    }

    /// A line of `cols` columns behind the text, for places that drop underline colours. Its image
    /// has a placeholder cell in the text, so it scrolls along, and a second placement that starts
    /// `left` columns before that cell. `key` tells lines on the screen apart.
    pub fn line(&mut self, key: impl Hash, left: usize, cols: usize, color: Rgb) -> std::io::Result<u32> {
        let mut h = DefaultHasher::new();
        (key, left, cols, color, self.cell, self.p3).hash(&mut h);
        let id = (h.finish() as u32 & 0xFF_FFFF).max(1);
        let line = Ribbon { lt: 1.0, lb: 1.0, rt: 1.0, rb: 1.0, kind: Kind::Context };
        let color = if self.p3 { srgb_to_display_p3(color) } else { color };
        let (px, w, height) = rasterize(&[line], Shape { cols: 1, x0: 0.0, w: 1.0 }, 1, (1, self.cell.1), self.line, |_| Some(color));
        self.transmit(&format!("i={id},p=1,s={w},v={height},c=1,r=1,"), &px)?;
        self.tty.write_all(&encode(&format!("a=p,i={id},p=2,P={id},Q=1,H=-{left},V=0,c={cols},r=1,z=-1,"), "", self.tmux))?;
        Ok(id)
    }

    /// Send RGBA pixels as an image that placeholder cells show.
    fn transmit(&mut self, head: &str, px: &[u8]) -> std::io::Result<()> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(px)?;
        let mut out = encode(&format!("a=T,U=1,f=32,o=z,{head}"), &base64(&z.finish()?), self.tmux);
        if self.lazygit {
            // lazygit kills us when the selection moves on, maybe halfway through an image:
            // end what the last run left open, or this image would be taken as the rest of it
            out.splice(0..0, *b"\x1b\\\x1b_Gq=2,m=0;\x1b\\");
        }
        self.tty.write_all(&out)
    }

    pub fn delete(&mut self, id: u32) -> std::io::Result<()> {
        self.tty.write_all(&encode(&format!("a=d,d=I,i={id},"), "", self.tmux))
    }
}

/// Graphics commands for `payload`, in chunks of 4096 bytes; q=2 = never reply.
fn encode(head: &str, payload: &str, tmux: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 256);
    let chunks: Vec<&[u8]> = if payload.is_empty() { vec![b""] } else { payload.as_bytes().chunks(4096).collect() };
    for (i, chunk) in chunks.iter().enumerate() {
        let (esc, start, end): (&str, &str, &str) = if tmux { ("\x1b\x1b", "\x1bPtmux;", "\x1b\\") } else { ("\x1b", "", "") };
        let more = (i + 1 < chunks.len()) as u8;
        out.extend_from_slice(format!("{start}{esc}_G{}q=2,m={more};", if i == 0 { head } else { "" }).as_bytes());
        out.extend_from_slice(chunk);
        out.extend_from_slice(format!("{esc}\\{end}").as_bytes());
    }
    out
}

/// The text colour that makes a placeholder show image `id`.
pub fn id_color(id: u32) -> Rgb {
    Rgb((id >> 16) as u8, (id >> 8) as u8, id as u8)
}

/// Placeholder cell for one cell of an image.
pub fn placeholder(row: usize, col: usize) -> [char; 3] {
    let mark = |i: usize| char::from_u32(DIACRITICS[i]).expect("valid diacritic");
    ['\u{10EEEE}', mark(row), mark(col)]
}

/// Placeholder cells for image row `row`, columns 0..cols.
pub fn placeholders(id: u32, row: usize, cols: usize) -> String {
    let Rgb(r, g, b) = id_color(id);
    let mut s = format!("\x1b[0;38;2;{r};{g};{b}m");
    for c in 0..cols {
        s.extend(placeholder(row, c));
    }
    s.push_str("\x1b[0m");
    s
}

fn probe_raw(tty: &mut File) -> Option<String> {
    let saved = stty(tty, &["-g"])?;
    stty(tty, &["raw", "-echo", "min", "0", "time", "1"])?;
    let reply = probe(tty);
    stty(tty, &[saved.trim()]);
    reply
}

/// Send the graphics query, a cell-size request and DA1; read until the DA1 reply (every
/// terminal answers it) or 1s passes.
fn probe(tty: &mut File) -> Option<String> {
    tty.write_all(b"\x1b_Gi=31,s=1,v=1,a=q,U=1,t=d,f=24;AAAA\x1b\\\x1b[16t\x1b[c").ok()?;
    let start = Instant::now();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 256];
    while start.elapsed() < Duration::from_secs(1) {
        let n = tty.read(&mut chunk).ok()?;
        buf.extend_from_slice(&chunk[..n]);
        let s = String::from_utf8_lossy(&buf);
        if s.find("\x1b[?").is_some_and(|p| s[p..].contains('c')) {
            return Some(s.into_owned());
        }
    }
    None
}

/// "\x1b[6;H;Wt" -> (W, H)
fn parse_cell_size(reply: &str) -> Option<(usize, usize)> {
    let rest = &reply[reply.find("\x1b[6;")? + 4..];
    let (h, w) = rest[..rest.find('t')?].split_once(';')?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

fn stty(tty: &File, args: &[&str]) -> Option<String> {
    let out = Command::new("stty").args(args).stdin(tty.try_clone().ok()?).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// When an ancestor process is lazygit, the tty device lazygit runs on (the real terminal).
pub fn lazygit_tty() -> Option<String> {
    let out = Command::new("ps").args(["-axo", "pid=,ppid=,tty=,comm="]).output().ok()?;
    find_lazygit(&String::from_utf8_lossy(&out.stdout), std::process::id())
}

fn find_lazygit(ps: &str, pid: u32) -> Option<String> {
    let mut pid = pid.to_string();
    for _ in 0..8 {
        let mut f = ps.lines().map(str::split_whitespace).find(|f| f.clone().next() == Some(&pid))?.skip(1);
        let (ppid, tty) = (f.next()?, f.next()?);
        if f.collect::<Vec<_>>().join(" ").rsplit('/').next() == Some("lazygit") {
            return (!tty.starts_with('?')).then(|| format!("/dev/{tty}"));
        }
        pid = ppid.to_string();
    }
    None
}

/// Terminals known to support Unicode placeholders. lazygit drops TERM_PROGRAM and sets
/// TERM=dumb for renderers, so look at the variables each terminal adds.
fn known_terminal() -> bool {
    ["REX_BLOCK", "GHOSTTY_RESOURCES_DIR", "KITTY_WINDOW_ID"].iter().any(|k| std::env::var_os(k).is_some())
}

/// Cell size in pixels from TIOCGWINSZ, when the terminal reports its pixel size.
fn cell_size_ioctl(tty: &File) -> Option<(usize, usize)> {
    use std::os::fd::AsRawFd;
    extern "C" {
        fn ioctl(fd: i32, request: std::ffi::c_ulong, ...) -> i32;
    }
    #[cfg(target_os = "macos")]
    const TIOCGWINSZ: std::ffi::c_ulong = 0x4008_7468;
    #[cfg(not(target_os = "macos"))]
    const TIOCGWINSZ: std::ffi::c_ulong = 0x5413;
    let mut ws = [0u16; 4]; // rows, cols, width, height in pixels
    // SAFETY: TIOCGWINSZ writes one struct winsize (4 x u16) into `ws`.
    if unsafe { ioctl(tty.as_raw_fd(), TIOCGWINSZ, ws.as_mut_ptr()) } != 0 {
        return None;
    }
    let [rows, cols, w, h] = ws.map(usize::from);
    let cell = (w.checked_div(cols)?, h.checked_div(rows)?);
    (cell.0 > 0 && cell.1 > 0).then_some(cell)
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            out.push(if i <= c.len() { T[(v >> shift) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648() {
        for (raw, enc) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(raw.as_bytes()), enc);
        }
    }

    #[test]
    fn parses_cell_size_reply() {
        assert_eq!(parse_cell_size("\x1b_Gi=31;OK\x1b\\\x1b[6;34;16t\x1b[?62c"), Some((16, 34)));
        assert_eq!(parse_cell_size("\x1b[?62c"), None);
    }

    #[test]
    fn placeholder_encodes_id_and_position() {
        let s = placeholders(0x010203, 1, 2);
        assert!(s.starts_with("\x1b[0;38;2;1;2;3m"));
        assert!(s.contains("\u{10EEEE}\u{030D}\u{0305}\u{10EEEE}\u{030D}\u{030D}"));
    }

    #[test]
    fn a_line_hangs_on_its_placeholder_cell() {
        let path = std::env::temp_dir().join(format!("ribbondiff-line-{}", std::process::id()));
        let line = Stroke { thickness: 1.0 / 18.0, offset: 0.0 };
        let shape = Shape::for_cell((9, 18), 1.45);
        let mut k = Kitty { tty: File::create(&path).unwrap(), cell: (9, 18), shape, widths: (1.45, 4.0), line, p3: false, tmux: false, lazygit: true };
        let ids = [1, 2].map(|row| k.line(row, 30, 34, Rgb(1, 2, 3)).unwrap());
        let sent = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_ne!(ids[0], ids[1]);
        for id in ids {
            assert!(sent.contains(&format!("a=T,U=1,f=32,o=z,i={id},p=1,s=1,v=18,c=1,r=1,")));
            assert!(sent.contains(&format!("a=p,i={id},p=2,P={id},Q=1,H=-30,V=0,c=34,r=1,z=-1,")));
        }
    }

    #[test]
    fn payload_is_chunked_and_wrapped_for_tmux() {
        let s = String::from_utf8(encode("i=1,", &"A".repeat(5000), false)).unwrap();
        assert!(s.starts_with("\x1b_Gi=1,q=2,m=1;A") && s.contains("\x1b\\\x1b_Gq=2,m=0;A") && s.ends_with("A\x1b\\"));
        assert_eq!(encode("i=1,", "", true), b"\x1bPtmux;\x1b\x1b_Gi=1,q=2,m=0;\x1b\x1b\\\x1b\\");
    }

    #[test]
    fn finds_the_terminal_lazygit_runs_in() {
        let ps = "    1     0 ??       /sbin/launchd\n   10     1 ttys004  /opt/homebrew/bin/lazygit\n   11    10 ttys009  sh\n   12    11 ttys009  ribbon\n";
        assert_eq!(find_lazygit(ps, 12).as_deref(), Some("/dev/ttys004"));
        assert_eq!(find_lazygit(&ps.replace("lazygit", "zsh"), 12), None);
    }
}
