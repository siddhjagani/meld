#!/usr/bin/env bash
# mise installer (macOS, Linux):
#   curl -fsSL https://raw.githubusercontent.com/siddhjagani/meld/main/mise/install.sh | bash
# Downloads the latest release binary. Never builds from source.
set -euo pipefail

REPO="${MISE_REPO:-siddhjagani/meld}"          # override with MISE_REPO=you/meld
INSTALL_DIR="${MISE_INSTALL_DIR:-/usr/local/bin}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

say()  { printf '\033[1;32m==>\033[0m %s\n' "$*"; }
fail() { printf '\033[1;31merror:\033[0m %s\n' "$*" >&2; exit 1; }

case "$(uname -s)/$(uname -m)" in
  Darwin/arm64)  TARGET="aarch64-apple-darwin" ;;
  Darwin/x86_64) TARGET="x86_64-apple-darwin" ;;
  Linux/x86_64)  TARGET="x86_64-unknown-linux-gnu" ;;
  *) fail "unsupported system: $(uname -s) $(uname -m) — on Windows run: irm https://raw.githubusercontent.com/$REPO/main/mise/install.ps1 | iex" ;;
esac

# Direct "latest" download link: no GitHub API call, so no API rate limit.
ASSET_URL="https://github.com/$REPO/releases/latest/download/mise-$TARGET.tar.gz"

say "downloading mise ($TARGET)"
curl -fsSL "$ASSET_URL" -o "$TMP/mise.tar.gz" \
  || fail "could not download $ASSET_URL — check your connection, or see https://github.com/$REPO/releases"
tar -xzf "$TMP/mise.tar.gz" -C "$TMP"

say "installing to $INSTALL_DIR/mise"
if [ -w "$INSTALL_DIR" ]; then
  install -m 755 "$TMP/mise" "$INSTALL_DIR/mise"
else
  sudo install -m 755 "$TMP/mise" "$INSTALL_DIR/mise"
fi

say "installed: $("$INSTALL_DIR/mise" --version)"
say "next steps:  mise add <name>  →  mise setup  →  mise <name>"
