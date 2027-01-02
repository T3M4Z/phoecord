package dev.phoecord.lsposed;

import de.robv.android.xposed.IXposedHookLoadPackage;
import de.robv.android.xposed.IXposedHookZygoteInit;
import de.robv.android.xposed.XposedBridge;
import de.robv.android.xposed.callbacks.XC_LoadPackage.LoadPackageParam;

/** Loads PhoeCord's libpcl.so into Discord's main process, and into nothing else. */
public final class Module implements IXposedHookZygoteInit, IXposedHookLoadPackage {
    private static final String TARGET = "com.discord";
    private static String apk;

    @Override
    public void initZygote(StartupParam param) {
        apk = param.modulePath;
    }

    @Override
    public void handleLoadPackage(LoadPackageParam param) {
        if (!TARGET.equals(param.packageName) || !TARGET.equals(param.processName)) {
            return;
        }
        try {
            // Stored and page-aligned in our APK, so the linker maps it from there.
            System.load(apk + "!/lib/arm64-v8a/libpcl.so");
        } catch (Throwable e) {
            XposedBridge.log("PhoeCord: libpcl.so did not load: " + e);
        }
    }
}
