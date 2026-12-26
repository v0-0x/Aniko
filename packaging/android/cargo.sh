#!/bin/bash
# Runs cargo for one kind of Android device, with the NDK in ANDROID_NDK_HOME:
#   cargo.sh arm64-v8a|armeabi-v7a|x86_64 COMMAND [ARGUMENTS]
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
abi=$1 command=$2
: "${ANDROID_NDK_HOME:?has to say where the NDK is}"
shift 2
# The oldest Android the app is for: 5.1.
export SABIKO_ANDROID_ABI=$abi SABIKO_ANDROID_API=22

case $abi in
    arm64-v8a) target=aarch64-linux-android clang=aarch64-linux-android ;;
    armeabi-v7a) target=armv7-linux-androideabi clang=armv7a-linux-androideabi ;;
    x86_64) target=x86_64-linux-android clang=x86_64-linux-android ;;
    *) echo "There's no app for $abi." >&2; exit 1 ;;
esac

# What reads AVIF pictures asks a 32-bit processor what it can with something
# that isn't settled in Rust yet: only this one crate may use such.
[ "$abi" = armeabi-v7a ] && export RUSTC_BOOTSTRAP=rav1d

tools=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64
name=${target//-/_}
clang=$tools/bin/$clang$SABIKO_ANDROID_API-clang
export "CARGO_TARGET_${name^^}_LINKER=$clang"
export "CC_$name=$clang" "CXX_$name=$clang++"
export "AR_$name=$tools/bin/llvm-ar" "RANLIB_$name=$tools/bin/llvm-ranlib"
export "CMAKE_TOOLCHAIN_FILE_$name=$here/ndk.cmake"
export "BINDGEN_EXTRA_CLANG_ARGS_$name=--sysroot=$tools/sysroot"
export LIBCLANG_PATH=${LIBCLANG_PATH:-$tools/lib}

exec cargo "$command" --target "$target" --bin sabiko-android --features android "$@"
