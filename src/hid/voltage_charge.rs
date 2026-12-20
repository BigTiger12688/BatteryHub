//! Compensate for the step in measured voltage when a charger is attached.
//! The calibration values below are from upstream voltage_charge.h, GPL-3.0.
use super::Device;
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

const RISING_MV: [i32; 262] = [
    3444, 3532, 3590, 3635, 3670, 3700, 3726, 3749, 3770, 3789, 3806, 3822, 3836, 3850, 3862, 3874,
    3885, 3895, 3903, 3910, 3915, 3918, 3921, 3923, 3925, 3926, 3928, 3929, 3931, 3932, 3934, 3935,
    3937, 3939, 3940, 3942, 3944, 3946, 3948, 3949, 3951, 3953, 3955, 3957, 3959, 3961, 3963, 3965,
    3967, 3969, 3971, 3973, 3975, 3976, 3978, 3980, 3982, 3983, 3985, 3987, 3989, 3990, 3992, 3993,
    3995, 3996, 3998, 4000, 4001, 4002, 4004, 4005, 4006, 4008, 4009, 4010, 4011, 4012, 4013, 4014,
    4015, 4016, 4017, 4018, 4019, 4020, 4021, 4022, 4023, 4024, 4025, 4026, 4027, 4028, 4029, 4030,
    4031, 4032, 4033, 4034, 4035, 4036, 4037, 4038, 4039, 4040, 4041, 4042, 4043, 4044, 4045, 4046,
    4047, 4048, 4049, 4050, 4051, 4052, 4053, 4054, 4055, 4056, 4057, 4058, 4059, 4060, 4061, 4062,
    4063, 4064, 4065, 4066, 4067, 4068, 4069, 4070, 4071, 4072, 4073, 4074, 4075, 4076, 4077, 4078,
    4079, 4080, 4081, 4082, 4083, 4084, 4085, 4086, 4087, 4089, 4090, 4091, 4092, 4093, 4094, 4096,
    4097, 4098, 4099, 4100, 4102, 4103, 4104, 4105, 4106, 4108, 4109, 4110, 4112, 4113, 4114, 4115,
    4117, 4118, 4119, 4121, 4122, 4123, 4125, 4126, 4128, 4129, 4130, 4132, 4133, 4135, 4136, 4138,
    4139, 4141, 4142, 4144, 4145, 4147, 4148, 4150, 4151, 4153, 4154, 4156, 4158, 4159, 4161, 4163,
    4164, 4166, 4168, 4169, 4171, 4173, 4175, 4176, 4178, 4180, 4182, 4184, 4185, 4187, 4189, 4191,
    4193, 4195, 4197, 4199, 4201, 4202, 4204, 4206, 4208, 4210, 4212, 4214, 4216, 4218, 4220, 4222,
    4224, 4226, 4228, 4230, 4232, 4234, 4236, 4238, 4241, 4243, 4245, 4248, 4250, 4253, 4255, 4258,
    4261, 4263, 4266, 4269, 4272, 4275,
];
const RISING_TENTHS: [i32; 262] = [
    2, 5, 7, 10, 13, 15, 18, 21, 24, 27, 29, 32, 35, 38, 41, 44, 47, 50, 53, 55, 58, 61, 64, 67,
    70, 73, 76, 79, 82, 85, 88, 91, 94, 97, 100, 103, 106, 108, 111, 114, 117, 120, 123, 126, 129,
    132, 135, 138, 141, 144, 147, 150, 153, 156, 159, 162, 165, 168, 171, 174, 177, 180, 183, 186,
    189, 192, 195, 198, 201, 204, 207, 210, 213, 216, 219, 222, 225, 228, 231, 234, 237, 240, 246,
    249, 252, 258, 261, 267, 270, 276, 282, 285, 291, 297, 303, 309, 315, 318, 324, 331, 337, 340,
    346, 352, 358, 361, 367, 370, 376, 382, 385, 388, 394, 397, 403, 406, 409, 415, 418, 422, 428,
    431, 434, 437, 440, 443, 449, 452, 455, 458, 461, 464, 467, 470, 473, 476, 479, 482, 485, 489,
    492, 495, 498, 501, 504, 507, 510, 513, 516, 519, 522, 525, 528, 531, 534, 538, 541, 544, 547,
    550, 553, 556, 559, 562, 565, 568, 571, 574, 577, 580, 584, 587, 590, 593, 596, 599, 602, 605,
    608, 611, 614, 617, 621, 624, 627, 630, 633, 636, 639, 642, 645, 648, 651, 655, 658, 661, 664,
    667, 670, 673, 676, 679, 682, 686, 689, 692, 695, 698, 701, 704, 707, 711, 714, 717, 720, 723,
    726, 729, 732, 736, 739, 742, 745, 748, 751, 754, 758, 761, 764, 767, 770, 773, 777, 780, 783,
    786, 789, 792, 795, 799, 802, 805, 808, 811, 814, 818, 821, 824, 827, 830, 834, 837, 840, 843,
    846, 849, 853, 856, 859, 862, 865, 869,
];
const TOPPING_MV: [i32; 29] = [
    4273, 4271, 4264, 4263, 4262, 4257, 4254, 4250, 4249, 4247, 4242, 4241, 4238, 4234, 4232, 4227,
    4225, 4224, 4223, 4222, 4219, 4218, 4214, 4212, 4211, 4210, 4209, 4207, 4206,
];
const TOPPING_TENTHS: [i32; 29] = [
    872, 878, 886, 889, 892, 902, 905, 909, 914, 918, 925, 933, 935, 943, 950, 958, 959, 965, 966,
    968, 976, 981, 982, 986, 990, 993, 997, 998, 1000,
];

