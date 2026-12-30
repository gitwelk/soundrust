#!/usr/bin/env bash
set -euo pipefail

REPO="gitwelk/soundrust"
APP_NAME="Soundrust"
BIN_NAME="soundrust"
REQUESTED_VERSION="${SOUNDRUST_VERSION:-latest}"
METHOD="${SOUNDRUST_METHOD:-auto}"
INSTALL_DIR="${SOUNDRUST_INSTALL_DIR:-$HOME/.local/bin}"
ASSUME_YES=0
UNINSTALL=0
TMP_DIR=""

cleanup() {
    if [[ -n "$TMP_DIR" && -d "$TMP_DIR" ]]; then
        rm -rf "$TMP_DIR"
    fi
}
trap cleanup EXIT

init_colors() {
    if [[ -t 1 && -z "${NO_COLOR:-}" && "${TERM:-}" != "dumb" ]]; then
        C_RESET=$'\033[0m'
        C_BOLD=$'\033[1m'
        C_DIM=$'\033[2m'
        C_ACCENT=$'\033[38;5;208m'
        C_AMBER=$'\033[38;5;215m'
        C_OK=$'\033[38;5;114m'
        C_WARN=$'\033[38;5;221m'
        C_ERR=$'\033[38;5;203m'
        C_CYAN=$'\033[38;5;117m'
        C_MUTED=$'\033[38;5;244m'
    else
        C_RESET=""
        C_BOLD=""
        C_DIM=""
        C_ACCENT=""
        C_AMBER=""
        C_OK=""
        C_WARN=""
        C_ERR=""
        C_CYAN=""
        C_MUTED=""
    fi
}

print_banner() {
    printf "\n"
    printf "  %s▂%s▄%s▆%s█%s▆%s▄%s▂%s   %s%s%s\n" \
        "$C_MUTED" "$C_AMBER" "$C_ACCENT" "$C_ACCENT" "$C_ACCENT" "$C_AMBER" "$C_MUTED" "$C_RESET" \
        "$C_BOLD" "$APP_NAME" "$C_RESET"
    printf "  %s─────────%s   %sLightweight SoundCloud desktop client%s\n\n" \
        "$C_MUTED" "$C_RESET" "$C_DIM" "$C_RESET"
}

step() {
    printf "  %s▸%s %s\n" "$C_ACCENT" "$C_RESET" "$1"
}

info() {
    printf "    %s•%s %s%s%s\n" "$C_MUTED" "$C_RESET" "$C_DIM" "$1" "$C_RESET"
}

ok() {
    printf "  %s✓%s %s\n" "$C_OK" "$C_RESET" "$1"
}

warn() {
    printf "  %s!%s %s%s%s\n" "$C_WARN" "$C_RESET" "$C_WARN" "$1" "$C_RESET"
}

die() {
    printf "\n  %s✗ Error:%s %s\n\n" "$C_ERR" "$C_RESET" "$1" >&2
    exit 1
}

usage() {
    cat <<EOF
Usage: install.sh [options]

Options:
  --version <tag>     Install a specific release tag (e.g. v0.1.0)
  --method <mode>     Install method: auto, pacman, deb, rpm, portable (default: auto)
  --dir <path>        Binary directory for portable install (default: ~/.local/bin)
  --yes, -y           Skip interactive confirmations where possible
  --uninstall         Remove Soundrust from the system
  --help, -h          Show this help message
EOF
}

parse_args() {
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --version)
                [[ $# -ge 2 ]] || die "--version requires a value"
                REQUESTED_VERSION="$2"
                shift 2
                ;;
            --method)
                [[ $# -ge 2 ]] || die "--method requires a value"
                METHOD="$2"
                shift 2
                ;;
            --dir)
                [[ $# -ge 2 ]] || die "--dir requires a value"
                INSTALL_DIR="$2"
                shift 2
                ;;
            --yes|-y)
                ASSUME_YES=1
                shift
                ;;
            --uninstall)
                UNINSTALL=1
                shift
                ;;
            --help|-h)
                usage
                exit 0
                ;;
            *)
                die "Unknown option: $1 (run with --help for usage)"
                ;;
        esac
    done
}

