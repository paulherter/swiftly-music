# JNA and UniFFI reach these by name.
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-keep class de.paulherter.swiftly.music.core.** { *; }
-keepclasseswithmembernames class * { native <methods>; }
-dontwarn java.awt.**
# Annotations only, as in the player's rules.
-dontwarn javax.annotation.**
-dontwarn jdk.jfr.Description
-dontwarn jdk.jfr.Label
