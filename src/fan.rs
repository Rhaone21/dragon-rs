//! Fan profiles and the rules that keep them safe.
//!
//! A custom duty can only be equal to or higher than the stock duty, so no profile can cool
//! less than the firmware does by default. The temperature thresholds are never changed.

use serde::{Deserialize, Serialize};

use crate::{
    decode::FanCurve,
    device::{devices_writable, PowerMode},
};

pub const MAX_DUTY: u8 = 100;

/// Stock curves read from this laptop on 2026-12-24 in the Balanced power mode.
/// Eco loads the same ones.
pub const STOCK_CPU: FanCurve =
    FanCurve { temps: [50, 57, 64, 71, 78, 85], duties: [0, 40, 48, 56, 64, 72, 80] };
/// The CPU curve that the firmware loads in the Sport and Extreme power modes. Read from this
/// laptop on 2026-12-25; the GPU curve stays the same.
pub const SPORT_CPU: FanCurve =
    FanCurve { temps: [50, 56, 62, 70, 75, 80], duties: [0, 45, 55, 65, 75, 85, 95] };
pub const STOCK_GPU: FanCurve =
    FanCurve { temps: [55, 60, 65, 70, 75, 80], duties: [0, 46, 54, 62, 70, 80, 90] };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fan {
    Cpu,
    Gpu,
}

impl Fan {
    pub const ALL: [Self; 2] = [Self::Cpu, Self::Gpu];

    pub fn stock(self) -> &'static FanCurve {
        match self {
            Self::Cpu => &STOCK_CPU,
            Self::Gpu => &STOCK_GPU,
        }
    }

    /// The factory curve with these thresholds. The firmware loads another CPU curve when the
    /// power mode changes, a few seconds later, so the thresholds tell which one is loaded.
    pub fn factory(self, temps: &[u8; 6]) -> Option<&'static FanCurve> {
        let curves: &[&'static FanCurve] = match self {
            Self::Cpu => &[&STOCK_CPU, &SPORT_CPU],
            Self::Gpu => &[&STOCK_GPU],
        };
        curves.iter().copied().find(|curve| curve.temps == *temps)
    }
}

/// Fan duties in percent; see `FanCurve::duties` for the meaning of each position.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub cpu: [u8; 7],
    pub gpu: [u8; 7],
}

impl Profile {
    pub const STOCK: Self = Self { cpu: STOCK_CPU.duties, gpu: STOCK_GPU.duties };

    /// The stock curve raised by `extra` percent, up to the maximum. The first step stays at
    /// its stock value, so the fans can still stop while the laptop is cool.
    pub fn boosted(extra: u8) -> Self {
        let raise = |mut duties: [u8; 7]| {
            for duty in &mut duties[1..] {
                *duty = duty.saturating_add(extra).min(MAX_DUTY);
            }
            duties
        };
        Self { cpu: raise(STOCK_CPU.duties), gpu: raise(STOCK_GPU.duties) }
    }

    /// The higher duty of both profiles at every step.
    pub fn or_stronger(&self, other: &Self) -> Self {
        let higher = |a: [u8; 7], b: [u8; 7]| std::array::from_fn(|step| a[step].max(b[step]));
        Self { cpu: higher(self.cpu, other.cpu), gpu: higher(self.gpu, other.gpu) }
    }

    pub fn duties(&self, fan: Fan) -> &[u8; 7] {
        match fan {
            Fan::Cpu => &self.cpu,
            Fan::Gpu => &self.gpu,
        }
    }

    /// The duties to use on a factory curve: the profile, but never below that curve.
    pub fn duties_on(&self, fan: Fan, factory: &FanCurve) -> [u8; 7] {
        let duties = self.duties(fan);
        std::array::from_fn(|step| duties[step].max(factory.duties[step]))
    }

