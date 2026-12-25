#!/usr/bin/env bash
# Сборка APK: scripts/android-build.sh [debug|release] [aarch64|x86_64|armv7]
#
# Обычно хватает `tauri android build`. Но на Windows без режима разработчика
# он не может создать символическую ссылку на библиотеку, хотя сама библиотека
# уже собрана. Тогда скрипт копирует её и доводит сборку через Gradle.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/android-env.sh
profile=${1:-debug} target=${2:-aarch64}
case $target in
  aarch64) triple=aarch64-linux-android abi=arm64-v8a flavor=Arm64 ;;
  x86_64) triple=x86_64-linux-android abi=x86_64 flavor=X86_64 ;;
  armv7) triple=armv7-linux-androideabi abi=armeabi-v7a flavor=Arm ;;
  *) echo "неизвестная архитектура: $target" >&2; exit 2 ;;
esac
variant=$([ "$profile" = release ] && echo Release || echo Debug)
flags=(--apk --ci --target "$target")
[ "$profile" = release ] || flags+=(--debug)
lib=target/$triple/$profile/libprintpilot_mobile_lib.so
android=mobile/src-tauri/gen/android

if ! (cd mobile && ../node_modules/.bin/tauri android build "${flags[@]}"); then
  # Библиотека от прошлой сборки не годится: ошибка была в самом коде.
  # cargo не трогает файл, если код не менялся, поэтому сверяемся с cargo ещё раз.
  [ -f "$lib" ] || exit 1
  case "$(uname -s)" in MINGW* | MSYS*) ;; *) exit 1 ;; esac
  (cd mobile && ../node_modules/.bin/tauri android build "${flags[@]}" 2>&1 || true) |
    grep -q "symbolic link" || exit 1
  mkdir -p "$android/app/src/main/jniLibs/$abi"
  cp "$lib" "$android/app/src/main/jniLibs/$abi/"
  (cd "$android" && ./gradlew --console=plain ":app:assemble$flavor$variant" -x ":app:rustBuild$flavor$variant")
fi
# Отладочная сборка кода не удаляет, поэтому такую поломку сканера видно только здесь.
if [ "$profile" = release ]; then
  # tauri кладёт отчёт в universalRelease, запасной путь через Gradle — в папку архитектуры.
  usage=$(ls -t "$android"/app/build/outputs/mapping/*Release/usage.txt 2>/dev/null | head -1 || true)
  [ -f "$usage" ] || { echo "нет отчёта R8: $usage" >&2; exit 1; }
  if lost=$(awk '/^[^ ].*:$/ { name = $0 } /void <init>\(\)$/ && name ~ /Registrar:$/ { print name }' "$usage") && [ -n "$lost" ]; then
    printf 'R8 удалил конструкторы, без них сканер закроет приложение:\n%s\n' "$lost" >&2
    exit 1
  fi
fi
find "$android/app/build/outputs/apk" -name '*.apk' -exec ls -la {} \;
