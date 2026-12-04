#!/usr/bin/env bash
# Spending Tracker: check dependencies, build, and start the app.
#
#   ./start.sh            check deps (asks before installing), release build, run
#   ./start.sh --dev      run in development mode with hot reload instead
#   ./start.sh --yes      install missing dependencies without asking
#   ./start.sh --no-deps  skip the dependency check
#   ./start.sh --help
#
# Supports apt-based Linux (Ubuntu, Pop!_OS, Debian, Mint) for automatic installs. On
# other systems it reports what is missing and how to install it.

set -euo pipefail

MIN_RUST="1.92"            # highest rust-version among locked dependencies (wry/webkit2gtk)
MIN_NODE_20="20.19.0"      # Vite: ^20.19.0 || >=22.12.0
MIN_NODE_22="22.12.0"
APP_BIN="target/release/spending-tracker"

# System libraries Tauri needs, as pkg-config module → apt package.
PKGCONFIG_MODULES=(
  "webkit2gtk-4.1:libwebkit2gtk-4.1-dev"
  "javascriptcoregtk-4.1:libwebkit2gtk-4.1-dev"
  "libsoup-3.0:libwebkit2gtk-4.1-dev"
  "librsvg-2.0:librsvg2-dev"
  "ayatana-appindicator3-0.1:libayatana-appindicator3-dev"
  "openssl:libssl-dev"
)
# Commands → apt package.
COMMANDS=(
  "cc:build-essential"
  "make:build-essential"
  "pkg-config:pkg-config"
  "curl:curl"
  "file:file"
)
EXTRA_APT_PACKAGES=(libxdo-dev)

# ---------------------------------------------------------------------------------------

cd "$(dirname "$(readlink -f "$0")")"

MODE="release"
ASSUME_YES=0
CHECK_DEPS=1
for arg in "$@"; do
  case "$arg" in
    --dev) MODE="dev" ;;
    -y|--yes) ASSUME_YES=1 ;;
    --no-deps) CHECK_DEPS=0 ;;
    -h|--help) sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown option: $arg (see --help)" >&2; exit 2 ;;
  esac
done

if [[ -t 1 ]]; then
  BOLD=$'\e[1m'; DIM=$'\e[2m'; RED=$'\e[31m'; GREEN=$'\e[32m'; YELLOW=$'\e[33m'; RESET=$'\e[0m'
else
  BOLD=""; DIM=""; RED=""; GREEN=""; YELLOW=""; RESET=""
fi
step() { printf '\n%s==> %s%s\n' "$BOLD" "$*" "$RESET"; }
ok()   { printf '  %s✓%s %s\n' "$GREEN" "$RESET" "$*"; }
warn() { printf '  %s!%s %s\n' "$YELLOW" "$RESET" "$*"; }
fail() { printf '\n%sError:%s %s\n' "$RED" "$RESET" "$*" >&2; exit 1; }

# Ask a yes/no question (default No). --yes answers yes; no terminal answers no.
confirm() {
  if (( ASSUME_YES )); then return 0; fi
  if [[ ! -t 0 ]]; then return 1; fi
  local reply
  read -r -p "  $1 [y/N] " reply
  [[ "$reply" =~ ^[Yy]([Ee][Ss])?$ ]]
}

# version_ge A B → true if A >= B (dotted versions).
version_ge() { [[ "$(printf '%s\n%s\n' "$2" "$1" | sort -V | head -n1)" == "$2" ]]; }

have() { command -v "$1" >/dev/null 2>&1; }

