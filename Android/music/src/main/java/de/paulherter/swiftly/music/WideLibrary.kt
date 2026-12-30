package de.paulherter.swiftly.music

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshotFlow
import de.paulherter.swiftly.music.core.LibraryIntent
import de.paulherter.swiftly.music.core.LibrarySort
import de.paulherter.swiftly.music.core.LibraryView
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/**
 * **The sidebar's own library** (iOS `WideLibrary`): a second model beside the one of the library page. Capsule and order live in the model,
 * so neither ever changes the other's.
 */
@Composable
internal fun rememberSideLibrary(session: MusicSession): PageModel<LibraryView, LibraryIntent> {
    val library = remember(session, session.active?.key) { SideLibrary(session) }
    LaunchedEffect(library) {
        library.start(session.online)
        launch { library.model.keepCurrent() }
        // The session tells only its own library what changes; this one hears it here.
        fun follow(what: () -> Any?, intent: () -> LibraryIntent) = launch { snapshotFlow(what).drop(1).collect { library.model.send(intent()) } }
        follow({ session.online }) { LibraryIntent.SetOnline(session.online) }
        follow({ session.settings.downloadedOnly }) { LibraryIntent.DownloadedOnlyChanged }
        follow({ session.smart.songsDone to session.smart.usedBytes }) { LibraryIntent.DownloadsChanged }
        follow({ session.requests.view.libraryChanges }) { LibraryIntent.Refresh }
    }
    return library.model
}

private class SideLibrary(session: MusicSession) {
    private val vm = session.core.libraryVm(session.locale, session.player)
    val model = PageModel<LibraryView, LibraryIntent>(vm::view, vm::send, vm::changed)
    private var started = false

    fun start(online: Boolean) {
        if (started) return
        started = true
        vm.send(LibraryIntent.SetOnline(online))
        vm.send(LibraryIntent.Load)
        // The first look is "Zuletzt" (added and played, mixed), as in the library page.
        if (vm.view().sort == LibrarySort.RECENTLY_PLAYED) vm.send(LibraryIntent.SetSort(LibrarySort.RECENT))
    }
}
