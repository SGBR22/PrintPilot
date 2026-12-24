# Пути к инструментам Android для локальной сборки: `source scripts/android-env.sh`.
# В CI их задаёт сам workflow.
: "${ANDROID_HOME:=$HOME/Android/Sdk}"
: "${JAVA_HOME:=$(ls -d "$HOME"/Android/jdk/jdk-* 2>/dev/null | tail -1)}"
: "${NDK_HOME:=$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | tail -1)}"
if command -v cygpath >/dev/null; then
  ANDROID_HOME=$(cygpath -w "$ANDROID_HOME") JAVA_HOME=$(cygpath -w "$JAVA_HOME") NDK_HOME=$(cygpath -w "$NDK_HOME")
fi
export ANDROID_HOME JAVA_HOME NDK_HOME
