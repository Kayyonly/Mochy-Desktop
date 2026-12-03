// how a blur radius becomes passes, the resolution to work at and the gaussian kernel to run there

// the kernel has room for this many bilinear pairs a side, each one reading two texels
pub(crate) const MAX_PAIRS: usize = 48;

// past this many pixels of sigma the kernel no longer fits, so the blur drops another resolution step
const MAX_SIGMA: f32 = 22.0;

// box downsampling already blurs by about this much (in variance, at the smaller size), so the kernel adds less
const DOWNSAMPLE_VARIANCE: f32 = 1.0 / 12.0;

// android's radius-to-sigma, so every radius from the phone app means the same blur here
pub(crate) fn sigma_for(radius: f32) -> f32 {
    0.57735 * radius + 0.5
}

// how far past its edge a blur of this radius still pulls in colour
pub(crate) fn reach(radius: f32) -> f32 {
    if radius <= 0.5 {
        return 0.0;
    }
    (3.0 * sigma_for(radius)).ceil() + 2.0
}

// nyquist safe downscale steps, a wide gaussian has almost no energy past pi/k so shrinking earlier cuts gpu work 4 to 8 times with the same softness
pub(crate) fn glass_downscale(radius: f32, low: bool) -> u32 {
    match radius {
        r if r >= 56.0 => 8,
        r if low && r >= 24.0 => 8,
        r if r >= 24.0 => 4,
        r if low && r >= 10.0 => 4,
        r if r >= 10.0 => 2,
        r if low && r >= 2.0 => 2,
        _ => 1,
    }
}

// how sharp blurs are worked out, ultra low is the cheap blocky steps and each level up shrinks half as much for four times the gpu work
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlurQuality {
    #[default]
    UltraLow = 0,
    Low = 1,
    High = 2,
}

impl BlurQuality {
    // the shrink step this quality works at, given the one ultra low would use
    pub(crate) fn finer(self, k: u32) -> u32 {
        (k >> self as u32).max(1)
    }
}

// the resolution step for a plain blur, starting from glass_downscale and stepping further if sigma still outgrows the kernel
pub(crate) fn downscale_for(radius: f32, quality: BlurQuality) -> u32 {
    let mut k = quality.finer(glass_downscale(radius, false));
    while sigma_for(radius) / k as f32 > MAX_SIGMA && k < 16 {
        k *= 2;
    }
    k
}

// sigma left for the kernel once the picture has been shrunk by k
pub(crate) fn kernel_sigma(sigma: f32, k: f32, downsampled: bool) -> f32 {
    let at_size = sigma / k;
    let already = if downsampled { DOWNSAMPLE_VARIANCE } else { 0.0 };
    (at_size * at_size - already).max(0.0).sqrt()
}

// android's blur cache steps radii like this so an animating blur doesn't build a new kernel every frame
pub(crate) fn quantize(radius: f32) -> f32 {
    let step = match radius {
        r if r <= 16.0 => 0.5,
        r if r <= 32.0 => 1.0,
        r if r <= 64.0 => 2.0,
        _ => 4.0,
    };
    (radius / step).round().max(1.0) * step
}

pub(crate) struct Kernel {
    pub center: f32,
    pub pairs: [[f32; 2]; MAX_PAIRS],
    pub count: usize,
}

// a normalised gaussian folded into pairs, two neighbouring taps become one bilinear read at their weighted middle
pub(crate) fn gaussian(sigma: f32) -> Kernel {
    let n = ((sigma * 3.0).ceil() as usize).clamp(1, MAX_PAIRS * 2);
    let mut weights = [0.0f32; MAX_PAIRS * 2 + 2];
    let two_sigma_sq = 2.0 * sigma.max(0.01) * sigma.max(0.01);
    for (i, w) in weights.iter_mut().enumerate().take(n + 1) {
        *w = (-((i * i) as f32) / two_sigma_sq).exp();
    }
    let total = weights[0] + 2.0 * weights[1..=n].iter().sum::<f32>();

    let mut kernel = Kernel { center: weights[0] / total, pairs: [[0.0; 2]; MAX_PAIRS], count: 0 };
    let mut i = 1;
    while i <= n && kernel.count < MAX_PAIRS {
        let a = weights[i];
        let b = if i < n { weights[i + 1] } else { 0.0 };
        let sum = a + b;
        if sum > 0.0 {
            let offset = (i as f32 * a + (i + 1) as f32 * b) / sum;
            kernel.pairs[kernel.count] = [offset, sum / total];
            kernel.count += 1;
        }
        i += 2;
    }
    kernel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_weights_add_up_to_one() {
        for sigma in [0.6, 1.5, 4.0, 11.0, 21.0] {
            let k = gaussian(sigma);
            let total = k.center + 2.0 * k.pairs[..k.count].iter().map(|p| p[1]).sum::<f32>();
            assert!((total - 1.0).abs() < 1e-4, "sigma {sigma} sums to {total}");
        }
    }

    #[test]
    fn wide_blurs_drop_resolution() {
        let q = BlurQuality::UltraLow;
        assert_eq!(downscale_for(8.0, q), 1);
        assert_eq!(downscale_for(16.0, q), 2);
        assert_eq!(downscale_for(32.0, q), 4);
        assert_eq!(downscale_for(64.0, q), 8);
        assert!(sigma_for(400.0) / downscale_for(400.0, q) as f32 <= MAX_SIGMA);
    }

    #[test]
    fn higher_quality_shrinks_less_but_still_fits_the_kernel() {
        assert_eq!(downscale_for(64.0, BlurQuality::Low), 4);
        assert_eq!(downscale_for(64.0, BlurQuality::High), 2);
        assert_eq!(downscale_for(16.0, BlurQuality::High), 1);
        assert!(sigma_for(400.0) / downscale_for(400.0, BlurQuality::High) as f32 <= MAX_SIGMA);
    }
}
