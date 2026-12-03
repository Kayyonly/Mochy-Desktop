// the phone's progressive blur bands, up to three stretches each drawn at the resolution its own radius needs

use super::blur::{glass_downscale, BlurQuality};

// band edges land on whole pixels at every resolution (up to k=8), so neighbouring bands line up where they meet
const BAND_GRID: f32 = 8.0;

// the pre-blur against the taps' spacing, for blurs too wide for progressive.wgsl to keep its taps 2 px apart
const PRE_BLUR_OF_SIGMA: f32 = 0.15;

// up to this sigma (band pixels) the shader's taps stay close together, so no pre-blur softens the band's sharp end
const MAX_TAP_SIGMA: f32 = 32.0;

pub(crate) const MAX_BANDS: usize = 3;

// steps line up with glass_downscale, a sharp k=1 at the crisp edge, k=2 through the middle, and k=8 for wide blurs (k=4 if moderate)
const STEP_RADII: [f32; 3] = [10.0, 24.0, 56.0];

// one stretch along the blur in pixels from the sharp end, shown over start to end and read over capture so no tap runs out of picture
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Band {
    pub k: u32,
    pub start: f32,
    pub end: f32,
    pub capture_start: f32,
    pub capture_end: f32,
    pub pre_sigma: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct BandPlan {
    pub bands: [Band; MAX_BANDS],
    pub count: usize,
}

impl BandPlan {
    pub fn new(length: f32, radius: f32, ramp: f32, low: bool, quality: BlurQuality) -> Self {
        let mut plan = BandPlan::default();
        let ramp_length = (ramp * length).max(1.0);
        let radius_at = |a: f32| {
            let t = (a / ramp_length).clamp(0.0, 1.0);
            radius * t * t
        };
        let reach = |r: f32, k: u32, pre_sigma: f32| {
            let sigma = 0.57735 * r / k as f32 + 0.5;
            (3.0 * sigma + 3.0 * pre_sigma + 1.0) * k as f32
        };

        // where the resolution steps up, from glass_downscale itself so both always agree
        let mut starts = [0.0f32; MAX_BANDS];
        let mut ks = [1u32; MAX_BANDS];
        plan.count = 1;
        // low quality draws the whole ramp at the resolution its strongest end needs, one capture and a softer start
        ks[0] = quality.finer(glass_downscale(if low { radius } else { 0.0 }, low));
        if !low {
            // wide blurs (radius >= 56) step k=1 -> k=2 -> k=8 at r=6 and r=28 so the heavy end runs at 1/64 pixels with ~7 taps
            if radius >= 56.0 {
                for (step, k) in [(6.0f32, 2u32), (28.0f32, 8u32)] {
                    if plan.count == MAX_BANDS || step >= radius {
                        break;
                    }
                    let k = quality.finer(k);
                    if k == ks[plan.count - 1] {
                        continue;
                    }
                    let at = (ramp_length * (step / radius).sqrt() / BAND_GRID).round() * BAND_GRID;
                    if at <= starts[plan.count - 1] || at >= length {
                        continue;
                    }
                    starts[plan.count] = at;
                    ks[plan.count] = k;
                    plan.count += 1;
                }
            } else {
                for &step in &STEP_RADII {
                    if plan.count == MAX_BANDS || step >= radius {
                        break;
                    }
                    let k = quality.finer(glass_downscale(step, low));
                    if k == ks[plan.count - 1] {
                        continue;
                    }
                    let at = (ramp_length * (step / radius).sqrt() / BAND_GRID).round() * BAND_GRID;
                    if at <= starts[plan.count - 1] || at >= length {
                        continue;
                    }
                    starts[plan.count] = at;
                    ks[plan.count] = k;
                    plan.count += 1;
                }
            }
        }

        for i in 0..plan.count {
            let k = ks[i];
            let start = starts[i];
            let end = if i + 1 < plan.count { starts[i + 1] } else { length };
            let strongest = 0.57735 * radius_at(end) / k as f32 + 0.5;
            let pre_sigma = if strongest > MAX_TAP_SIGMA { strongest * PRE_BLUR_OF_SIGMA } else { 0.0 };
            let (mut before, mut after) = (0.0f32, 0.0f32);
            for j in 0..=16 {
                let a = start + (end - start) * j as f32 / 16.0;
                let r = reach(radius_at(a), k, pre_sigma);
                before = before.max(r - (a - start));
                after = after.max(a + r - end);
            }
            plan.bands[i] = Band {
                k,
                start,
                end,
                capture_start: ((start - before) / BAND_GRID).floor().max(0.0) * BAND_GRID,
                capture_end: (((end + after) / BAND_GRID).ceil() * BAND_GRID).min(length),
                pre_sigma,
            };
        }
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_cover_the_whole_length_in_order() {
        for quality in [BlurQuality::UltraLow, BlurQuality::Low, BlurQuality::High] {
            let plan = BandPlan::new(240.0, 64.0, 1.0, false, quality);
            assert!(plan.count >= 2);
            assert_eq!(plan.bands[0].start, 0.0);
            assert_eq!(plan.bands[plan.count - 1].end, 240.0);
            for pair in plan.bands[..plan.count].windows(2) {
                assert_eq!(pair[0].end, pair[1].start);
                assert!(pair[0].k < pair[1].k);
            }
        }
    }

    #[test]
    fn low_quality_is_one_band() {
        assert_eq!(BandPlan::new(240.0, 64.0, 1.0, true, BlurQuality::UltraLow).count, 1);
    }
}