fn interpolate<const N: usize>(mv: i32, volts: &[i32; N], tenths: &[i32; N]) -> i32 {
    let rising = volts[0] < volts[N - 1];
    let i = volts.partition_point(|&v| if rising { v < mv } else { v > mv });
    match i {
        0 => tenths[0],
        end if end == N => tenths[N - 1],
        _ => {
            tenths[i - 1]
                + (tenths[i] - tenths[i - 1]) * (mv - volts[i - 1]) / (volts[i] - volts[i - 1])
        }
    }
}

#[derive(Default)]
struct State {
    idle: Option<(Instant, i32)>,
    charging_since: Option<Instant>,
    previous: Option<(Instant, f64)>,
    peak: i32,
    disconnected: Option<(Instant, i32)>,
}

impl State {
    fn adjust(&mut self, now: Instant, charging: bool, pct: i32, mv: i32, prox: bool) -> i32 {
        if !charging {
            self.charging_since = None;
            if let Some((_, previous)) = self.previous.take() {
                self.disconnected = Some((now, previous.round() as i32));
            }
            let level = match self.disconnected {
                Some((start, previous))
                    if now.duration_since(start) < Duration::from_secs(1200) =>
                {
                    pct.min(previous)
                }
                _ => {
                    self.disconnected = None;
                    pct
                }
            };
            self.idle = Some((now, level));
            return level;
        }
        self.disconnected = None;
        let idle = self
            .idle
            .filter(|(t, _)| now.duration_since(*t) <= Duration::from_secs(12 * 3600));
        let start = *self.charging_since.get_or_insert_with(|| {
            self.previous = idle.map(|(t, v)| (t, f64::from(v)));
            self.peak = 0;
            now
        });
        let target = if prox {
            self.peak = self.peak.max(mv);
            let tenths = if self.peak >= 4255 && self.peak - mv >= 6 {
                interpolate(mv, &TOPPING_MV, &TOPPING_TENTHS)
            } else {
                interpolate(mv, &RISING_MV, &RISING_TENTHS)
            };
            f64::from(tenths) / 10.0
        } else if let Some((_, idle)) = idle {
            (f64::from(idle) + now.duration_since(start).as_secs_f64() * 35.0 / 3600.0)
                .min(f64::from(pct))
        } else {
            f64::from(pct)
        };
        // Accumulate fractional progress before rounding for display.
        let level = self.previous.map_or(target, |(t, previous)| {
            target.clamp(
                previous,
                previous + now.duration_since(t).as_secs_f64() / 60.0,
            )
        });
        self.previous = Some((now, level));
        level.round() as i32
    }
}

pub(super) fn apply(d: &mut Device, pid: u16) {
    static STATES: Mutex<BTreeMap<String, State>> = Mutex::new(BTreeMap::new());
    if d.millivolts <= 0 || !(0..=100).contains(&d.percent) {
        return;
    }
    if let Ok(mut states) = STATES.lock() {
        let now = Instant::now();
        states.retain(|_, s| {
            s.previous
                .map(|p| p.0)
                .or(s.idle.map(|p| p.0))
                .is_some_and(|t| now.duration_since(t).as_secs() <= 12 * 3600)
        });
        d.percent = states.entry(d.key.clone()).or_default().adjust(
            now,
            d.charging,
            d.percent,
            d.millivolts,
            matches!(pid, 0x0AAA | 0x0ABA),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_rise_and_top_off() {
        let start = Instant::now();
        let mut st = State::default();
        assert_eq!(st.adjust(start, true, 85, 4000, true), 20);
        let t = start + Duration::from_secs(7200);
        assert_eq!(st.adjust(t, true, 100, 4275, true), 87);
        assert_eq!(
            st.adjust(t + Duration::from_secs(3600), true, 100, 4206, true),
            100
        );
    }
    #[test]
    fn charger_increases_slowly_then_relaxes() {
        let start = Instant::now();
        let mut st = State::default();
        let after = |s| start + Duration::from_secs(s);
        assert_eq!(st.adjust(start, false, 36, 3800, false), 36);
        assert_eq!(st.adjust(after(1), true, 90, 4100, false), 36);
        assert_eq!(st.adjust(after(3601), true, 95, 4150, false), 71);
        assert_eq!(st.adjust(after(3602), false, 90, 4100, false), 71);
        assert_eq!(st.adjust(after(4802), false, 75, 3930, false), 75);
    }
}
