package de.paulherter.swiftly.music

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import android.util.Log
import androidx.annotation.DrawableRes
import de.paulherter.swiftly.music.tv.isTv

/**
 * **The icon on the home screen follows the look** (the player's `AppIcons`): each is an `activity-alias` `.icon.<name>` in the manifest, and
 * exactly one is switched on. The pictures come from `tools/music-look-icons.py`.
 */
object AppIcons {
    class Icon(val name: String, @param:DrawableRes val tile: Int)

    private val standard = Icon("Standard", R.drawable.look_tile_original)
    val all = listOf(
        standard,
        Icon("LookHalloween", R.drawable.look_tile_halloween),
        Icon("LookWinter", R.drawable.look_tile_winter),
        Icon("LookNeonNight", R.drawable.look_tile_neonnight),
        Icon("LookGold", R.drawable.look_tile_gold),
        Icon("LookSilver", R.drawable.look_tile_silver),
        Icon("LookAurora", R.drawable.look_tile_aurora),
        Icon("LookSunset", R.drawable.look_tile_sunset),
        Icon("LookIce", R.drawable.look_tile_ice),
        Icon("LookEmber", R.drawable.look_tile_ember),
        Icon("LookEmerald", R.drawable.look_tile_emerald),
    )

    /** By the name the core has for it (`AppIcon-NeonNight` is `LookNeonNight`); the app's own for none. */
    fun of(iconName: String?): Icon {
        val name = iconName?.removePrefix("AppIcon-")?.let { if (it.startsWith("Look")) it else "Look$it" }
        return all.firstOrNull { it.name == name } ?: standard
    }

    /** Puts the icon of the worn look on the home screen; the launcher may take a moment. A TV has no other icons. */
    fun wear(context: Context, iconName: String?) {
        if (context.isTv) return
        val wanted = of(iconName)
        runCatching {
            val packages = context.packageManager
            fun state(icon: Icon) = packages.getComponentEnabledSetting(component(context, icon))
            fun isOn(icon: Icon) = state(icon).let { it == PackageManager.COMPONENT_ENABLED_STATE_ENABLED || it == PackageManager.COMPONENT_ENABLED_STATE_DEFAULT && icon === standard }
            if (all.filter(::isOn) == listOf(wanted)) return
            // The new one first: without any the app would be gone from the home screen.
            fun put(icon: Icon, on: Boolean) = packages.setComponentEnabledSetting(component(context, icon), when {
                on == (icon === standard) -> PackageManager.COMPONENT_ENABLED_STATE_DEFAULT
                on -> PackageManager.COMPONENT_ENABLED_STATE_ENABLED
                else -> PackageManager.COMPONENT_ENABLED_STATE_DISABLED
            }, PackageManager.DONT_KILL_APP)
            put(wanted, true)
            for (icon in all) if (icon !== wanted) put(icon, false)
        }.onFailure { Log.w("SwiftlyMusic", "the icon of the look: $it") }
    }

    internal fun component(context: Context, icon: Icon) = ComponentName(context.packageName, "de.paulherter.swiftly.music.icon.${icon.name}")
}
