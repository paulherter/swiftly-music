import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// The app's short note under the clock when a device did not react, is gone, or its queue could not be loaded.
/// The core only names the case and the device; the words are the host's. It goes away by itself, like every toast.
struct ConnectNoticeBar: View {
    let connect: ConnectModel

    var body: some View {
        ZStack {
            if let notice = connect.notice {
                let words = Self.words(notice)
                SwiftlyToast(text: words, placement: .top, close: { connect.dismissNotice() })
                    .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
                    .id(words)
            }
        }
        .animation(Motion.noticeEase, value: connect.notice)
    }

    static func words(_ notice: ConnectNotice) -> String {
        switch notice {
        case .notResponding(let device): String(localized: "\(device) antwortet nicht.")
        case .playsHere(let device): String(localized: "\(device) antwortet nicht. Die Musik spielt hier.")
        case .goneQueueReady(let device): String(localized: "\(device) ist weg. Die Musik wartet hier.")
        case .queueNotLoaded(let device): String(localized: "Die Warteschlange von \(device) ging nicht auf.")
        case .takenOver(let device): String(localized: "Auf \(device) läuft jetzt etwas anderes. Deine Musik wartet hier.")
        case .serverNotReachable(let device): String(localized: "\(device) kommt nicht an deinen Server.")
        case .nothingToPlay(let device): String(localized: "Spiel zuerst etwas, dann geht es auf \(device) weiter.")
        case .sonosNotPossible(let device): String(localized: "Mit dieser Anmeldung geht \(device) nicht.")
        }
    }
}

/// What the user's own downloads have to say (no room, waits for Wi-Fi, a song stays because an album needs it), on the page
/// where the button was tapped: the core keeps one sentence for the whole app, no page's own view carries it.
struct DownloadNoticeBar: View {
    let downloads: SmartDownloadsModel

    var body: some View {
        ZStack {
            if let notice = downloads.view.notice {
                SwiftlyToast(text: notice, placement: .top, close: { downloads.dismissNotice() })
                    .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
                    .accessibilityIdentifier("download-notice")
                    .id(notice)
            }
        }
        .animation(Motion.noticeEase, value: downloads.view.notice)
    }
}

/// Holds another top note back while a device notice stands: both hang under the clock, and only one shows at a time. The
/// note comes after it, with its full time. Reads the notice in a body of its own, not in the root's.
struct AfterConnectNotice<Content: View>: View {
    let connect: ConnectModel?
    @ViewBuilder let content: () -> Content

    var body: some View {
        ZStack {
            if connect?.notice == nil { content() }
        }
        .animation(Motion.noticeEase, value: connect?.notice)
    }
}
