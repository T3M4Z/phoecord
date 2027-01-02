package de.robv.android.xposed;

import de.robv.android.xposed.callbacks.XC_LoadPackage.LoadPackageParam;

/** Compile-only: the framework on the phone has the real one. */
public interface IXposedHookLoadPackage {
    void handleLoadPackage(LoadPackageParam param) throws Throwable;
}
