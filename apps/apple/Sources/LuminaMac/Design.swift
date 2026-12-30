import SwiftUI

#if SWIFT_PACKAGE
    let resources = Bundle.module
#else
    let resources = Bundle.main
#endif

extension Color {
    init(hex: String) {
        let n = UInt64(hex.trimmingCharacters(in: CharacterSet(charactersIn: "#")), radix: 16) ?? 0
        self.init(
            .sRGB, red: Double(n >> 16 & 255) / 255, green: Double(n >> 8 & 255) / 255, blue: Double(n & 255) / 255
        )
    }
    static func tone(_ name: String) -> Color {
        Color(
            nsColor: NSColor(name: nil) { appearance in
                let mode = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? "dark" : "light"
                return NSColor(Color(hex: Palette.values[mode]![name]!))
            })
    }
}
enum Palette {
    static let values = try! JSONDecoder().decode(
        [String: [String: String]].self,
        from: Data(contentsOf: resources.url(forResource: "tokens", withExtension: "json")!))
}
struct Brand: View {
    let size: CGFloat
    var body: some View {
        HStack(spacing: 10) {
            Image(nsImage: NSImage(contentsOf: resources.url(forResource: "lumina", withExtension: "svg")!)!)
                .resizable().frame(width: size, height: size)
            Text("Lumina").font(.system(size: size * 0.78, weight: .semibold, design: .serif)).tracking(-1)
        }.foregroundStyle(Color.tone("ink"))
    }
}
struct Kicker: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View {
        Text(text.uppercased()).font(.system(size: 10, weight: .bold)).tracking(1.9).foregroundStyle(
            Color.tone("muted"))
    }
}
struct Primary: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.system(size: 13, weight: .semibold)).padding(.horizontal, 16).padding(
            .vertical, 10
        )
        .foregroundStyle(Color.tone("on_accent")).background(
            Color.tone("accent").opacity(configuration.isPressed ? 0.78 : 1), in: RoundedRectangle(cornerRadius: 8)
        )
    }
}
struct Coast: View {
    @Environment(\.colorScheme) var scheme
    var body: some View {
        Canvas { ctx, sz in
            let dark = scheme == .dark
            let w = sz.width
            let h = sz.height
            func col(_ day: String, _ night: String) -> Color { Color(hex: dark ? night : day) }
            let sky = [col("#B9D1CC", "#182B46"), col("#F5DDAD", "#536879"), col("#E4AB82", "#8E979B")]
            ctx.fill(
                Path(CGRect(origin: .zero, size: sz)),
                with: .linearGradient(.init(colors: sky), startPoint: .zero, endPoint: CGPoint(x: 0, y: h * 0.62)))
            func point(_ x: Double, _ y: Double) -> CGPoint { CGPoint(x: w * x, y: h * y) }
            func disc(_ x: Double, _ y: Double, _ radius: Double, _ c: Color) {
                let r = radius
                ctx.fill(
                    Path(ellipseIn: CGRect(x: w * x - r, y: h * y - r, width: r * 2, height: r * 2)),
                    with: .color(c))
            }
            func noise(_ n: Int) -> Double {
                let f = sin(Double(n) * 127.1 + 311.7) * 43758.5453
                return f - floor(f)
            }
            if dark {
                for i in 0..<57 {
                    disc(
                        noise(i), noise(i + 120) * 0.46, 0.45 + noise(i + 29) * 0.65,
                        .white.opacity(0.35 + noise(i + 31) * 0.5))
                }
            }
            let sun = col("#FFF0BD", "#F3E7C8")
            let r = min(w, h) * 0.082
            let center = point(0.68, 0.34)
            ctx.fill(
                Path(CGRect(origin: .zero, size: sz)),
                with: .radialGradient(
                    .init(colors: [sun.opacity(dark ? 0.23 : 0.4), sun.opacity(0)]),
                    center: center, startRadius: 0, endRadius: 3 * r))
            if dark {
                let moon = Path(ellipseIn: .init(x: center.x - r, y: center.y - r, width: 2 * r, height: 2 * r))
                let shade = Path(
                    ellipseIn: .init(
                        x: center.x - 1.3 * r, y: center.y - 1.25 * r, width: 1.85 * r, height: 1.85 * r))
                ctx.fill(moon.subtracting(shade), with: .color(sun))
            } else {
                disc(0.68, 0.34, r, sun)
                // Three gulls high over the inlet.
                for (x, y, scale) in [(0.24, 0.25, 1.0), (0.31, 0.21, 0.62), (0.35, 0.27, 0.45)] {
                    var gull = Path()
                    gull.move(to: point(x - 0.026 * scale, y - 0.009 * scale))
                    gull.addQuadCurve(to: point(x, y), control: point(x - 0.012 * scale, y - 0.012 * scale))
                    gull.addQuadCurve(
                        to: point(x + 0.026 * scale, y - 0.014 * scale),
                        control: point(x + 0.009 * scale, y - 0.015 * scale))
                    ctx.stroke(gull, with: .color(Color(hex: "#465C59").opacity(0.72)), lineWidth: 0.9 * scale)
                }
            }
            let sea = CGRect(x: 0, y: h * 0.53, width: w, height: h * 0.47)
            ctx.fill(
                Path(sea),
                with: .linearGradient(
                    .init(colors: [
                        col("#F2C497", "#8E9FA4"), col("#93B3A8", "#4E717C"), col("#4D827F", "#264752"),
                    ]), startPoint: point(0, 0.53), endPoint: point(0, 1)))
            for i in 0..<78 {
                let depth = noise(99 + i) * 0.46
                let d = (noise(211 + i) - 0.5) * (0.035 + depth * 0.30)
                let len = 0.007 + noise(300 + i) * (0.034 + depth * 0.07)
                var glint = Path()
                glint.move(to: point(0.68 + d - len * 0.5, 0.531 + depth))
                glint.addLine(to: point(0.68 + d + len * 0.5, 0.531 + depth))
                ctx.stroke(
                    glint, with: .color(sun.opacity(0.8 - depth * 1.4)), lineWidth: 0.45 + noise(500 + i) * 1.0)
            }
            for i in 0..<165 {
                let y = noise(i + 21) * 0.48
                let x = noise(i + 111)
                let near = abs(x - 0.68) < 0.025 + y * 0.27
                var p = Path()
                p.move(to: point(x, y + 0.535))
                p.addLine(to: point(x + noise(i + 11) * (near ? 0.07 : 0.045) + 0.005, y + 0.535))
                ctx.stroke(
                    p, with: .color((near ? sun : Color.white).opacity(near ? 0.64 : 0.2)),
                    lineWidth: near ? 1.25 : 0.55)
            }
            func land(_ points: [(Double, Double)], _ floor: Double, _ c: Color) {
                var p = Path()
                p.move(to: point(points[0].0, floor))
                p.addLine(to: point(points[0].0, points[0].1))
                for i in 1..<points.count {
                    let a = points[i - 1]
                    let b = points[i]
                    p.addQuadCurve(to: point((a.0 + b.0) / 2, (a.1 + b.1) / 2), control: point(a.0, a.1))
                }
                p.addLine(to: point(points.last!.0, points.last!.1))
                p.addLine(to: point(points.last!.0, floor))
                p.closeSubpath()
                ctx.fill(
                    p,
                    with: .linearGradient(
                        .init(colors: [c, c.opacity(0.89)]), startPoint: point(0, points[0].1),
                        endPoint: point(0, floor)))
            }
            land(
                [
                    (-0.1, 0.35), (0.07, 0.38), (0.17, 0.395), (0.24, 0.46), (0.36, 0.47), (0.43, 0.518),
                    (0.52, 0.539),
                ], 0.54, col("#A8A998", "#657789"))
            land(
                [(0.73, 0.55), (0.78, 0.516), (0.84, 0.505), (0.91, 0.46), (1.1, 0.39)], 0.55,
                col("#A3A89A", "#62778A"))
            land(
                [
                    (-0.1, 0.4), (0.02, 0.425), (0.09, 0.44), (0.13, 0.48), (0.23, 0.496), (0.28, 0.54),
                    (0.38, 0.567), (0.43, 0.58), (0.405, 0.584), (0.32, 0.587), (0.25, 0.599), (0.19, 0.601),
                    (0.06, 0.625), (-0.1, 0.69),
                ], 0.56, col("#687F78", "#3E596B"))
            land(
                [
                    (1.1, 0.49), (0.96, 0.53), (0.91, 0.56), (0.90, 0.586), (0.84, 0.6), (0.78, 0.632),
                    (0.7, 0.645), (0.85, 0.666), (1.1, 0.653),
                ], 0.64, col("#66827B", "#3A5765"))
            land(
                [
                    (-0.05, 0.61), (0.05, 0.64), (0.13, 0.68), (0.15, 0.73), (0.23, 0.748), (0.28, 0.77),
                    (0.35, 0.774), (0.37, 0.792), (0.425, 0.809), (0.395, 0.82), (0.30, 0.835), (0.16, 0.856),
                    (-0.05, 0.91),
                ], 0.78, col("#466C60", "#284853"))
            land(
                [(-0.05, 0.84), (0.05, 0.88), (0.18, 0.90), (0.25, 0.94), (0.43, 0.95), (0.53, 1.03)], 1.04,
                col("#254F47", "#152F39"))
            for i in 0..<50 {
                let x = noise(i + 23) * 0.18
                let y = 0.88 + x * 0.33 + noise(i + 5) * 0.022
                let t = noise(i + 9) * 0.052 + 0.012
                var p = Path()
                p.move(to: point(x - 0.007, y))
                p.addLine(to: point(x, y - t))
                p.addLine(to: point(x + 0.008, y))
                p.closeSubpath()
                ctx.fill(p, with: .color(col("#254F47", "#152F39")))
            }
        }.accessibilityHidden(true)
    }
}
