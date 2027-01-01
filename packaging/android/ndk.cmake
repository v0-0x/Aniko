# Has what's built with CMake use the NDK, for the kind of device that
# `cargo.sh` builds for.
set(ANDROID_ABI $ENV{ANIKO_ANDROID_ABI})
set(ANDROID_PLATFORM android-$ENV{ANIKO_ANDROID_API})
include($ENV{ANDROID_NDK_HOME}/build/cmake/android.toolchain.cmake)
