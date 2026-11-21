# JNA + binding UniFFI dipanggil lewat refleksi/native
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class uniffi.goshell_core.** { *; }
-dontwarn java.awt.**
