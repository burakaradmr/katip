# Keep Tauri plugin classes, command methods, callbacks, and Jackson-deserialized args under R8.
-keep class com.numan.notes.RecorderPlugin { *; }
-keep class com.numan.notes.SaveToDownloadsArgs { *; }
-keep class com.numan.notes.RecorderService { *; }
-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod