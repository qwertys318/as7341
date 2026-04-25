//! AS7341 full demo for ESP32-C3.
//!
//! Covers every driver feature: device info, flicker detection, LED
//! control, gain sweep, integration time, and continuous spectral
//! monitoring with an ASCII bar chart.
//!
//! Wiring:
//!   SDA → GPIO1
//!   SCL → GPIO0
//!   VIN → 3.3 V
//!   GND → GND
//!
//! Build & flash:
//!   cd examples/esp32c3
//!   cargo run --release

#![no_std]
#![no_main]

use as7341::{As7341, Gain, ALL_GAINS};
use esp_backtrace as _;
use esp_hal::delay::Delay;
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::time::Rate;
use esp_println::{print, println};

const BAR_WIDTH: u16 = 24;

const LABELS: [&str; 10] = [
    "F1    415nm",
    "F2    445nm",
    "F3    480nm",
    "F4    515nm",
    "F5    555nm",
    "F6    590nm",
    "F7    630nm",
    "F8    680nm",
    "Clear      ",
    "NIR        ",
];

#[esp_hal::main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());

    let i2c = I2c::new(
        peripherals.I2C0,
        I2cConfig::default().with_frequency(Rate::from_khz(400)),
    )
    .unwrap()
    .with_sda(peripherals.GPIO1)
    .with_scl(peripherals.GPIO0);

    let delay = Delay::new();

    // USB serial needs a moment after boot.
    delay.delay_millis(2000);

    let mut sensor = As7341::new(i2c, delay);

    // ── Phase 1: Device info ─────────────────────────────────────────
    println!("========================================");
    println!("       AS7341 Spectral Sensor Demo");
    println!("========================================\n");

    match sensor.init() {
        Ok(()) => {}
        Err(e) => {
            println!("init failed: {:?}", e);
            println!("check wiring: SDA=GPIO1, SCL=GPIO0");
            loop {}
        }
    }
    println!("[device]  chip id = 0x{:02X}", sensor.device_id().unwrap());
    println!("[device]  defaults: ATIME=29, ASTEP=599, gain=8x");
    println!("[device]  integration time ~50 ms\n");

    // ── Phase 2: Flicker detection ───────────────────────────────────
    println!("--- Flicker Detection ---");
    for i in 0..3 {
        match sensor.detect_flicker() {
            Ok(Some(hz)) => println!("  attempt {}: {} Hz", i + 1, hz),
            Ok(None) => println!("  attempt {}: unknown", i + 1),
            Err(e) => println!("  attempt {}: error {:?}", i + 1, e),
        }
    }
    println!();

    // ── Phase 3: LED demo ────────────────────────────────────────────
    println!("--- LED Demo ---");

    sensor.set_gain(Gain::X8).unwrap();
    let ambient = sensor.read_all_channels().unwrap();
    println!("[ambient]  F1={} F3={} F6={} F8={} Clear={}",
        ambient.f1, ambient.f3, ambient.f6, ambient.f8, ambient.clear);

    // Ramp up.
    for ma in [4u16, 10, 25, 50] {
        sensor.set_led(true, ma).unwrap();
        println!("  LED on @ {} mA", ma);
    }

    // Read with LED on.
    let lit = sensor.read_all_channels().unwrap();
    println!("[LED 50mA] F1={} F3={} F6={} F8={} Clear={}",
        lit.f1, lit.f3, lit.f6, lit.f8, lit.clear);

    sensor.set_led(false, 0).unwrap();
    println!("  LED off\n");

    // ── Phase 4: Gain sweep ──────────────────────────────────────────
    println!("--- Gain Sweep (ATIME=29, ASTEP=599) ---");
    println!("{:>6} | {:>6} {:>6} {:>6} {:>6} {:>6}",
        "Gain", "F1", "F4", "F6", "F8", "Clear");
    println!("-------+--------------------------------------");

    for &g in &ALL_GAINS {
        sensor.set_gain(g).unwrap();
        match sensor.read_all_channels() {
            Ok(ch) => {
                let label = gain_label(g);
                println!("{:>6} | {:>6} {:>6} {:>6} {:>6} {:>6}",
                    label, ch.f1, ch.f4, ch.f6, ch.f8, ch.clear);
            }
            Err(e) => println!("{:?} | error: {:?}", g, e),
        }
    }
    println!();

    // ── Phase 5: Integration time demo ───────────────────────────────
    println!("--- Integration Time Demo (gain=8x) ---");
    sensor.set_gain(Gain::X8).unwrap();

    let configs: [(u8, u16, &str); 4] = [
        (0, 0, "~3 us"),
        (9, 99, "~2.8 ms"),
        (29, 599, "~50 ms"),
        (99, 999, "~278 ms"),
    ];

    println!("{:>10} | {:>6} {:>6} {:>6}", "Time", "F1", "F6", "Clear");
    println!("-----------+-----------------------");
    for (atime, astep, label) in configs {
        sensor.set_atime(atime).unwrap();
        sensor.set_astep(astep).unwrap();
        match sensor.read_all_channels() {
            Ok(ch) => {
                println!("{:>10} | {:>6} {:>6} {:>6}",
                    label, ch.f1, ch.f6, ch.clear);
            }
            Err(e) => println!("{:>10} | error: {:?}", label, e),
        }
    }
    println!();

    // Restore defaults for continuous monitoring.
    sensor.set_atime(29).unwrap();
    sensor.set_astep(599).unwrap();
    sensor.set_gain(Gain::X16).unwrap();

    // ── Phase 6: Continuous spectral monitor ─────────────────────────
    println!("--- Continuous Monitor (gain=16x, ~50 ms) ---");

    // Print 10 blank lines to reserve space, then save cursor position.
    for _ in 0..10 {
        println!();
    }

    loop {
        let ch = match sensor.read_all_channels() {
            Ok(ch) => ch,
            Err(e) => {
                println!("error: {:?}", e);
                continue;
            }
        };

        // Move cursor up 10 lines and to column 1.
        print!("\x1b[10F");

        let vals = ch.as_array();
        let max = vals.iter().copied().max().unwrap_or(1).max(1);

        for i in 0..10 {
            // \x1b[2K clears the entire current line (handles shrinking bars).
            print!("\x1b[2K{} ", LABELS[i]);

            let filled = ((vals[i] as u32) * (BAR_WIDTH as u32) / (max as u32)) as u16;
            for _ in 0..filled {
                print!("#");
            }
            for _ in filled..BAR_WIDTH {
                print!(".");
            }

            println!(" {:>5}", vals[i]);
        }
    }
}

fn gain_label(g: Gain) -> &'static str {
    match g {
        Gain::X0_5 => "0.5x",
        Gain::X1 => "1x",
        Gain::X2 => "2x",
        Gain::X4 => "4x",
        Gain::X8 => "8x",
        Gain::X16 => "16x",
        Gain::X32 => "32x",
        Gain::X64 => "64x",
        Gain::X128 => "128x",
        Gain::X256 => "256x",
        Gain::X512 => "512x",
    }
}