    /// Changes one duty and drags its neighbours along, so the curve stays valid.
    pub fn set(&mut self, fan: Fan, step: usize, duty: u8) {
        let stock = fan.stock().duties;
        let duty = duty.clamp(stock[step], MAX_DUTY);
        let duties = match fan {
            Fan::Cpu => &mut self.cpu,
            Fan::Gpu => &mut self.gpu,
        };
        duties[step] = duty;
        for lower in &mut duties[..step] {
            *lower = (*lower).min(duty);
        }
        for higher in &mut duties[step + 1..] {
            *higher = (*higher).max(duty);
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        for fan in Fan::ALL {
            let duties = self.duties(fan);
            for (step, duty) in duties.iter().enumerate() {
                if !Register::Duty(fan, step).allows(*duty) {
                    return Err(format!("{fan:?} duty {step} is out of range: {duty}%"));
                }
            }
            if !duties.is_sorted() {
                return Err(format!("{fan:?} duties must not decrease"));
            }
        }
        Ok(())
    }
}

/// The only firmware values that may be written through WMI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Register {
    Duty(Fan, usize),
    Mode,
    Power,
    Devices,
}

impl Register {
    pub fn allows(self, value: u8) -> bool {
        match self {
            Self::Duty(fan, step) => {
                fan.stock().duties.get(step).is_some_and(|stock| (*stock..=MAX_DUTY).contains(&value))
            }
            // Bit 6 has no verified meaning in combination with bit 7, so it stays clear.
            Self::Mode => value & 0x40 == 0,
            Self::Power => PowerMode::from_raw(value).is_some(),
            Self::Devices => devices_writable(value),
        }
    }
}

/// The fan mode byte with the custom curve on or off; the low six bits are kept.
pub fn mode_with_custom(mode: u8, custom: bool) -> u8 {
    mode & 0x3F | if custom { 0x80 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_and_presets_are_valid() {
        for profile in [Profile::STOCK, Profile::boosted(15), Profile::boosted(100)] {
            assert_eq!(profile.validate(), Ok(()));
        }
        assert_eq!(Profile::boosted(15).cpu, [0, 55, 63, 71, 79, 87, 95]);
        assert_eq!(Profile::boosted(100).gpu, [0, 100, 100, 100, 100, 100, 100]);
    }

    #[test]
    fn rejects_weaker_excessive_and_decreasing_curves() {
        let with = |step: usize, duty| {
            let mut profile = Profile::STOCK;
            profile.cpu[step] = duty;
            profile.validate()
        };
        assert!(with(6, 79).is_err());
        assert!(with(6, 101).is_err());
        assert!(with(1, 90).is_err());
    }

    #[test]
    fn editing_keeps_the_curve_valid() {
        let mut profile = Profile::STOCK;
        profile.set(Fan::Cpu, 2, 70);
        assert_eq!(profile.cpu, [0, 40, 70, 70, 70, 72, 80]);
        profile.set(Fan::Cpu, 4, 10);
        assert_eq!(profile.cpu, [0, 40, 64, 64, 64, 72, 80]);
        profile.set(Fan::Gpu, 0, 255);
        assert_eq!(profile.gpu, [100; 7]);
        assert_eq!(profile.validate(), Ok(()));
    }

    #[test]
    fn every_edit_is_valid() {
        for fan in Fan::ALL {
            for start in [Profile::STOCK, Profile::boosted(15), Profile::boosted(100)] {
                for step in 0..7 {
                    for duty in 0..=u8::MAX {
                        let mut profile = start.clone();
                        profile.set(fan, step, duty);
                        assert_eq!(profile.validate(), Ok(()), "{fan:?} {step} {duty}");
                    }
                }
            }
        }
    }

    #[test]
    fn mode_bits_match_the_notes() {
        assert_eq!(mode_with_custom(13, true), 141);
        assert_eq!(mode_with_custom(141, false), 13);
        assert_eq!(mode_with_custom(0xCD, true), 141);
        assert!(!Register::Mode.allows(0x4D));
    }
}
