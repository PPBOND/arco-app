#!/usr/bin/env python3
"""Build the Makepad executable and assemble an iOS .app using the selected Xcode SDK."""

import argparse
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import sys
import tempfile


IOS = Path(__file__).resolve().parent
WORKSPACE = IOS.parent
APP = "arco-mobile"
MIN_IOS = "17.5"


def run(*args, capture=False, env=None):
    return subprocess.run(
        args, cwd=WORKSPACE, check=True, text=True,
        stdout=subprocess.PIPE if capture else None, env=env,
    ).stdout


def copy_resources(metadata, package, destination):
    # Makepad's crate:// references resolve to makepad/<crate_name>/resources in NSBundle.
    packages = {entry["id"]: entry for entry in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    pending = [package["id"]]
    visited = set()
    while pending:
        package_id = pending.pop()
        if package_id in visited:
            continue
        visited.add(package_id)
        entry = packages[package_id]
        resources = Path(entry["manifest_path"]).parent / "resources"
        if resources.is_dir():
            name = entry["name"].replace("-", "_")
            shutil.copytree(resources, destination / "makepad" / name / "resources")
        pending.extend(
            dep["pkg"] for dep in nodes[package_id]["deps"]
            if any(kind["kind"] is None for kind in dep["dep_kinds"])
        )


def assemble(metadata, package, executable, target, sdk, platform_name, bundle, staging):
    bundle.mkdir()
    shutil.copy2(executable, bundle / APP)
    copy_resources(metadata, package, bundle)
    # Phone bundles carry subsets of Makepad's Chinese and emoji fonts (see fonts.py).
    sys.path.insert(0, str(WORKSPACE))
    import fonts
    fonts.rewrite_dir(bundle / "makepad")
    shutil.copy2(WORKSPACE / "NOTICE", bundle)
    shutil.copy2(WORKSPACE.parent.parent / "LICENSE", bundle)
    shutil.copytree(WORKSPACE / "LICENSES", bundle / "LICENSES")
    # Every linked package and bundled font of this target, with its license.
    run(sys.executable, WORKSPACE / "notices.py", target, bundle / "THIRD_PARTY_NOTICES.txt")

    run("xcrun", "--sdk", sdk, "ibtool", "--compile", bundle / "LaunchScreen.storyboardc",
        IOS / "LaunchScreen.storyboard", "--minimum-deployment-target", MIN_IOS,
        "--target-device", "iphone")

    catalog = staging / "Assets.xcassets"
    shutil.copytree(IOS / catalog.name, catalog)
    icon = WORKSPACE.parent / "desktop/src-tauri/icons/ios/AppIcon-512@2x.png"
    shutil.copy2(icon, catalog / "AppIcon.appiconset/Arco.png")
    partial_plist = staging / "AppIcon.plist"
    run("xcrun", "--sdk", sdk, "actool", catalog, "--compile", bundle,
        "--platform", sdk, "--minimum-deployment-target", MIN_IOS,
        "--target-device", "iphone", "--app-icon", "AppIcon",
        "--output-partial-info-plist", partial_plist)

    # The interface is Chinese or English; system prompts such as the camera one follow.
    shutil.copytree(IOS / "zh-Hans.lproj", bundle / "zh-Hans.lproj")
    info = plistlib.loads((IOS / "Info.plist").read_bytes())
    info.update(plistlib.loads(partial_plist.read_bytes()))
    info.setdefault("CFBundleLocalizations", ["en", "zh-Hans"])
    info.update(CFBundleExecutable=APP, CFBundleShortVersionString=package["version"],
                CFBundleSupportedPlatforms=[platform_name], MinimumOSVersion=MIN_IOS)
    plist = bundle / "Info.plist"
    plist.write_bytes(plistlib.dumps(info))
    run("/usr/bin/plutil", "-lint", plist)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--device", action="store_true", help="build an unsigned arm64 device bundle")
    parser.add_argument("--simulator-target", choices=["aarch64-apple-ios-sim", "x86_64-apple-ios"],
                        help="simulator architecture; defaults to this Mac's")
    args = parser.parse_args()
    if platform.system() != "Darwin":
        parser.error("macOS and Xcode with the iOS SDK are required")

    if args.device:
        target, sdk, platform_name = "aarch64-apple-ios", "iphoneos", "iPhoneOS"
    else:
        simulator_targets = {"arm64": "aarch64-apple-ios-sim", "x86_64": "x86_64-apple-ios"}
        target = args.simulator_target or simulator_targets[platform.machine()]
        sdk, platform_name = "iphonesimulator", "iPhoneSimulator"
    if target == "aarch64-apple-ios-sim":
        # The pinned Makepad sets `apple_sim` for this target and then loads resources from the
        # crates' source folders, not from the bundle. The app works on this Mac only.
        print("note: aarch64-apple-ios-sim reads Makepad resources from this checkout; use "
              "--device or --simulator-target x86_64-apple-ios to check the bundled resources",
              file=sys.stderr)
    sdk_path = run("xcrun", "--sdk", sdk, "--show-sdk-path", capture=True).strip()
    env = {**os.environ, "SDKROOT": sdk_path, "IPHONEOS_DEPLOYMENT_TARGET": MIN_IOS}

    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1",
                              "--filter-platform", target, capture=True))
    package = next(entry for entry in metadata["packages"] if entry["name"] == APP)
    build_dir = Path(metadata["target_directory"]) / "arco-ios"
    run("cargo", "build", "--locked", "--release", "--target", target,
        "--target-dir", build_dir, "-p", APP, "--bin", APP, env=env)

    # Each run assembles a fresh bundle using the resources for that target.
    destination = build_dir / target
    output = Path(tempfile.mkdtemp(prefix="bundle-", dir=destination))
    with tempfile.TemporaryDirectory(dir=output) as work:
        staging = Path(work)
        bundle = staging / "Arco.app"
        executable = destination / "release" / APP
        assemble(metadata, package, executable, target, sdk, platform_name, bundle, staging)
        bundle.rename(output / bundle.name)
    print(output / "Arco.app")


if __name__ == "__main__":
    main()
