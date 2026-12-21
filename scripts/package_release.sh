#!/usr/bin/env bash
set -euo pipefail

CREATE_TAG=false
VERSION_INPUT=""

for arg in "$@"; do
    case "$arg" in
        --tag)
            CREATE_TAG=true
            ;;
        -h|--help)
            echo "Usage: $0 <x.y.z> [--tag]"
            exit 0
            ;;
        *)
            if [[ -n "$VERSION_INPUT" ]]; then
                echo "Only one version may be specified" >&2
                exit 2
            fi
            VERSION_INPUT="$arg"
            ;;
    esac
done

if [[ -z "$VERSION_INPUT" ]]; then
    echo "Usage: $0 <x.y.z> [--tag]" >&2
    exit 2
fi

VERSION="${VERSION_INPUT#v}"
if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Version must use the x.y.z format, for example 0.2.0" >&2
    exit 2
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MANIFEST="$ROOT/Cargo.toml"
ARTIFACT_DIR="$ROOT/target/release-artifacts"
MANIFEST_TMP=""
PACKAGE_TMP=""

cleanup() {
    if [[ -n "$MANIFEST_TMP" && -f "$MANIFEST_TMP" ]]; then
        rm -f "$MANIFEST_TMP"
    fi
    if [[ -n "$PACKAGE_TMP" && -d "$PACKAGE_TMP" ]]; then
        rm -rf "$PACKAGE_TMP"
    fi
}
trap cleanup EXIT

case "$(uname -s)" in
    Darwin)
        PLATFORM="macos"
        ;;
    Linux)
        PLATFORM="linux-$(uname -m)"
        ;;
    *)
        echo "Local packaging supports macOS and Linux. Use the GitHub release workflow for Windows." >&2
        exit 1
        ;;
esac

TAG="v$VERSION"
RELEASE_BRANCH=""
if $CREATE_TAG; then
    if [[ -n "$(git -C "$ROOT" status --porcelain)" ]]; then
        echo "--tag requires a clean Git working tree" >&2
        exit 1
    fi
    if ! RELEASE_BRANCH="$(git -C "$ROOT" symbolic-ref --quiet --short HEAD)"; then
        echo "--tag cannot be used from a detached HEAD" >&2
        exit 1
    fi
    if git -C "$ROOT" rev-parse --verify "refs/tags/$TAG" >/dev/null 2>&1; then
        echo "Local tag $TAG already exists" >&2
        exit 1
    fi
    if git -C "$ROOT" ls-remote --exit-code --tags origin "refs/tags/$TAG" >/dev/null 2>&1; then
        echo "Remote tag $TAG already exists" >&2
        exit 1
    else
        remote_status=$?
        if [[ $remote_status -ne 2 ]]; then
            echo "Could not check remote tag $TAG" >&2
            exit "$remote_status"
        fi
    fi
fi

CURRENT_VERSION="$(awk -F'"' '/^version = / {print $2; exit}' "$MANIFEST")"
if [[ "$CURRENT_VERSION" != "$VERSION" ]]; then
    MANIFEST_TMP="$(mktemp "$ROOT/.Cargo.toml.XXXXXX")"
    awk -v version="$VERSION" '
        /^\[package\][[:space:]]*$/ { in_package = 1 }
        /^\[/ && !/^\[package\][[:space:]]*$/ { in_package = 0 }
        in_package && /^version = "[^"]*"[[:space:]]*$/ {
            print "version = \"" version "\""
            updated = 1
            next
        }
        { print }
        END {
            if (!updated) {
                exit 1
            }
        }
    ' "$MANIFEST" > "$MANIFEST_TMP"
    mv "$MANIFEST_TMP" "$MANIFEST"
    MANIFEST_TMP=""
fi

# Resolve the package version in Cargo.lock without updating dependencies.
cargo metadata --format-version 1 --manifest-path "$MANIFEST" >/dev/null
cargo test --locked --manifest-path "$MANIFEST"

mkdir -p "$ARTIFACT_DIR"
PACKAGE_TMP="$(mktemp -d "$ARTIFACT_DIR/package.XXXXXX")"

if [[ "$PLATFORM" == "macos" ]]; then
    "$ROOT/scripts/build_macos_app.sh"
    cp -R "$ROOT/target/macos/AIRook.app" "$PACKAGE_TMP/"
    ARTIFACT="$ARTIFACT_DIR/AIRook-macos-v$VERSION.tar.gz"
    tar -czf "$ARTIFACT" -C "$PACKAGE_TMP" AIRook.app
else
    cargo build --release --locked --manifest-path "$MANIFEST"
    mkdir -p "$PACKAGE_TMP/AIRook"
    cp "$ROOT/target/release/airook" "$ROOT/LICENSE" "$ROOT/THIRD_PARTY_NOTICES.md" \
        "$PACKAGE_TMP/AIRook/"
    ARTIFACT="$ARTIFACT_DIR/AIRook-$PLATFORM-v$VERSION.tar.gz"
    tar -czf "$ARTIFACT" -C "$PACKAGE_TMP" AIRook
fi

if $CREATE_TAG; then
    git -C "$ROOT" add -- Cargo.toml Cargo.lock
    if ! git -C "$ROOT" diff --cached --quiet; then
        git -C "$ROOT" commit -m "Release $TAG" -- Cargo.toml Cargo.lock
    fi
    git -C "$ROOT" tag -a "$TAG" -m "Release $TAG"
    git -C "$ROOT" push --atomic origin \
        "HEAD:refs/heads/$RELEASE_BRANCH" "refs/tags/$TAG"
fi

printf 'Release artifact: %s\n' "$ARTIFACT"
if $CREATE_TAG; then
    printf 'Published Git ref: %s\n' "$TAG"
fi