need_cmd() {
    command -v "$1" >/dev/null 2>&1 || die "Required command not found: $1"
}

download() {
    local url="$1"
    local out="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fL --progress-bar --retry 3 --retry-delay 1 -o "$out" "$url"
    elif command -v wget >/dev/null 2>&1; then
        wget -q --show-progress -O "$out" "$url"
    else
        die "Either curl or wget is required to download files."
    fi
}

download_quiet() {
    local url="$1"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --retry 3 --retry-delay 1 "$url"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO- "$url"
    else
        die "Either curl or wget is required to download files."
    fi
}

compute_sha256() {
    local file="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$file" | awk '{print tolower($1)}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$file" | awk '{print tolower($1)}'
    elif command -v openssl >/dev/null 2>&1; then
        openssl dgst -sha256 "$file" | awk '{print tolower($NF)}'
    else
        die "No SHA-256 tool found (expected sha256sum, shasum, or openssl)."
    fi
}

verify_sha256() {
    local file="$1"
    local sums_file="$2"
    local filename
    filename="$(basename "$file")"

    local expected
    expected="$(awk -v name="$filename" '{
        f=$2
        sub(/^\*/, "", f)
        if (f == name) { print tolower($1); exit }
    }' "$sums_file")"

    [[ -n "$expected" ]] || die "Checksum entry for '$filename' not found in SHA256SUMS.txt."

    local actual
    actual="$(compute_sha256 "$file")"

    if [[ "$actual" != "$expected" ]]; then
        printf "\n" >&2
        printf "  %s✗ SHA-256 verification failed for %s%s\n" "$C_ERR" "$filename" "$C_RESET" >&2
        printf "    expected: %s\n" "$expected" >&2
        printf "    actual:   %s\n" "$actual" >&2
        die "Aborting installation because file integrity could not be verified."
    fi

    ok "SHA-256 verified ${C_DIM}(${actual:0:12}…${actual: -8})${C_RESET}"
}

detect_distro() {
    DISTRO_ID="unknown"
    DISTRO_LIKE=""
    DISTRO_PRETTY="Linux"
    if [[ -r /etc/os-release ]]; then
        # shellcheck source=/dev/null
        . /etc/os-release
        DISTRO_ID="${ID:-unknown}"
        DISTRO_LIKE="${ID_LIKE:-}"
        DISTRO_PRETTY="${PRETTY_NAME:-${NAME:-Linux}}"
    fi
}

detect_method() {
    if [[ "$METHOD" != "auto" ]]; then
        case "$METHOD" in
            pacman|deb|rpm|portable) ;;
            *) die "Invalid --method '$METHOD' (use: auto, pacman, deb, rpm, portable)" ;;
        esac
        RESOLVED_METHOD="$METHOD"
        return
    fi

    local tokens=" ${DISTRO_ID} ${DISTRO_LIKE} "
    if [[ "$tokens" == *" arch "* || "$tokens" == *" cachyos "* || "$tokens" == *" manjaro "* || "$tokens" == *" endeavouros "* || "$tokens" == *" garuda "* || "$tokens" == *" artix "* ]]; then
        if command -v pacman >/dev/null 2>&1; then
            RESOLVED_METHOD="pacman"
            return
        fi
    fi

    if [[ "$tokens" == *" debian "* || "$tokens" == *" ubuntu "* || "$tokens" == *" linuxmint "* || "$tokens" == *" pop "* || "$tokens" == *" kali "* || "$tokens" == *" elementary "* || "$tokens" == *" zorin "* ]]; then
        if command -v apt-get >/dev/null 2>&1 || command -v dpkg >/dev/null 2>&1; then
            RESOLVED_METHOD="deb"
            return
        fi
    fi

    if [[ "$tokens" == *" fedora "* || "$tokens" == *" rhel "* || "$tokens" == *" centos "* || "$tokens" == *" rocky "* || "$tokens" == *" almalinux "* || "$tokens" == *" nobara "* || "$tokens" == *" opensuse "* || "$tokens" == *" suse "* ]]; then
        if command -v dnf >/dev/null 2>&1 || command -v zypper >/dev/null 2>&1 || command -v rpm >/dev/null 2>&1; then
            RESOLVED_METHOD="rpm"
            return
        fi
    fi

    RESOLVED_METHOD="portable"
}

