//! The LSM6DS3TR-C accelerometer/gyroscope soldered on the XIAO itself,
//! on its own I2C bus: I2C2, SCL = PB3, SDA = PB4. `13-imu-level` walks
//! through the registers used here one by one.

use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;

/// The IMU's I2C address
const ADDRESS: u8 = 0x6A;

// Registers (LSM6DS3TR-C datasheet, section 9)
const WHO_AM_I: u8 = 0x0F; // always reads 0x6A on this chip
const CTRL1_XL: u8 = 0x10; // accelerometer speed and range
const CTRL2_G: u8 = 0x11; // gyroscope speed and range
const CTRL3_C: u8 = 0x12; // general settings
const OUT_TEMP_L: u8 = 0x20; // 2 bytes: temperature
const OUTX_L_G: u8 = 0x22; // 6 bytes: X, Y, Z rotation rate
const OUTX_L_XL: u8 = 0x28; // 6 bytes: X, Y, Z acceleration

/// At ±2 g, one count is 0.061 thousandths of a g
const G_PER_COUNT: f32 = 0.061 / 1000.0;

/// At ±250 °/s, one count is 8.75 thousandths of a degree per second
const DPS_PER_COUNT: f32 = 8.75 / 1000.0;

/// How many readings per second the accelerometer or gyroscope takes
#[derive(Clone, Copy)]
pub enum Rate {
    Hz12_5 = 1,
    Hz26 = 2,
    Hz52 = 3,
    Hz104 = 4,
    Hz208 = 5,
    Hz416 = 6,
}

pub struct Imu {
    i2c: I2c<'static, Blocking, i2c::Master>,
}

impl Imu {
    /// Take I2C2 on PB3/PB4, check the IMU is there, and set it up so
    /// multi-byte readings arrive whole. Both sensors start off; turn them
    /// on with [`Imu::enable_accelerometer`] and [`Imu::enable_gyroscope`].
    pub fn new(i2c: I2c<'static, Blocking, i2c::Master>) -> Self {
        // Workaround for a bug in Embassy's chip data at our pinned
        // revision: it says PB3/PB4 reach I2C2 through "alternate function"
        // 0, but ST's pin tables say AF9. With the wrong number the I2C2
        // signals never reach the pins and every transfer times out.
        // Embassy has already set the pins up as open-drain
        // alternate-function pins, so just correct the function number.
        embassy_stm32::pac::GPIOB.afr(0).modify(|w| {
            w.set_afr(3, 9);
            w.set_afr(4, 9);
        });

        let mut imu = Self { i2c };
        let id = imu.read_reg(WHO_AM_I);
        assert_eq!(id, 0x6A, "unexpected IMU at 0x6A on I2C2 (PB3/PB4)");

        // CTRL3_C = 0x44: BDU (bit 6) stops a reading from changing halfway
        // through a multi-byte read; IF_INC (bit 2) makes the register
        // address step on by itself, so one read gets X, Y and Z together.
        imu.write_reg(CTRL3_C, 0x44);
        imu
    }

    /// Turn the accelerometer on, with a range of ±2 g
    pub fn enable_accelerometer(&mut self, rate: Rate) {
        // Bits 7-4: rate. Bits 3-2 = 00: ±2 g.
        self.write_reg(CTRL1_XL, (rate as u8) << 4);
    }

    /// Turn the gyroscope on, with a range of ±250 °/s
    pub fn enable_gyroscope(&mut self, rate: Rate) {
        // Bits 7-4: rate. Bits 3-2 = 00: ±250 °/s.
        self.write_reg(CTRL2_G, (rate as u8) << 4);
    }

    /// Acceleration in g along the chip's own X, Y and Z axes. Lying flat
    /// and still, that's about (0, 0, 1): gravity pulls along Z.
    pub fn acceleration(&mut self) -> [f32; 3] {
        self.read_axes(OUTX_L_XL)
            .map(|count| count as f32 * G_PER_COUNT)
    }

    /// How far the board tilts, in g, as it sits on the expansion board
    /// with the OLED upright: x is positive tilting right, y is positive
    /// tilting down (towards you). The chip is turned on the board, so this
    /// is its Y axis for x and its X axis for y.
    pub fn tilt(&mut self) -> (f32, f32) {
        let [x, y, _z] = self.acceleration();
        (y, x)
    }

    /// Rotation rate in degrees per second around the chip's X, Y and Z
    /// axes. Z is the one for turning the board flat on a table.
    pub fn rotation_rate(&mut self) -> [f32; 3] {
        self.read_axes(OUTX_L_G)
            .map(|count| count as f32 * DPS_PER_COUNT)
    }

    /// The IMU chip's own temperature: a signed 16-bit number where 0 means
    /// 25 °C and every 256 counts is one degree. Only updates while the
    /// accelerometer or gyroscope is on.
    ///
    /// It isn't calibrated: the datasheet allows it to be off by up to
    /// ±15 °C (this board reads about 9 °C indoors). Fine for watching
    /// changes, not for absolute readings.
    pub fn temperature(&mut self) -> f32 {
        let mut bytes = [0u8; 2];
        self.read(OUT_TEMP_L, &mut bytes);
        25.0 + i16::from_le_bytes(bytes) as f32 / 256.0
    }

    /// Read one register
    pub fn read_reg(&mut self, reg: u8) -> u8 {
        let mut value = [0u8; 1];
        self.read(reg, &mut value);
        value[0]
    }

    /// Write one register
    pub fn write_reg(&mut self, reg: u8, value: u8) {
        self.i2c
            .blocking_write(ADDRESS, &[reg, value])
            .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
    }

    /// Three signed 16-bit numbers, low byte first, starting at `first`
    fn read_axes(&mut self, first: u8) -> [i16; 3] {
        let mut raw = [0u8; 6];
        self.read(first, &mut raw);
        [0, 2, 4].map(|i| i16::from_le_bytes([raw[i], raw[i + 1]]))
    }

    fn read(&mut self, first: u8, buf: &mut [u8]) {
        self.i2c
            .blocking_write_read(ADDRESS, &[first], buf)
            .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
    }
}
