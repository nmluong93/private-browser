# Readable crash reports from the phone's own log; the code is public.
-dontobfuscate

# Native code looks these up by name.
-keep class org.mozilla.** { *; }
-keep class com.sun.jna.** { *; }
-keep class * extends com.sun.jna.** { *; }
-keep class uniffi.** { *; }

# Only on desktop Java, or optional in GeckoView.
-dontwarn java.awt.**
-dontwarn java.beans.**

# GeckoView writes the address of every page, private ones too, to the
# system log at debug level, with no setting to stop it.
-assumenosideeffects class android.util.Log {
    public static int v(...);
    public static int d(...);
    public static int i(...);
}