run_priv() {
    if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
        "$@"
    elif command -v sudo >/dev/null 2>&1; then
        sudo "$@"
    else
        die "Administrator privileges (sudo) are required for package installation. Re-run with --method portable to install for the current user."
    fi
}

run_priv_tty() {
    if [[ -r /dev/tty && -w /dev/tty ]]; then
        run_priv "$@" < /dev/tty
    else
        run_priv "$@"
    fi
}

resolve_version() {
    if [[ "$REQUESTED_VERSION" != "latest" ]]; then
        TAG="$REQUESTED_VERSION"
        [[ "$TAG" == v* ]] || TAG="v$TAG"
        VERSION="${TAG#v}"
        return
    fi

    local api_url="https://api.github.com/repos/${REPO}/releases/latest"
    local response
    response="$(download_quiet "$api_url")" || die "Could not query latest release from GitHub API."
    TAG="$(printf '%s' "$response" | sed -nE 's/.*"tag_name"[[:space:]]*:[[:space:]]*"([^"]+)".*/\1/p' | head -n1)"
    [[ -n "$TAG" ]] || die "Could not determine latest release tag. Pass --version v0.1.0 explicitly."
    VERSION="${TAG#v}"
}

refresh_desktop_caches() {
    local apps_dir="$1"
    local icons_dir="$2"
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$apps_dir" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$icons_dir" >/dev/null 2>&1 || true
    fi
    if command -v kbuildsycoca6 >/dev/null 2>&1; then
        kbuildsycoca6 --noincremental >/dev/null 2>&1 || true
    elif command -v kbuildsycoca5 >/dev/null 2>&1; then
        kbuildsycoca5 --noincremental >/dev/null 2>&1 || true
    fi
}

uninstall_app() {
    step "Uninstalling ${APP_NAME}"
    local removed=0

    if command -v pacman >/dev/null 2>&1 && pacman -Qi "$BIN_NAME" >/dev/null 2>&1; then
        info "Removing Arch package '${BIN_NAME}'"
        if [[ "$ASSUME_YES" -eq 1 ]]; then
            run_priv_tty pacman -R --noconfirm "$BIN_NAME"
        else
            run_priv_tty pacman -R "$BIN_NAME"
        fi
        removed=1
    elif command -v dpkg >/dev/null 2>&1 && dpkg -s "$BIN_NAME" >/dev/null 2>&1; then
        info "Removing Debian package '${BIN_NAME}'"
        run_priv_tty apt-get remove -y "$BIN_NAME" || run_priv_tty dpkg -r "$BIN_NAME"
        removed=1
    elif command -v rpm >/dev/null 2>&1 && rpm -q "$BIN_NAME" >/dev/null 2>&1; then
        info "Removing RPM package '${BIN_NAME}'"
        if command -v dnf >/dev/null 2>&1; then
            run_priv_tty dnf remove -y "$BIN_NAME"
        elif command -v zypper >/dev/null 2>&1; then
            run_priv_tty zypper --non-interactive remove "$BIN_NAME"
        else
            run_priv_tty rpm -e "$BIN_NAME"
        fi
        removed=1
    fi

    local data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
    local bin_path="${INSTALL_DIR}/${BIN_NAME}"
    local desktop_path="${data_home}/applications/${BIN_NAME}.desktop"

    if [[ -f "$bin_path" ]]; then
        rm -f "$bin_path"
        info "Removed $bin_path"
        removed=1
    fi
    if [[ -f "$desktop_path" ]]; then
        rm -f "$desktop_path"
        info "Removed $desktop_path"
        removed=1
    fi
    for size in 128 256 512; do
        local icon_path="${data_home}/icons/hicolor/${size}x${size}/apps/${BIN_NAME}.png"
        if [[ -f "$icon_path" ]]; then
            rm -f "$icon_path"
            removed=1
        fi
    done

    if [[ "$removed" -eq 1 ]]; then
        refresh_desktop_caches "${data_home}/applications" "${data_home}/icons/hicolor"
        ok "${APP_NAME} has been uninstalled"
        info "Config preserved in ${XDG_CONFIG_HOME:-$HOME/.config}/${BIN_NAME}/config.json"
    else
        warn "No installation of ${APP_NAME} was found."
    fi
    printf "\n"
}

mpv_hint() {
    case "$RESOLVED_METHOD" in
        pacman) printf "sudo pacman -S mpv" ;;
        deb) printf "sudo apt install mpv" ;;
        rpm)
            if command -v zypper >/dev/null 2>&1; then
                printf "sudo zypper install mpv"
            else
                printf "sudo dnf install mpv"
            fi
            ;;
        *) printf "Install mpv using your distro's package manager" ;;
    esac
}

