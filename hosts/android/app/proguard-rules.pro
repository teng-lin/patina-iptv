# JNI_OnLoad in NSH looks up these classes and methods by name. The
# default Android rules keep Java declarations of native methods.
-keep,allowoptimization class com.longbridge.nsh.TextLayouts {
    static *** prepare(...);
    static *** measure(...);
    static *** layout(...);
    static *** lines(...);
    static *** attachments(...);
    static *** hitTest(...);
    static *** caretRect(...);
    static *** rangeRects(...);
    static *** registerFont(...);
}
-keep,allowoptimization class com.longbridge.nsh.Net {
    static *** fetch(...);
    static *** send(...);
    static *** finish(...);
    static *** pause(...);
    static *** cancel(...);
}
-keep,allowoptimization class com.longbridge.nsh.Permissions {
    static *** states(...);
    static *** request(...);
}
-keep,allowoptimization class com.longbridge.nsh.Activities {
    static *** start(...);
    static *** canStart(...);
    static *** outputFile(...);
    static *** contentUri(...);
}
-keep,allowoptimization class com.longbridge.nsh.Picker {
    static *** probe(...);
    static *** encode(...);
}
-keep,allowoptimization class com.longbridge.nsh.NativeProxy {
    static *** create(...);
}
-keep,allowoptimization class com.longbridge.nsh.NativeReceiver {
    static *** register(...);
    static *** unregister(...);
}
-keep,allowoptimization class com.longbridge.nsh.NshView {
    void submit(byte[], java.lang.Object[], long);
    void reportError(java.lang.String);
    byte[] readAsset(java.lang.String);
    void requestJsFrame();
    void runMainThreadTasks();
    void keyboardSettled();
    android.view.View nativeView(int);
    android.app.Activity presentingActivity();
    void shaderFrame(int, java.nio.ByteBuffer, int, int, boolean, float);
    boolean[] shadersInSight(int[]);
    void appStopped();
    void hostMessage(java.lang.String, java.lang.String, long);
    void openUrlMessage(java.lang.String, long);
    void devStatus(java.lang.String);
    void devError(java.lang.String, java.lang.String, boolean);
    void usePackageAssets(java.lang.String);
}
-keepclassmembers,allowoptimization class com.longbridge.nsh.SelectableView {
    java.lang.String copiedText(int, int, int);
    int offsetAt(int, float, float);
}

# Only used when the native NSH dev feature is enabled in a profile build.
-keep,allowoptimization class com.longbridge.nsh.TestAgent {
    !private static <methods>;
}

# The Rust host keeps these classes through a JNI global reference and
# invokes these callbacks by name, without a Java caller.
-keepclassmembers,allowoptimization class com.hantekllc.iptvrs.host.NotificationSettings {
    static boolean open();
}

-keepclassmembers,allowoptimization class com.hantekllc.iptvrs.host.RecordingHost {
    static void setLanguage(java.lang.String);
    static void schedule(boolean);
    static void notifyFailed(int);
    static boolean standbyBlocksRecording();
}
-keepclassmembers,allowoptimization class com.hantekllc.iptvrs.host.ExternalPlayerHost {
    static boolean open(java.lang.String);
    static boolean available();
    static void released();
}
-keepclassmembers,allowoptimization class com.hantekllc.iptvrs.host.PlaylistDocuments {
    static int open(java.lang.String);
    static void release(java.lang.String);
    static java.lang.String held();
}

-keepclassmembers,allowoptimization class com.hantekllc.iptvrs.host.UpdateHost {
    static int prepare(long, long, boolean);
    static int begin(long);
    static boolean write(int, byte[]);
    static boolean finish(int);
    static int commit(int);
    static void abandon(int);
    static boolean openSettings();
    static int installState();
}
# UpdateHost loads the direct APK's installer by name.
-keep,allowoptimization class com.hantekllc.iptvrs.host.SessionInstaller {
    <init>();
}

-keepclassmembers,allowoptimization class com.hantekllc.iptvrs.host.CastHost {
    static android.net.wifi.WifiManager$MulticastLock multicast();
    static java.lang.String topology();
    static boolean start(long, java.lang.String, java.lang.String);
    static void release(long);
    static void playback(long, int, int);
    static byte[] loadCredential(java.lang.String);
    static void saveCredential(java.lang.String, byte[]);
    static void forgetCredential(java.lang.String);
}
