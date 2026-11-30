//! Modules: electronics boards to design an enclosure around (the Modules menu). Each is drawn
//! from its maker's published dimensions as plain blocks (board, connectors, display, buttons):
//! accurate where it matters for a case, not a detailed replica. Besides the board itself a
//! module can give its enclosure helpers, each a separate object in the same frame:
//!
//! * cut-outs: one solid to subtract from a case wall or lid, a little larger than every port,
//!   display window and button, reaching out past the board;
//! * standoffs: posts under the mounting holes, with a pilot hole.
//!
//! Coordinates: x along the board, y across it, the board's underside at z = 0, its lower left
//! corner at the origin. The sources are credited on the Sources page.

use std::f64::consts::PI;

use serde_json::json;

use crate::boolean::boolean;
use crate::geom::{circle, rrect, shape};
use crate::{Inputs, Maker, Param, Values};
use arrange::Op;
use forms::layers::stack;
use forms::shapes::{cube, cylinder};
use forms::{Ring, Solid, P3};

/// How far parts standing on the board sink into it, so the union joins overlapping solids
/// instead of faces that only touch.
const SINK: f64 = 0.05;
const PITCH: f64 = 2.54;

#[derive(Clone, Copy, PartialEq)]
enum Dir {
    Xm,
    Xp,
    Ym,
    Yp,
}

/// The cut-out a part needs in an enclosure.
#[derive(Clone, Copy, PartialEq)]
enum Cut {
    No,
    /// a port: its cross-section, carried out through the wall
    Side(Dir),
    /// a button or a sensor reached from above: its footprint, up through the lid
    Up,
    /// a display: this window (x0, x1, y0, y1), up through the lid
    Window(f64, f64, f64, f64),
}

#[derive(Clone, Copy)]
enum Geo {
    Box([f64; 6]),
    /// centre x, y, radius, z0, z1
    CylZ(f64, f64, f64, f64, f64),
    /// centre x, z, radius, y0, y1 (a round port facing -y or +y)
    CylY(f64, f64, f64, f64, f64),
}

#[derive(Clone, Copy)]
struct Part {
    geo: Geo,
    cut: Cut,
}

struct Board {
    outline: Ring,
    t: f64,
    /// mounting holes (x, y, diameter): standoffs go under these
    mounts: Vec<(f64, f64, f64)>,
    /// other holes through the board
    holes: Vec<(f64, f64, f64)>,
    parts: Vec<Part>,
}

impl Board {
    fn new(outline: Ring, t: f64) -> Self {
        Board { outline, t, mounts: vec![], holes: vec![], parts: vec![] }
    }

    /// A block on top of the board, `h` tall (z0, z1 from the board's top face; 0 sinks in).
    fn top(&mut self, x: (f64, f64), y: (f64, f64), z: (f64, f64), cut: Cut) {
        let t = self.t;
        let z0 = if z.0 <= 0.0 { t + z.0 - SINK } else { t + z.0 };
        self.parts.push(Part { geo: Geo::Box([x.0, x.1, y.0, y.1, z0, t + z.1]), cut });
    }

    /// A block under the board, `h` deep.
    fn under(&mut self, x: (f64, f64), y: (f64, f64), h: f64, cut: Cut) {
        self.parts.push(Part { geo: Geo::Box([x.0, x.1, y.0, y.1, -h, SINK]), cut });
    }

    /// A round part on top (z0, z1 from the board's top face).
    fn round(&mut self, c: (f64, f64), r: f64, z: (f64, f64), cut: Cut) {
        let t = self.t;
        let z0 = if z.0 <= 0.0 { t + z.0 - SINK } else { t + z.0 };
        self.parts.push(Part { geo: Geo::CylZ(c.0, c.1, r, z0, t + z.1), cut });
    }

    /// A tactile button on top: a body, and a plunger the lid's hole is made for.
    fn button(&mut self, c: (f64, f64), size: (f64, f64), body: f64, plunger: f64) {
        self.top((c.0 - size.0 / 2.0, c.0 + size.0 / 2.0), (c.1 - size.1 / 2.0, c.1 + size.1 / 2.0), (0.0, body), Cut::No);
        self.round(c, 0.9, (body - 0.1, body + plunger), Cut::Up);
    }