install_portable() {
    local archive="$1"
    local data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
    local apps_dir="${data_home}/applications"
    local icons_dir="${data_home}/icons/hicolor"
    local extract_dir="${TMP_DIR}/extract"

    mkdir -p "$extract_dir" "$INSTALL_DIR" "$apps_dir"
    tar -xzf "$archive" -C "$extract_dir"

    local src_dir="${extract_dir}/soundrust-${TAG}-x86_64-linux"
    [[ -x "${src_dir}/${BIN_NAME}" ]] || die "Archive layout is unexpected (missing ${BIN_NAME})."

    install -m 0755 "${src_dir}/${BIN_NAME}" "${INSTALL_DIR}/${BIN_NAME}"
    for size in 128 256 512; do
        mkdir -p "${icons_dir}/${size}x${size}/apps"
        install -m 0644 "${src_dir}/icons/soundrust-icon-${size}.png" "${icons_dir}/${size}x${size}/apps/${BIN_NAME}.png"
    done
    sed "s|^Exec=.*|Exec=${INSTALL_DIR}/${BIN_NAME}|" "${src_dir}/soundrust.desktop" > "${apps_dir}/${BIN_NAME}.desktop"
    refresh_desktop_caches "$apps_dir" "$icons_dir"

    INSTALLED_PATH="${INSTALL_DIR}/${BIN_NAME}"
    INSTALLED_MODE="portable (user)"
}

install_pacman() {
    local pkg_file="$1"
    if [[ "$ASSUME_YES" -eq 1 ]]; then
        run_priv_tty pacman -U --noconfirm "$pkg_file"
    else
        run_priv_tty pacman -U "$pkg_file"
    fi
    INSTALLED_PATH="/usr/bin/${BIN_NAME}"
    INSTALLED_MODE="pacman (.pkg.tar.zst)"
}

install_deb() {
    local pkg_file="$1"
    if command -v apt-get >/dev/null 2>&1; then
        run_priv_tty apt-get install -y "$pkg_file"
    else
        run_priv_tty dpkg -i "$pkg_file"
    fi
    INSTALLED_PATH="/usr/bin/${BIN_NAME}"
    INSTALLED_MODE="apt/dpkg (.deb)"
}

install_rpm() {
    local pkg_file="$1"
    if command -v dnf >/dev/null 2>&1; then
        run_priv_tty dnf install -y "$pkg_file"
    elif command -v zypper >/dev/null 2>&1; then
        run_priv_tty zypper --non-interactive install --allow-unsigned-rpm "$pkg_file"
    else
        run_priv_tty rpm -Uvh "$pkg_file"
    fi
    INSTALLED_PATH="/usr/bin/${BIN_NAME}"
    INSTALLED_MODE="rpm (.rpm)"
}

