#!/bin/bash
# build.sh <android sdk> <output apk> : builds the scriptable keyboard with the SDK that builds the app
# and signs it with a throwaway key. It is a test tool and never part of the app.
set -euo pipefail
SDK=${1:?usage: build.sh <android sdk> <output apk>}; OUT=$(realpath -m "${2:?name the output apk}")
cd "$(dirname "$0")"; WORK=$(mktemp -d); trap 'rm -rf "$WORK"' EXIT
TOOLS=$(ls -d "$SDK"/build-tools/*/ | head -1); JAR=$(ls "$SDK"/platforms/*/android.jar | head -1); JDK=$SDK/openjdk/bin
mkdir "$WORK/classes" "$WORK/dex"
"$JDK/javac" -encoding UTF-8 -nowarn --release 11 -cp "$JAR" -d "$WORK/classes" src/dev/arco/probe/*.java
"$JDK/java" -cp "$TOOLS/lib/d8.jar" com.android.tools.r8.D8 --min-api 30 --lib "$JAR" --output "$WORK/dex" "$WORK"/classes/dev/arco/probe/*.class
"$TOOLS/aapt" package -f -M AndroidManifest.xml -S res -I "$JAR" -F "$WORK/unsigned.apk" "$WORK/dex"
"$TOOLS/zipalign" -f 4 "$WORK/unsigned.apk" "$WORK/aligned.apk"
"$JDK/keytool" -genkeypair -keystore "$WORK/key.jks" -storepass throwaway -alias probe -dname CN=probe -keyalg RSA -validity 1000 2> /dev/null
"$JDK/java" -jar "$TOOLS/lib/apksigner.jar" sign --ks "$WORK/key.jks" --ks-pass pass:throwaway --out "$OUT" "$WORK/aligned.apk"
echo "$OUT"