    /// A round audio jack at the -y edge: body, and the barrel sticking out (centre x).
    fn jack(&mut self, x: f64, width: f64, depth: f64, h: f64, barrel: f64, out: f64) {
        self.top((x - width / 2.0, x + width / 2.0), (0.0, depth), (0.0, h), Cut::No);
        // the barrel stands a little clear of the board's face, so it does not rest on it along a line
        let r = (barrel / 2.0).min(h / 2.0 - 0.2);
        let cz = self.t + h / 2.0;
        self.parts.push(Part { geo: Geo::CylY(x, cz, r, -out, 0.5), cut: Cut::Side(Dir::Ym) });
    }

    /// A row of male header pins, `n` from x0 along x at each y in `rows` (adjacent rows share
    /// one plastic block), pins up or down.
    fn header(&mut self, x0: f64, rows: &[f64], n: usize, up: bool) {
        let x1 = x0 + (n - 1) as f64 * PITCH;
        let (y0, y1) = (rows.iter().cloned().fold(f64::INFINITY, f64::min), rows.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
        let t = self.t;
        let (b0, b1, p0, p1) = if up { (t - SINK, t + 2.5, t + 2.4, t + 8.5) } else { (-2.5, SINK, -8.5, -2.4) };
        self.parts.push(Part { geo: Geo::Box([x0 - PITCH / 2.0, x1 + PITCH / 2.0, y0 - PITCH / 2.0, y1 + PITCH / 2.0, b0, b1]), cut: Cut::No });
        for &y in rows {
            for k in 0..n {
                let x = x0 + k as f64 * PITCH;
                self.parts.push(Part { geo: Geo::Box([x - 0.32, x + 0.32, y - 0.32, y + 0.32, p0, p1]), cut: Cut::No });
            }
        }
    }

    /// A female header socket under the board (a HAT's), `n` pins along x from x0 at each y.
    fn socket_under(&mut self, x0: f64, rows: &[f64], n: usize) {
        let x1 = x0 + (n - 1) as f64 * PITCH;
        let (y0, y1) = (rows.iter().cloned().fold(f64::INFINITY, f64::min), rows.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
        self.under((x0 - PITCH / 2.0, x1 + PITCH / 2.0), (y0 - PITCH / 2.0, y1 + PITCH / 2.0), 8.5, Cut::No);
    }
}

// --- the boards ----------------------------------------------------------------------------------

/// Heltec WiFi LoRa 32 V3 and V4: Heltec's dimension drawings (V3: 50.2 x 25.5, V4: 51.69 x 25.4
/// with the USB-C; 2 x 18 pins, 0.96" OLED, V4 in a plastic bracket).
fn heltec_lora32(model: &str, pins: &str) -> Board {
    let t = 1.6;
    if model == "v4" {
        let (l, w) = (50.49, 25.4);
        let mut b = Board::new(vec![[2.16, 0.0], [l - 3.81, 0.0], [l, 3.81], [l, w - 3.81], [l - 3.81, w], [2.16, w], [0.0, w - 2.16], [0.0, 2.16]], t);
        b.holes = vec![(14.8, 5.7, 1.9), (14.8, 19.7, 1.9), (42.8, 5.7, 1.9), (42.8, 19.7, 1.9)];
        b.top((12.2, 45.2), (3.4, 22.0), (0.0, 5.5), Cut::Window(19.2, 41.2, 7.0, 18.4));   // OLED in its bracket
        b.top((-1.2, 6.1), (7.93, 16.87), (-0.26, 3.0), Cut::Side(Dir::Xm));                  // USB-C
        b.button((3.6, 4.8), (3.4, 3.0), 1.5, 1.0);                                             // RST
        b.button((3.6, 20.6), (3.4, 3.0), 1.5, 1.0);                                            // PRG
        b.round((48.3, 12.7), 1.0, (0.0, 1.25), Cut::No);                                       // LoRa IPEX
        b.under((2.5, 6.5), (3.0, 8.5), 3.6, Cut::No);                                          // battery
        b.under((2.5, 6.5), (16.9, 22.4), 3.6, Cut::No);                                        // solar
        b.under((38.3, 41.8), (6.75, 18.65), 3.6, Cut::No);                                     // GNSS
        pins_lora32(&mut b, 3.59, 1.27, 24.13, pins);
        b
    } else {
        let mut b = Board::new(vec![[0.0, 0.0], [48.0, 0.0], [48.0, 5.3], [50.2, 7.5], [50.2, 18.0], [48.0, 20.2], [48.0, 25.5], [0.0, 25.5]], t);
        b.top((14.6, 47.8), (3.47, 22.03), (0.0, 5.0), Cut::Window(20.6, 42.6, 7.05, 18.45));  // OLED
        b.top((-0.8, 6.4), (8.28, 17.22), (-0.26, 3.0), Cut::Side(Dir::Xm));                   // USB-C
        b.button((4.5, 5.1), (3.6, 3.0), 1.5, 1.0);                                             // RST
        b.button((4.5, 20.4), (3.6, 3.0), 1.5, 1.0);                                            // PRG
        b.round((48.9, 12.75), 1.0, (0.0, 1.25), Cut::No);                                      // LoRa IPEX
        b.under((2.6, 6.6), (10.0, 15.5), 3.6, Cut::No);                                        // battery
        pins_lora32(&mut b, 2.9, 1.32, 24.18, pins);
        b
    }
}

fn pins_lora32(b: &mut Board, x0: f64, y0: f64, y1: f64, pins: &str) {
    if pins != "none" {
        b.header(x0, &[y0], 18, pins == "up");
        b.header(x0, &[y1], 18, pins == "up");
    }
}

/// Heltec Wireless Stick V3: Heltec's drawing (58.08 x 22.6, 2 x 17 pins, 0.49" OLED under a
/// shield, side buttons at the USB end).
fn wireless_stick(pins: &str) -> Board {
    let (l, w, r) = (58.08, 22.6, 5.0);
    let mut outline: Ring = vec![[0.0, 0.0], [l - r, 0.0]];
    outline.extend((1..12).map(|k| {
        let a = -PI / 2.0 + PI / 2.0 * k as f64 / 12.0;
        [l - r + r * a.cos(), r + r * a.sin()]
    }));
    outline.extend([[l, r], [l, w - r]]);
    outline.extend((1..12).map(|k| {
        let a = PI / 2.0 * k as f64 / 12.0;
        [l - r + r * a.cos(), w - r + r * a.sin()]
    }));
    outline.extend([[l - r, w], [0.0, w]]);
    let mut b = Board::new(outline, 1.6);
    b.top((10.2, 50.6), (2.7, 19.8), (0.0, 3.1), Cut::Window(36.1, 48.1, 9.95, 15.95));       // shield + OLED
    b.top((6.6, 10.4), (2.7, 17.0), (0.0, 3.1), Cut::No);
    b.top((51.0, 56.6), (4.4, 18.5), (0.0, 3.1), Cut::No);                                     // 2.4 GHz antenna
    b.top((-1.3, 6.2), (6.83, 15.77), (-0.26, 3.0), Cut::Side(Dir::Xm));                       // USB-C
    b.top((1.0, 4.6), (19.3, 22.9), (0.0, 2.0), Cut::Side(Dir::Yp));                           // USER
    b.top((1.0, 4.6), (-0.3, 3.3), (0.0, 2.0), Cut::Side(Dir::Ym));                            // RST
    b.round((7.9, 19.0), 1.0, (0.0, 1.25), Cut::No);                                           // LoRa IPEX
    b.under((1.5, 5.5), (8.5, 14.0), 3.5, Cut::No);                                            // battery
    if pins != "none" {
        b.header(9.0, &[1.14], 17, pins == "up");
        b.header(9.0, &[21.46], 17, pins == "up");
    }
    b
}

/// Seeed XIAO ESP32S3 (and Sense): Seeed's dimension DXF for the board (21 x 17.8, castellated
/// 2 x 7 pins, USB-C at one end); the Sense camera board is approximate.
fn xiao_s3(model: &str, pins: &str) -> Board {
    let (l, w) = (21.14, 17.78);
    let mut b = Board::new(rrect(l, w, 1.0, l / 2.0, w / 2.0, None), 1.0);
    b.top((15.0, 22.3), (4.42, 13.36), (0.0, 3.2), Cut::Side(Dir::Xp));                       // USB-C
    b.top((4.0, 14.5), (1.8, 15.9), (0.0, 2.4), Cut::No);                                      // RF shield
    b.round((2.0, 14.3), 1.0, (0.0, 1.25), Cut::No);                                           // U.FL
    b.top((18.6, 20.6), (1.0, 3.4), (0.0, 1.0), Cut::Up);                                      // BOOT
    b.top((18.6, 20.6), (14.4, 16.8), (0.0, 1.0), Cut::Up);                                    // RESET
    if model == "sense" {
        b.top((0.0, 14.8), (0.0, w), (2.3, 3.8), Cut::No);                                     // camera board, on the shield
        b.top((3.15, 11.65), (4.64, 13.14), (3.7, 7.3), Cut::No);                              // camera
        b.round((7.4, 8.89), 3.5, (7.2, 13.0), Cut::Up);                                       // lens
    }
    if pins != "none" {
        b.header(2.98, &[1.27], 7, pins == "up");
        b.header(2.98, &[16.51], 7, pins == "up");
    }
    b
}

/// ESP32-C3 SuperMini: 22.52 x 18, castellated 2 x 8 pins 15.24 apart, USB-C at one end, BOOT
/// and RST beside each other behind it, a ceramic antenna at the other end (espboards.dev's
/// to-scale drawing).
fn c3_supermini(pins: &str) -> Board {
    let (l, w) = (22.52, 18.0);
    let mut b = Board::new(rrect(l, w, 1.0, l / 2.0, w / 2.0, None), 1.0);
    b.top((16.37, 23.46), (4.55, 13.45), (0.0, 3.2), Cut::Side(Dir::Xp));                      // USB-C
    b.button((13.68, 6.51), (3.0, 3.6), 1.0, 0.6);                                             // BOOT
    b.button((13.68, 11.51), (3.0, 3.6), 1.0, 0.6);                                            // RST
    b.top((5.05, 10.05), (6.84, 11.84), (0.0, 0.9), Cut::No);                                  // ESP32-C3
    b.top((3.55, 6.03), (3.06, 6.23), (0.0, 0.8), Cut::No);                                    // crystal
    b.top((0.24, 2.41), (5.77, 12.22), (0.0, 1.0), Cut::No);                                   // antenna
    if pins != "none" {
        b.header(3.17, &[1.36], 8, pins == "up");
        b.header(3.17, &[16.64], 8, pins == "up");
    }
    b
}

/// LilyGO TTGO T-Display (ESP32, 1.14" ST7789): 51.52 x 25.04 with the USB-C, 2 x 12 pins, IO0 and
/// IO35 buttons beside the USB-C, reset on the side. Positions read off LilyGO's product photos,
/// scaled to the published size: approximate.
fn t_display(pins: &str) -> Board {
    let (l, w, c) = (51.0, 25.04, 3.0);
    let mut b = Board::new(vec![[c, 0.0], [l, 0.0], [l, w], [c, w], [0.0, w - c], [0.0, c]], 1.6);
    b.top((13.2, 43.6), (3.7, 21.0), (0.0, 3.2), Cut::Window(17.8, 41.2, 5.8, 19.0));         // display
    b.top((-0.52, 7.3), (7.9, 16.9), (0.0, 3.2), Cut::Side(Dir::Xm));                          // USB-C
    b.button((4.6, 4.3), (5.0, 4.0), 1.5, 1.0);                                                // IO0
    b.button((4.6, 20.35), (5.0, 4.0), 1.5, 1.0);                                              // IO35
    b.top((10.9, 15.2), (22.6, 25.7), (0.0, 2.0), Cut::Side(Dir::Yp));                         // reset
    b.under((9.5, 14.0), (9.5, 15.5), 3.7, Cut::No);                                           // battery
    if pins != "none" {
        b.header(16.4, &[1.09], 12, pins == "up");
        b.header(16.4, &[23.95], 12, pins == "up");
    }
    b
}

/// The Raspberry Pi 85 x 56 board (Raspberry Pi's mechanical drawings): 4 B, or 3 B / 3 B+ /
/// 2 B / 1 B+, which share one layout.
fn pi_b(model: &str, pins: &str) -> Board {
    let mut b = Board::new(rrect(85.0, 56.0, 3.0, 42.5, 28.0, None), 1.4);
    b.mounts = vec![(3.5, 3.5, 2.7), (61.5, 3.5, 2.7), (3.5, 52.5, 2.7), (61.5, 52.5, 2.7)];
    if model == "pi4" {
        b.top((6.7, 15.7), (-1.1, 6.3), (0.0, 3.2), Cut::Side(Dir::Ym));                       // USB-C
        b.top((22.5, 29.5), (-1.0, 6.5), (0.0, 3.0), Cut::Side(Dir::Ym));                      // micro HDMI 0
        b.top((36.0, 43.0), (-1.0, 6.5), (0.0, 3.0), Cut::Side(Dir::Ym));                      // micro HDMI 1
        b.top((44.6, 47.0), (1.5, 23.5), (0.0, 5.5), Cut::No);                                 // camera
        b.jack(54.0, 6.8, 12.0, 6.0, 6.0, 2.5);                                                // audio
        b.top((21.8, 36.8), (25.5, 40.5), (0.0, 2.4), Cut::No);                                // SoC
        b.top((38.6, 50.0), (27.0, 39.0), (0.0, 1.2), Cut::No);                                // RAM
        b.top((66.0, 87.6), (38.1, 53.4), (0.0, 13.5), Cut::Side(Dir::Xp));                    // Ethernet
        b.top((69.4, 87.1), (2.3, 15.7), (0.0, 16.0), Cut::Side(Dir::Xp));                     // USB 2
        b.top((69.4, 87.1), (20.3, 33.7), (0.0, 16.0), Cut::Side(Dir::Xp));                    // USB 3
    } else {
        b.top((6.6, 14.6), (-1.0, 4.6), (0.0, 3.0), Cut::Side(Dir::Ym));                       // micro USB
        b.top((24.5, 39.5), (-1.4, 10.1), (0.0, 6.5), Cut::Side(Dir::Ym));                     // HDMI
        b.top((43.8, 46.2), (1.5, 23.5), (0.0, 5.5), Cut::No);                                 // camera
        b.jack(53.5, 6.8, 12.0, 6.0, 6.0, 2.5);                                                // audio
        b.top((20.0, 34.0), (24.4, 38.4), (0.0, 1.2), Cut::No);                                // SoC
        b.top((65.5, 87.1), (2.3, 18.2), (0.0, 13.5), Cut::Side(Dir::Xp));                     // Ethernet
        b.top((69.0, 87.1), (22.3, 35.7), (0.0, 16.0), Cut::Side(Dir::Xp));                    // USB
        b.top((69.0, 87.1), (40.3, 53.7), (0.0, 16.0), Cut::Side(Dir::Xp));                    // USB
    }
    b.top((1.4, 3.8), (17.0, 39.5), (0.0, 5.5), Cut::No);                                      // display
    b.under((-2.4, 12.0), (22.0, 34.0), 1.6, Cut::Side(Dir::Xm));                              // microSD
    if pins == "up" {
        b.header(8.37, &[51.23, 53.77], 20, true);
    }
    b
}

/// Raspberry Pi Zero / Zero W / Zero 2 W (Raspberry Pi's drawing: 65 x 30, same connectors).
fn pi_zero(model: &str, pins: &str) -> Board {
    let mut b = Board::new(rrect(65.0, 30.0, 3.0, 32.5, 15.0, None), 1.4);
    b.mounts = vec![(3.5, 3.5, 2.7), (61.5, 3.5, 2.7), (3.5, 26.5, 2.7), (61.5, 26.5, 2.7)];
    b.top((6.8, 18.0), (-0.5, 7.0), (0.0, 3.3), Cut::Side(Dir::Ym));                           // mini HDMI
    b.top((37.4, 45.4), (-1.0, 4.6), (0.0, 2.6), Cut::Side(Dir::Ym));                          // micro USB (data)
    b.top((50.0, 58.0), (-1.0, 4.6), (0.0, 2.6), Cut::Side(Dir::Ym));                          // micro USB (power)
    b.top((61.4, 65.6), (7.4, 23.4), (0.0, 1.2), Cut::Side(Dir::Xp));                          // camera
    b.top((-2.0, 13.0), (10.9, 23.0), (0.0, 1.4), Cut::Side(Dir::Xm));                         // microSD
    b.top((19.9, 34.9), (6.4, 21.6), (0.0, 1.2), Cut::No);                                     // SoC
    if model != "zero" {
        b.top((37.8, 49.8), (7.8, 19.8), (0.0, 1.6), Cut::No);                                 // wireless
    }
    if pins == "up" {
        b.header(8.37, &[25.23, 27.77], 20, true);
    }
    b
}

/// Seeed ReSpeaker 2-Mics Pi HAT: Zero-sized (65 x 30, the Pi's holes), the socket underneath;
/// the parts' places are read off Seeed's board drawing, so approximate.
fn respeaker_2mic() -> Board {
    let mut b = Board::new(rrect(65.0, 30.0, 3.0, 32.5, 15.0, None), 1.6);
    b.mounts = vec![(3.5, 3.5, 2.7), (61.5, 3.5, 2.7), (3.5, 26.5, 2.7), (61.5, 26.5, 2.7)];
    b.socket_under(8.37, &[25.23, 27.77], 20);
    b.round((2.75, 21.5), 1.4, (0.0, 1.0), Cut::Up);                                           // mic L
    b.round((60.8, 21.5), 1.4, (0.0, 1.0), Cut::Up);                                           // mic R
    for x in [26.5, 32.5, 38.5] {
        b.top((x - 1.1, x + 1.1), (18.9, 21.1), (0.0, 0.9), Cut::Up);                          // RGB LEDs
    }
    b.button((60.0, 13.0), (3.5, 3.5), 1.5, 1.0);                                              // button
    b.top((-1.0, 4.6), (9.7, 17.7), (0.0, 2.6), Cut::Side(Dir::Xm));                           // micro USB
    b.jack(53.0, 6.0, 11.0, 5.0, 5.0, 2.0);                                                    // headset jack
    b.top((57.5, 62.5), (5.6, 10.4), (0.0, 4.5), Cut::No);                                     // speaker JST
    b.top((6.4, 16.4), (-0.5, 5.5), (0.0, 5.0), Cut::Side(Dir::Ym));                           // Grove I2C
    b.top((20.4, 30.4), (-0.5, 5.5), (0.0, 5.0), Cut::Side(Dir::Ym));                          // Grove GPIO12
    b
}

// --- building ------------------------------------------------------------------------------------

fn block(c: [f64; 6]) -> Solid {
    let m = cube(c[1] - c[0], c[3] - c[2], c[5] - c[4]);
    let o = [(c[0] + c[1]) / 2.0, (c[2] + c[3]) / 2.0, (c[4] + c[5]) / 2.0];
    Solid::new(m.v.iter().map(|p| [p[0] + o[0], p[1] + o[1], p[2] + o[2]]).collect(), m.f, "")
}

fn rod_z(cx: f64, cy: f64, r: f64, z0: f64, z1: f64) -> Solid {
    let m = cylinder(r, z1 - z0, 32, None, "");
    Solid::new(m.v.iter().map(|p| [p[0] + cx, p[1] + cy, p[2] + (z0 + z1) / 2.0]).collect(), m.f, "")
}

/// A rod along y: z turned onto y (a proper rotation, so the faces keep their winding).
fn rod_y(cx: f64, cz: f64, r: f64, y0: f64, y1: f64) -> Solid {
    let m = cylinder(r, y1 - y0, 32, None, "");
    let map = |p: &P3| [p[0] + cx, p[2] + (y0 + y1) / 2.0, -p[1] + cz];
    Solid::new(m.v.iter().map(map).collect(), m.f, "")
}

fn solid(g: Geo) -> Solid {
    match g {
        Geo::Box(c) => block(c),
        Geo::CylZ(x, y, r, z0, z1) => rod_z(x, y, r, z0, z1),
        Geo::CylY(x, z, r, y0, y1) => rod_y(x, z, r, y0, y1),
    }
}

/// The part's cut-out: grown by `c` all round, carried `reach` past it.
fn cutter(p: &Part, c: f64, reach: f64) -> Option<Solid> {
    let g = match (p.cut, p.geo) {
        (Cut::No, _) => return None,
        (Cut::Side(d), Geo::Box([x0, x1, y0, y1, z0, z1])) => {
            let (x0, x1, y0, y1, z0, z1) = (x0 - c, x1 + c, y0 - c, y1 + c, z0 - c, z1 + c);
            Geo::Box(match d {
                Dir::Xm => [x0 - reach, x1, y0, y1, z0, z1],
                Dir::Xp => [x0, x1 + reach, y0, y1, z0, z1],
                Dir::Ym => [x0, x1, y0 - reach, y1, z0, z1],
                Dir::Yp => [x0, x1, y0, y1 + reach, z0, z1],
            })
        }
        (Cut::Side(d), Geo::CylY(x, z, r, y0, y1)) => {
            if d == Dir::Ym { Geo::CylY(x, z, r + c, y0 - reach, y1) } else { Geo::CylY(x, z, r + c, y0, y1 + reach) }
        }
        (Cut::Up, Geo::Box([x0, x1, y0, y1, z0, z1])) => Geo::Box([x0 - c, x1 + c, y0 - c, y1 + c, z0, z1 + reach]),
        (Cut::Up, Geo::CylZ(x, y, r, z0, z1)) => Geo::CylZ(x, y, r + c, z0, z1 + reach),
        (Cut::Window(a, b, d, e), g) => {
            let top = match g {
                Geo::Box(k) => k[5],
                Geo::CylZ(.., z1) => z1,
                Geo::CylY(_, z, r, ..) => z + r,
            };
            Geo::Box([a - c, b + c, d - c, e + c, top - 0.5, top + reach])
        }
        _ => return None,
    };
    Some(solid(g))
}

/// Solids joined into one (they may overlap); a single one as it is.
fn union(mut solids: Vec<Solid>, what: &str) -> Result<Solid, String> {
    if solids.len() == 1 {
        return Ok(solids.remove(0));
    }
    let first = solids.remove(0);
    boolean(&[first], &solids, Op::Union, true, "").map_err(|e| format!("{what}: {e}"))
}

fn build(b: &Board, v: &Values, name: &str) -> Result<Vec<Solid>, String> {
    let mut out = Vec::new();
    if v.b("board") {
        let holes: Vec<Ring> = b.mounts.iter().chain(&b.holes).map(|&(x, y, d)| circle(d / 2.0, x, y, None)).collect();
        let pcb = stack(&[(0.0, b.t, vec![shape(b.outline.clone(), holes)])], "")?;
        let mut all = vec![pcb];
        all.extend(b.parts.iter().map(|p| solid(p.geo)));
        let mut m = union(all, "the board")?;
        m.name = name.to_string();
        out.push(m);
    }
    if v.b("cutouts") {
        let (c, reach) = (v.f("clearance"), v.f("reach"));
        let cuts: Vec<Solid> = b.parts.iter().filter_map(|p| cutter(p, c, reach)).collect();
        if !cuts.is_empty() {
            let mut m = union(cuts, "the cut-outs")?;
            m.name = format!("{name} cut-outs");
            out.push(m);
        }
    }
    if v.b("standoffs") && !b.mounts.is_empty() {
        let (h, d, hole) = (v.f("standoff_height"), v.f("standoff_d"), v.f("standoff_hole"));
        if hole >= d {
            return Err("the standoffs' pilot hole must be narrower than the standoffs".into());
        }
        let posts: Vec<_> = b.mounts.iter().map(|&(x, y, _)| shape(circle(d / 2.0, x, y, None), vec![circle(hole / 2.0, x, y, None)])).collect();
        let mut m = stack(&[(-h, 0.0, posts)], "")?;
        m.name = format!("{name} standoffs");
        out.push(m);
    }
    if out.is_empty() {
        return Err("choose at least one of the board, its cut-outs or its standoffs".into());
    }
    Ok(out)
}

// --- the makers ----------------------------------------------------------------------------------

fn params(models: &[(&str, &str)], pins: Option<(&str, &[(&str, &str)])>, standoffs: bool) -> Vec<Param> {
    let mut p = Vec::new();
    if models.len() > 1 {
        p.push(Param::choice("model", "Model", models[0].0, models));
    }
    if let Some((default, choices)) = pins {
        p.push(Param::choice("pins", "Header pins", default, choices));
    }
    p.push(Param::flag("board", "Board", true).help("The module itself, to place in your design"));
    p.push(Param::flag("cutouts", "Cut-outs for an enclosure", false)
        .help("One more object, in the same place: subtract it from a case to open every port, the display window and the buttons"));
    p.push(Param::num("clearance", "Clearance", 0.3, 0.0, 3.0, 0.1).unit("mm").show(json!({"cutouts": [true]}))
        .help("How much bigger than each port the cut-outs are, all round"));
    p.push(Param::num("reach", "Cut-out reach", 10.0, 1.0, 50.0, 1.0).unit("mm").show(json!({"cutouts": [true]}))
        .help("How far the cut-outs reach past the ports and up from the buttons and display: at least through your wall"));
    if standoffs {
        p.push(Param::flag("standoffs", "Standoffs", false).help("Posts under the mounting holes, with a pilot hole for a screw"));
        p.push(Param::num("standoff_height", "Standoff height", 5.0, 1.0, 40.0, 0.5).unit("mm").show(json!({"standoffs": [true]})));
        p.push(Param::num("standoff_d", "Standoff diameter", 5.5, 3.0, 12.0, 0.5).unit("mm").show(json!({"standoffs": [true]})));
        p.push(Param::num("standoff_hole", "Pilot hole", 2.2, 0.0, 6.0, 0.1).unit("mm").show(json!({"standoffs": [true]}))
            .help("2.2 mm for an M2.5 screw to tap into; 0 for solid posts"));
    }
    p
}

const PINS_LORA: &[(&str, &str)] = &[("down", "Pins down"), ("up", "Pins up"), ("none", "None")];
const PINS_PI: &[(&str, &str)] = &[("up", "Fitted"), ("none", "None")];
const PINS_XIAO: &[(&str, &str)] = &[("none", "None"), ("down", "Pins down"), ("up", "Pins up")];

fn lora32(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let model = v.s("model");
    build(&heltec_lora32(model, v.s("pins")), v, if model == "v4" { "Heltec WiFi LoRa 32 V4" } else { "Heltec WiFi LoRa 32 V3" })
}

fn stick(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    build(&wireless_stick(v.s("pins")), v, "Heltec Wireless Stick V3")
}

fn xiao(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let model = v.s("model");
    build(&xiao_s3(model, v.s("pins")), v, if model == "sense" { "XIAO ESP32S3 Sense" } else { "XIAO ESP32S3" })
}

fn supermini(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    build(&c3_supermini(v.s("pins")), v, "ESP32-C3 SuperMini")
}

fn tdisplay(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    build(&t_display(v.s("pins")), v, "TTGO T-Display")
}

fn pi(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let model = v.s("model");
    build(&pi_b(model, v.s("pins")), v, if model == "pi4" { "Raspberry Pi 4 B" } else { "Raspberry Pi 3 B" })
}

fn zero(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    let model = v.s("model");
    let name = match model {
        "zero" => "Raspberry Pi Zero",
        "zero_w" => "Raspberry Pi Zero W",
        _ => "Raspberry Pi Zero 2 W",
    };
    build(&pi_zero(model, v.s("pins")), v, name)
}

fn respeaker(v: &Values, _: &Inputs) -> Result<Vec<Solid>, String> {
    build(&respeaker_2mic(), v, "ReSpeaker 2-Mics Pi HAT")
}

pub fn makers() -> Vec<Maker> {
    let m = |id, name, group, help, params, make| Maker::new(id, name, group, help, params, false, &[], make).module();
    vec![
        m("mod_lora32", "Heltec WiFi LoRa 32", "LoRa",
            "Heltec's ESP32-S3 + SX1262 board with the 0.96\" OLED (V3 or V4), from Heltec's dimension drawings.",
            params(&[("v3", "V3"), ("v4", "V4")], Some(("down", PINS_LORA)), false), lora32 as fn(&Values, &Inputs) -> Result<Vec<Solid>, String>),
        m("mod_stick", "Heltec Wireless Stick V3", "LoRa",
            "Heltec's long, narrow ESP32-S3 + SX1262 board with the 0.49\" OLED, from Heltec's dimension drawing.",
            params(&[], Some(("down", PINS_LORA)), false), stick),
        m("mod_c3_supermini", "ESP32-C3 SuperMini", "ESP32",
            "The tiny 22.5 x 18 mm ESP32-C3 board with USB-C, BOOT and RST buttons and a ceramic antenna, from a to-scale drawing.",
            params(&[], Some(("none", PINS_XIAO)), false), supermini),
        m("mod_tdisplay", "TTGO T-Display", "ESP32",
            "LilyGO's ESP32 board with the 1.14\" colour display, two buttons and a side reset. Positions scaled from LilyGO's photos: check against yours.",
            params(&[], Some(("none", PINS_XIAO)), false), tdisplay),
        m("mod_xiao_s3", "Seeed XIAO ESP32S3", "ESP32",
            "The thumb-sized ESP32-S3 board (or the Sense, with its camera board: approximate), from Seeed's dimension drawing.",
            params(&[("plain", "XIAO ESP32S3"), ("sense", "XIAO ESP32S3 Sense")], Some(("none", PINS_XIAO)), false), xiao),
        m("mod_pi_b", "Raspberry Pi 4 B / 3 B", "Raspberry Pi",
            "The 85 x 56 mm Raspberry Pi: the 4 B, or the 3 B / 3 B+ / 2 B / 1 B+ (one layout), from Raspberry Pi's mechanical drawings.",
            params(&[("pi4", "Pi 4 B"), ("pi3", "Pi 3 B / 3 B+ / 2 B / 1 B+")], Some(("up", PINS_PI)), true), pi),
        m("mod_pi_zero", "Raspberry Pi Zero", "Raspberry Pi",
            "The 65 x 30 mm Raspberry Pi Zero, Zero W or Zero 2 W, from Raspberry Pi's mechanical drawing.",
            params(&[("zero2w", "Zero 2 W"), ("zero_w", "Zero W"), ("zero", "Zero")], Some(("up", PINS_PI)), true), zero),
        m("mod_respeaker2", "ReSpeaker 2-Mics Pi HAT", "Audio",
            "Seeed's two-microphone HAT (Zero-sized): mics, RGB LEDs, button, headset jack, Grove ports. Positions read off Seeed's board drawing: check against yours.",
            params(&[], None, true), respeaker),
    ]
}