# Cargo installed by rustup lives here and may not be on PATH in a fresh shell.
if [[ -d "$HOME/.cargo/bin" && ":$PATH:" != *":$HOME/.cargo/bin:"* ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi

# ---------------------------------------------------------------------------------------

check_system_libs() {
  step "System libraries"
  local missing=() entry module pkg cmd
  for entry in "${PKGCONFIG_MODULES[@]}"; do
    module="${entry%%:*}"; pkg="${entry#*:}"
    if have pkg-config && pkg-config --exists "$module"; then
      ok "$module"
    else
      missing+=("$pkg")
    fi
  done
  for entry in "${COMMANDS[@]}"; do
    cmd="${entry%%:*}"; pkg="${entry#*:}"
    if have "$cmd"; then ok "$cmd"; else missing+=("$pkg"); fi
  done
  if have dpkg-query; then
    for pkg in "${EXTRA_APT_PACKAGES[@]}"; do
      if dpkg-query -W -f='${Status}' "$pkg" 2>/dev/null | grep -q "install ok installed"; then
        ok "$pkg"
      else
        missing+=("$pkg")
      fi
    done
  fi

  if (( ${#missing[@]} == 0 )); then return; fi
  # De-duplicate.
  mapfile -t missing < <(printf '%s\n' "${missing[@]}" | sort -u)
  warn "Missing: ${missing[*]}"

  if ! have apt-get; then
    fail "Install the Tauri prerequisites for your distribution, then re-run:
  https://v2.tauri.app/start/prerequisites/#linux
(Debian/Ubuntu package names: ${missing[*]})"
  fi
  if confirm "Install them now with 'sudo apt-get install ${missing[*]}'?"; then
    sudo apt-get update
    sudo apt-get install -y "${missing[@]}"
  else
    fail "Required system libraries are missing. Install with:
  sudo apt-get install ${missing[*]}"
  fi
}

check_rust() {
  step "Rust toolchain (>= $MIN_RUST)"
  if ! have cargo || ! have rustc; then
    warn "Rust is not installed."
    if confirm "Install Rust with rustup (downloads from https://sh.rustup.rs)?"; then
      curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
      export PATH="$HOME/.cargo/bin:$PATH"
    else
      fail "Rust is required. Install it from https://rustup.rs and re-run."
    fi
  fi

  local version
  version="$(rustc --version | awk '{print $2}')"
  if version_ge "$version" "$MIN_RUST"; then
    ok "rustc $version"
    return
  fi
  warn "rustc $version is older than $MIN_RUST."
  if have rustup && confirm "Update with 'rustup update stable'?"; then
    rustup update stable
    version="$(rustc --version | awk '{print $2}')"
    version_ge "$version" "$MIN_RUST" || fail "rustc is still $version after updating."
    ok "rustc $version"
  else
    fail "Rust $MIN_RUST or newer is required (run 'rustup update stable')."
  fi
}

check_node() {
  step "Node.js (>= $MIN_NODE_20 or >= $MIN_NODE_22)"
  if ! have node || ! have npm; then
    warn "Node.js / npm is not installed."
    if have apt-get && confirm "Install with 'sudo apt-get install nodejs npm'?"; then
      sudo apt-get update
      sudo apt-get install -y nodejs npm
    else
      fail "Node.js is required. Install Node 22 LTS (https://nodejs.org or your package manager)."
    fi
  fi

  local version
  version="$(node --version | sed 's/^v//')"
  if { version_ge "$version" "$MIN_NODE_20" && ! version_ge "$version" "21.0.0"; } ||
     version_ge "$version" "$MIN_NODE_22"; then
    ok "node $version"
  else
    fail "Node $version is too old. Install Node 22 LTS (https://nodejs.org, or via nvm/fnm) and re-run."
  fi
}

check_keyring() {
  step "OS keychain (stores the database encryption key)"
  if ! have gdbus; then
    warn "Can't check for a Secret Service provider (gdbus not found); continuing."
    return
  fi
  local names
  names="$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
           --method org.freedesktop.DBus.ListNames 2>/dev/null || true)
$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
           --method org.freedesktop.DBus.ListActivatableNames 2>/dev/null || true)"
  if grep -q "org.freedesktop.secrets" <<<"$names"; then
    ok "Secret Service available"
  else
    warn "No Secret Service provider found (GNOME Keyring or KWallet)."
    warn "The app will stop at startup unless SPENDING_TRACKER_DB_KEY is set."
  fi
  if ! have secret-tool; then
    warn "'secret-tool' is not installed; it is needed to back up the database key (see README)."
    if have apt-get && confirm "Install libsecret-tools for key backups?"; then
      sudo apt-get install -y libsecret-tools
    fi
  fi
}

install_ui_deps() {
  step "UI packages"
  # Reinstall when node_modules is missing or older than the lockfile.
  if [[ ! -d ui/node_modules || ui/package-lock.json -nt ui/node_modules/.package-lock.json ]]; then
    npm --prefix ui ci
  else
    ok "up to date"
  fi
}

# ---------------------------------------------------------------------------------------

printf '%sSpending Tracker%s %s(%s mode)%s\n' "$BOLD" "$RESET" "$DIM" "$MODE" "$RESET"

if (( CHECK_DEPS )); then
  [[ "$(uname -s)" == "Linux" ]] || warn "This script is written for Linux; continuing anyway."
  check_system_libs
  check_rust
  check_node
  check_keyring
else
  step "Skipping dependency check (--no-deps)"
  have cargo || fail "cargo not found."
  have npm || fail "npm not found."
fi

install_ui_deps

TAURI="ui/node_modules/.bin/tauri"
[[ -x "$TAURI" ]] || fail "Tauri CLI not found at $TAURI (npm install may have failed)."

if [[ "$MODE" == "dev" ]]; then
  step "Starting in development mode (Ctrl+C to stop)"
  printf '  %sThe first run compiles all Rust dependencies and takes a few minutes.%s\n' "$DIM" "$RESET"
  exec "$TAURI" dev
fi

step "Building (release)"
printf '  %sThe first build compiles all Rust dependencies and takes several minutes; later builds are fast.%s\n' "$DIM" "$RESET"
"$TAURI" build --no-bundle
[[ -x "$APP_BIN" ]] || fail "Build finished but $APP_BIN was not produced."
ok "built $APP_BIN"

step "Starting Spending Tracker"
exec "./$APP_BIN"
