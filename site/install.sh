#!/bin/sh
# Install the PCDD command-line tool.
#
#   curl -fsSL https://pcdd.dev/install.sh | sh
#
# Downloads the program for this system from the latest GitHub release, checks its
# SHA-256 and puts it in ~/.local/bin. A copy installed with uv is upgraded with uv.
# Source: https://github.com/aledepaoligampel/pcdd/blob/main/site/install.sh
set -eu

say() { printf '%s\n' "pcdd: $*"; }
fail() { printf '%s\n' "pcdd: error: $*" >&2; exit 1; }

find_uv() {
  if command -v uv >/dev/null 2>&1; then
    command -v uv
    return 0
  fi
  for candidate in \
    "${UV_INSTALL_DIR:+$UV_INSTALL_DIR/uv}" \
    "${XDG_BIN_HOME:+$XDG_BIN_HOME/uv}" \
    "${XDG_DATA_HOME:+$XDG_DATA_HOME/../bin/uv}" \
    "$HOME/.local/bin/uv" \
    "$HOME/.cargo/bin/uv"; do
    if [ -n "$candidate" ] && [ -x "$candidate" ]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

platform() {
  system=$(uname -s)
  machine=$(uname -m)
  # A shell that runs under Rosetta says x86_64 on an Apple Silicon Mac.
  if [ "$system" = Darwin ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = 1 ]; then
    machine=arm64
  fi
  case "$machine" in
    arm64 | aarch64) machine=aarch64 ;;
    x86_64 | amd64) machine=x86_64 ;;
    *) fail "there is no program for $system $machine; with Rust, build it: https://github.com/aledepaoligampel/pcdd" ;;
  esac
  case "$system" in
    Darwin) printf '%s\n' "$machine-apple-darwin" ;;
    Linux) printf '%s\n' "$machine-unknown-linux-musl" ;;
    *) fail "this script is for macOS and Linux; on Windows download it from https://github.com/aledepaoligampel/pcdd/releases/latest" ;;
  esac
}

download() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL -o "$2" "$1" || fail "could not download $1"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$2" "$1" || fail "could not download $1"
  else
    fail "curl or wget is required"
  fi
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d ' ' -f 1
  else
    fail "sha256sum or shasum is required to check the download"
  fi
}

install_program() {
  tool="$bin_dir/pcdd"
  # A link belongs to another installer, such as pipx: replacing it would leave two copies.
  if [ -L "$tool" ]; then
    fail "$tool was installed by another tool; upgrade it there, for example: pipx upgrade pcdd"
  fi
  [ ! -d "$tool" ] || fail "$tool is a folder"
  target=$(platform)
  name="pcdd-$target.tar.gz"
  temporary=$(mktemp -d)
  staged=
  trap 'rm -rf "$temporary"; [ -z "$staged" ] || rm -f "$staged"' EXIT
  trap 'exit 1' HUP INT TERM
  say "downloading $name"
  download "$base/$name" "$temporary/$name"
  download "$base/$name.sha256" "$temporary/$name.sha256"
  expected=$(cut -d ' ' -f 1 "$temporary/$name.sha256")
  actual=$(sha256 "$temporary/$name")
  [ -n "$expected" ] && [ "$expected" = "$actual" ] || fail "the SHA-256 of $name does not match; nothing was installed"
  tar -xzf "$temporary/$name" -C "$temporary" pcdd
  mkdir -p "$bin_dir"
  # Written next to its place and then renamed, so a failure never leaves half a program.
  staged=$(mktemp "$bin_dir/.pcdd-XXXXXX")
  cat "$temporary/pcdd" >"$staged"
  chmod 755 "$staged"
  "$staged" --version >/dev/null || fail "the program does not run on this system; nothing was installed"
  mv -f "$staged" "$tool"
  staged=
}

main() {
  : "${HOME:?HOME must be set}"
  base="${PCDD_DOWNLOAD_URL:-https://github.com/aledepaoligampel/pcdd/releases/latest/download}"
  bin_dir="${XDG_BIN_HOME:-$HOME/.local/bin}"

  if uv=$(find_uv) && "$uv" tool list 2>/dev/null | grep -q '^pcdd '; then
    say "pcdd was installed with uv; upgrading it with $uv"
    "$uv" tool install --upgrade pcdd
    bin_dir=$("$uv" tool dir --bin)
    tool="$bin_dir/pcdd"
  else
    install_program
  fi
  say "done: $("$tool" --version)"

  found=$(command -v pcdd 2>/dev/null || true)
  if [ -z "$found" ]; then
    say "$bin_dir is not on your PATH yet. Add this line to your shell profile and open a new terminal:"
    say "  export PATH=\"$bin_dir:\$PATH\""
  elif [ "$found" != "$tool" ]; then
    say "warning: another pcdd at $found comes first on your PATH; remove it or put $bin_dir first"
  else
    say "next: cd your-project && pcdd init"
  fi
}

main "$@"
