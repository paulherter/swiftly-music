package de.paulherter.swiftly.music

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import de.paulherter.swiftly.music.tv.isTv

/** Takes the link of a scanned QR code and is gone before anything is drawn. The app comes to the front as it was, the music plays on ([Share.LinkWatcher]). */
class ShareLinkActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // A TV gets no link from a camera; whoever opens one there lands in the app.
        if (!isTv) intent?.dataString?.let { (application as MusicApplication).session.share.linkCame(it) }
        startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        finish()
    }
}
