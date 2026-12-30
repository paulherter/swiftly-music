import SwiftlyDesign
import SwiftUI

/// **What happens when the song changes: the new fades over the old at its place, nothing moves.** Used for the cover, the
/// title and artist, and the ground; `animation` is the role each of them takes (Reduce Motion: the short fade).
///
/// `opaque`: the new content covers its place completely (a picture, the ground). The old then stays fully underneath until
/// the new one is complete, so it is never see-through in between. Text and a missing cover are not opaque: there the old
/// one leaves while the new one comes.
struct SongFade<Value: Equatable, Content: View>: View {
    private let value: Value
    private let alignment: Alignment
    private let animation: Animation
    private let opaque: (Value) -> Bool
    private let content: (Value) -> Content

    /// The contents on top of each other, the newest last. Songs skipped faster than one fade are several running fades,
    /// each at its own share; a layer goes only when the one above it covers it completely, so nothing ever jumps.
    @State private var layers: [Layer]

    private struct Layer: Identifiable {
        let id: Int
        let value: Value
        var shown: Double
    }

    /// More layers than fades of one song skip each: only then the lowest goes early.
    private static var most: Int { 6 }   // token-lint: allow number of running fades

    init(value: Value, alignment: Alignment = .center, animation: Animation = SwiftlyMotion.select,
         opaque: @escaping (Value) -> Bool = { _ in true }, @ViewBuilder content: @escaping (Value) -> Content) {
        self.value = value
        self.alignment = alignment
        self.animation = animation
        self.opaque = opaque
        self.content = content
        _layers = State(initialValue: [Layer(id: 0, value: value, shown: 1)])
    }

    var body: some View {
        ZStack(alignment: alignment) {
            ForEach(layers) { layer in
                content(layer.value)
                    .opacity(share(of: layer))
                    .accessibilityHidden(layer.id != layers.last?.id)
                    .onAppear { rise(layer.id) }
            }
        }
        .onChange(of: value) { _, new in
            var plain = Transaction(animation: nil)
            plain.disablesAnimations = true
            withTransaction(plain) {
                layers.append(Layer(id: (layers.last?.id ?? 0) + 1, value: new, shown: 0))
                if layers.count > Self.most { layers.removeFirst() }
            }
        }
    }

    /// Its own share, and less as see-through content comes over it.
    private func share(of layer: Layer) -> Double {
        layers.reversed().prefix { $0.id != layer.id }.reduce(layer.shown) { opaque($1.value) ? $0 : $0 * (1 - $1.shown) }
    }

    /// Fades a new layer in, from the frame it stands in for the first time; complete, it takes the ones below away.
    private func rise(_ id: Int) {
        guard let i = layers.firstIndex(where: { $0.id == id }), layers[i].shown < 1 else { return }
        withAnimation(Theme.motionReduced ? SwiftlyMotion.reducedFade : animation) {
            layers[i].shown = 1
        } completion: {
            layers.removeAll { $0.id < id }
        }
    }
}