print_summary() {
    printf "\n"
    printf "  %s╭────────────────────────────────────────────────────%s\n" "$C_MUTED" "$C_RESET"
    printf "  %s│%s  %s✓ %s %s installed successfully%s\n" "$C_MUTED" "$C_RESET" "$C_OK$C_BOLD" "$APP_NAME" "$TAG" "$C_RESET"
    printf "  %s├────────────────────────────────────────────────────%s\n" "$C_MUTED" "$C_RESET"
    printf "  %s│%s  %sMethod%s   %s\n" "$C_MUTED" "$C_RESET" "$C_DIM" "$C_RESET" "$INSTALLED_MODE"
    printf "  %s│%s  %sBinary%s   %s%s%s\n" "$C_MUTED" "$C_RESET" "$C_DIM" "$C_RESET" "$C_CYAN" "$INSTALLED_PATH" "$C_RESET"
    printf "  %s│%s  %sConfig%s   %s%s/%s/config.json%s\n" "$C_MUTED" "$C_RESET" "$C_DIM" "$C_RESET" "$C_DIM" "${XDG_CONFIG_HOME:-$HOME/.config}" "$BIN_NAME" "$C_RESET"
    printf "  %s│%s  %sLaunch%s   %ssoundrust%s\n" "$C_MUTED" "$C_RESET" "$C_DIM" "$C_RESET" "$C_BOLD" "$C_RESET"
    printf "  %s╰────────────────────────────────────────────────────%s\n" "$C_MUTED" "$C_RESET"

    if [[ "$RESOLVED_METHOD" == "portable" && ":${PATH}:" != *":${INSTALL_DIR}:"* ]]; then
        printf "\n"
        warn "${INSTALL_DIR} is not in your PATH yet."
        info "Add this line to your shell profile (~/.bashrc, ~/.zshrc, etc.):"
        printf "      %sexport PATH=\"%s:\$PATH\"%s\n" "$C_CYAN" "$INSTALL_DIR" "$C_RESET"
    fi

    if ! command -v mpv >/dev/null 2>&1; then
        printf "\n"
        warn "mpv was not found on PATH (required for audio playback)."
        info "Install it with: $(mpv_hint)"
    fi
    printf "\n"
}

main() {
    init_colors
    parse_args "$@"
    print_banner

    [[ "$(uname -s)" == "Linux" ]] || die "This installer is for Linux. On Windows, use scripts/install.ps1."

    detect_distro
    detect_method

    if [[ "$UNINSTALL" -eq 1 ]]; then
        uninstall_app
        exit 0
    fi

    local arch
    arch="$(uname -m)"
    case "$arch" in
        x86_64|amd64) ;;
        *) die "Unsupported CPU architecture: ${arch}. Prebuilt Linux binaries currently target x86_64." ;;
    esac

    step "Detecting environment"
    info "System: ${DISTRO_PRETTY} (${arch})"
    info "Method: ${RESOLVED_METHOD}"

    step "Resolving release version"
    resolve_version
    info "Release: ${TAG}"

    local asset
    case "$RESOLVED_METHOD" in
        pacman) asset="soundrust-${VERSION}-1-x86_64.pkg.tar.zst" ;;
        deb) asset="soundrust_${VERSION}-1_amd64.deb" ;;
        rpm) asset="soundrust-${VERSION}-1.x86_64.rpm" ;;
        portable) asset="soundrust-${TAG}-x86_64-linux.tar.gz" ;;
    esac

    local base_url="https://github.com/${REPO}/releases/download/${TAG}"
    TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/soundrust-install.XXXXXX")"
    local asset_path="${TMP_DIR}/${asset}"
    local sums_path="${TMP_DIR}/SHA256SUMS.txt"

    step "Downloading ${asset}"
    download "${base_url}/${asset}" "$asset_path"

    step "Verifying SHA-256 checksum"
    download_quiet "${base_url}/SHA256SUMS.txt" > "$sums_path" || die "Could not download SHA256SUMS.txt for ${TAG}."
    verify_sha256 "$asset_path" "$sums_path"

    step "Installing ${APP_NAME} ${TAG}"
    case "$RESOLVED_METHOD" in
        pacman) install_pacman "$asset_path" ;;
        deb) install_deb "$asset_path" ;;
        rpm) install_rpm "$asset_path" ;;
        portable) install_portable "$asset_path" ;;
    esac

    print_summary
}

main "$@"
