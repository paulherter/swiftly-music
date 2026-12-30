package de.paulherter.swiftly.music

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.shared.translated

/** Dark modules on a white card with the code's own quiet border. What it says is generic: some addresses hold a secret. */
@Composable
internal fun QrCode(address: String, size: Dp, inset: Dp = SwiftlyTokens.Spacing.lg.dp, corner: Dp = SwiftlyTokens.Radius.card.dp) {
    val matrix = remember(address) {
        runCatching { QRCodeWriter().encode(address, BarcodeFormat.QR_CODE, 0, 0, mapOf(EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M, EncodeHintType.MARGIN to 0)) }.getOrNull()
    } ?: return
    val spoken = translated("QR-Code")
    Box(Modifier.size(size + inset * 2).clip(smoothRoundedShape(corner)).background(Color.White).semantics { contentDescription = spoken; role = Role.Image }, contentAlignment = Alignment.Center) {
        Canvas(Modifier.size(size)) {
            val cell = this.size.width / matrix.width
            // A little larger than a module, so no light shows between two.
            for (y in 0 until matrix.height) for (x in 0 until matrix.width) if (matrix[x, y]) drawRect(Color.Black, Offset(x * cell, y * cell), Size(cell + 0.5f, cell + 0.5f))
        }
    }
}
