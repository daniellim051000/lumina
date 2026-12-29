// The same palette drives the web and native apps. Check the actual composited text pairings.
use serde_json::Value;
fn luminance(hex: &str) -> f64 {
    [0.2126, 0.7152, 0.0722]
        .iter()
        .enumerate()
        .map(|(index, weight)| {
            let start = index * 2 + 1;
            let channel =
                f64::from(u8::from_str_radix(&hex[start..start + 2], 16).unwrap()) / 255.0;
            weight
                * if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
        })
        .sum()
}
#[test]
fn normal_text_meets_aa_contrast_on_its_surfaces() {
    let palette: Value = serde_json::from_str(include_str!("../../../design/tokens.json")).unwrap();
    for mode in ["light", "dark"] {
        let value = |key: &str| luminance(palette[mode][key].as_str().unwrap());
        let verify = |text: &str, bg: &str| {
            let (a, b) = (value(text), value(bg));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(ratio >= 4.5, "{mode} {text} on {bg}: {ratio:.2} to 1");
        };
        for surface in ["canvas", "surface", "sidebar", "raised"] {
            for ink in ["ink", "muted", "accent", "coral", "amber", "iris", "sky"] {
                verify(ink, surface);
            }
        }
        verify("on_accent", "accent");
        verify("soft_ink", "selected");
    }
}
