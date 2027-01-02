package de.robv.android.xposed.callbacks;

/** Compile-only: the framework on the phone has the real one. */
public final class XC_LoadPackage {
    public static final class LoadPackageParam {
        public String packageName;
        public String processName;
    }
}
