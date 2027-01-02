package de.robv.android.xposed;

/** Compile-only: the framework on the phone has the real one. */
public interface IXposedHookZygoteInit {
    final class StartupParam {
        public String modulePath;
    }

    void initZygote(StartupParam param) throws Throwable;
}
